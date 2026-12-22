use crate::{catalog, files, plan, runtime, *};
use aidex_core::CancelToken;
use aidex_drive::DrivePaths;
use aidex_host::{GpuProbeOptions, GpuStatus, HostResources, probe_gpus};
use aidex_providers::{
    EgressGate, ModelConfig, ModelId, NoVault, OpenAiCompatibleProvider, ProviderConfig,
    ProviderId, ProviderKind, ProviderRegistry,
};
use aidex_sandbox::{
    CommandSpec, ManagedProcess, Mount, NetworkMode, ResourceLimits, Sandbox, SandboxLevel,
    SandboxRequest,
};
use std::{
    net::TcpListener,
    path::Path,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

pub const LOCAL_PROVIDER_ID: &str = "local-llama";
const START_TIMEOUT: Duration = Duration::from_secs(120);
const SETTINGS: &str = "inference-settings.json";
const BINDING: &str = "local-inference.json";
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct PortableBinding {
    version: u32,
    autoload: bool,
    settings_file: String,
    model_id: String,
    model_path: String,
    runtime_path: String,
}
fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(|p| p.into_inner())
}
#[derive(Default)]
struct State {
    process: Option<Arc<ManagedProcess>>,
    starting: bool,
    registered: bool,
    options: Option<StartOptions>,
    endpoint: Option<String>,
    restoring: bool,
    model_name: Option<String>,
    startup_error: Option<String>,
    plan: Option<LaunchPlan>,
}

/// One inference server per drive/service. Mutations fail with Conflict while
/// another operation runs; stop cancels active work before waiting for teardown.
pub struct InferenceService {
    paths: DrivePaths,
    registry: Arc<ProviderRegistry>,
    gate: Arc<dyn EgressGate>,
    sandbox: Sandbox,
    operation: Mutex<()>,
    cancel: Mutex<Option<CancelToken>>,
    state: Mutex<State>,
    shutdown: AtomicBool,
    restore_cancel: Mutex<Option<CancelToken>>,
    gpu: Mutex<GpuStatus>,
    digests: catalog::DigestCache,
}
struct Operation<'a> {
    service: &'a InferenceService,
    _guard: MutexGuard<'a, ()>,
}
impl Drop for Operation<'_> {
    fn drop(&mut self) {
        *lock(&self.service.cancel) = None;
    }
}
impl InferenceService {
    pub fn open(
        paths: DrivePaths,
        registry: Arc<ProviderRegistry>,
        gate: Arc<dyn EgressGate>,
        sandbox: Sandbox,
    ) -> Result<Self, InferenceError> {
        for dir in [paths.models(), paths.config(), paths.tmp()] {
            paths
                .ensure_dir(&dir)
                .map_err(|e| InferenceError::Io(e.to_string()))?;
        }
        catalog::sweep_removed(&paths);
        Ok(Self {
            paths,
            registry,
            gate,
            sandbox,
            operation: Mutex::new(()),
            cancel: Mutex::new(None),
            state: Mutex::new(State::default()),
            shutdown: AtomicBool::new(false),
            restore_cancel: Mutex::new(None),
            gpu: Mutex::new(GpuStatus::NotProbed),
            digests: catalog::DigestCache::default(),
        })
    }
    fn begin(&self, cancel: &CancelToken) -> Result<Operation<'_>, InferenceError> {
        let guard = self.operation.try_lock().map_err(|_| {
            InferenceError::Conflict("another inference operation is in progress".into())
        })?;
        // The shutdown latch and active token publication share the same lock:
        // shutdown either sees this token or begin observes the closed latch.
        let mut active_cancel = lock(&self.cancel);
        if self.shutdown.load(Ordering::Acquire) {
            return Err(InferenceError::Cancelled);
        }
        files::check_cancel(cancel)?;
        *active_cancel = Some(cancel.clone());
        drop(active_cancel);
        Ok(Operation {
            service: self,
            _guard: guard,
        })
    }
    pub fn import(
        &self,
        source: &Path,
        name: Option<&str>,
        cancel: &CancelToken,
    ) -> Result<ManagedModel, InferenceError> {
        let _operation = self.begin(cancel)?;
        catalog::import(&self.paths, source, name, &self.digests, cancel)
    }
    pub fn catalog(&self) -> Result<Catalog, InferenceError> {
        let path = self.paths.config().join(SETTINGS);
        let settings = if path.exists() {
            Some(files::read_json(&path)?)
        } else {
            None
        };
        Ok(Catalog {
            models: catalog::list(&self.paths, &self.digests, &CancelToken::new())?,
            runtime: runtime::inspect(&self.paths)?.map(|p| p.0),
            settings,
        })
    }
    pub fn remove_model(&self, id: &str) -> Result<(), InferenceError> {
        let _operation = self.begin(&CancelToken::new())?;
        if lock(&self.state)
            .options
            .as_ref()
            .is_some_and(|o| o.model_id == id)
        {
            return Err(InferenceError::Conflict(
                "stop the loaded model before removing it".into(),
            ));
        }
        catalog::remove(&self.paths, id, &self.digests)
    }
    pub fn install_runtime(
        &self,
        source: Option<&Path>,
        cancel: &CancelToken,
    ) -> Result<RuntimeInfo, InferenceError> {
        let _operation = self.begin(cancel)?;
        runtime::install(&self.paths, source, cancel)
    }
    pub fn start(
        &self,
        options: StartOptions,
        cancel: &CancelToken,
    ) -> Result<InferenceStatus, InferenceError> {
        if lock(&self.state).restoring {
            return Err(InferenceError::Conflict(
                "saved local inference is still loading".into(),
            ));
        }
        self.start_inner(options, cancel)
    }
    fn start_inner(
        &self,
        options: StartOptions,
        cancel: &CancelToken,
    ) -> Result<InferenceStatus, InferenceError> {
        let _operation = self.begin(cancel)?;
        if options.backend == Backend::Gpu {
            return Err(InferenceError::Unavailable(
                "GPU backend cannot be proven available; select auto or CPU".into(),
            ));
        }
        self.status();
        let active = {
            let state = lock(&self.state);
            state.starting || state.process.is_some()
        };
        if active {
            return Err(InferenceError::Conflict(
                "inference is already running; stop it before restarting".into(),
            ));
        }
        if lock(&self.state).restoring {
            catalog::validate_id(&options.model_id)?;
            let metadata_path = self
                .paths
                .models()
                .join(&options.model_id)
                .join("model.json");
            let metadata: ManagedModel = files::read_json(&metadata_path)?;
            if metadata.id != options.model_id
                || metadata.path
                    != catalog::relative(
                        &self.paths,
                        &self
                            .paths
                            .models()
                            .join(&options.model_id)
                            .join("model.gguf"),
                    )?
            {
                return Err(InferenceError::Integrity(
                    "saved model metadata does not match its portable location".into(),
                ));
            }
            let mut state = lock(&self.state);
            state.options = Some(options.clone());
            state.model_name = Some(metadata.name.chars().take(128).collect());
        }
        if self
            .registry
            .provider(&ProviderId::new(LOCAL_PROVIDER_ID).unwrap())
            .is_some()
        {
            return Err(InferenceError::Conflict(
                "local-llama provider id is already registered".into(),
            ));
        }
        // Always the bytes themselves, whatever the catalog remembers of them.
        let model = catalog::verified(&self.paths, &options.model_id, &self.digests, cancel)?;
        lock(&self.state).model_name = Some(model.name.clone());
        lock(&self.state).startup_error = None;
        if model.availability != Availability::Available {
            return Err(InferenceError::Integrity(
                "model is missing or its digest changed".into(),
            ));
        }
        let (runtime, manifest) =
            runtime::inspect_with_cancel(&self.paths, cancel)?.ok_or_else(|| {
                InferenceError::NotFound("install the verified llama.cpp runtime first".into())
            })?;
        if !runtime.verified {
            return Err(InferenceError::Integrity(
                "runtime checksum verification failed".into(),
            ));
        }
        let header = crate::gguf::inspect(
            &self
                .paths
                .models()
                .join(&options.model_id)
                .join("model.gguf"),
        )?;
        let plan = plan::compose(
            &options,
            &plan::ModelFacts {
                size_bytes: model.size_bytes,
                context_limit: model.context_window,
                shape: header.shape,
            },
            runtime.gpu_supported,
            &HostResources::current(),
            &self.gpu(),
        )?;
        let memory_limit = plan::memory_limit(&plan, model.size_bytes);
        let configured = options.clone();
        let actual = StartOptions {
            backend: plan.backend,
            context_window: Some(plan.context_window),
            threads: Some(plan.threads),
            ..options
        };
        {
            let mut state = lock(&self.state);
            state.starting = true;
            state.options = Some(actual.clone());
            state.plan = Some(plan);
        }
        let result = self
            .launch(&actual, &manifest, &model.name, memory_limit, cancel)
            .and_then(|status| {
                let binding = PortableBinding {
                    version: 1,
                    autoload: true,
                    settings_file: SETTINGS.into(),
                    model_id: configured.model_id.clone(),
                    model_path: catalog::relative(
                        &self.paths,
                        &self
                            .paths
                            .models()
                            .join(&configured.model_id)
                            .join("model.gguf"),
                    )?,
                    runtime_path: catalog::relative(
                        &self.paths,
                        &runtime::directory(&self.paths)?,
                    )?,
                };
                files::write_json(&self.paths.config().join(BINDING), &binding)?;
                files::write_json(&self.paths.config().join(SETTINGS), &configured)?;
                files::check_cancel(cancel)?;
                Ok(status)
            });
        if result.is_err() {
            self.clear_process()?;
        }
        result
    }
    /// Queue saved portable inference without delaying Core's IPC readiness.
    pub fn restore_saved(self: &Arc<Self>) -> Result<bool, InferenceError> {
        if self.shutdown.load(Ordering::Acquire) {
            return Err(InferenceError::Cancelled);
        }
        if !self.paths.config().join(SETTINGS).exists() {
            return Ok(false);
        }
        let token = CancelToken::new();
        {
            let mut state = lock(&self.state);
            if state.restoring || state.starting || state.process.is_some() {
                return Ok(false);
            }
            state.restoring = true;
            state.startup_error = None;
            *lock(&self.restore_cancel) = Some(token.clone());
        }
        let service = self.clone();
        let spawned = thread::Builder::new().name("aidex-inference-restore".into()).spawn(move || {
            let options: Result<StartOptions, InferenceError> = files::read_json(&service.paths.config().join(SETTINGS));
            let saved_options = options.as_ref().ok().cloned();
            let result = options.and_then(|options| {
                files::check_cancel(&token)?;
                let binding_path = service.paths.config().join(BINDING);
                if binding_path.exists() {
                    let binding: PortableBinding = files::read_json(&binding_path)?;
                    catalog::validate_id(&options.model_id)?;
                    if binding.version != 1 || binding.settings_file != SETTINGS
                        || binding.model_id != options.model_id
                        || binding.model_path != catalog::relative(&service.paths, &service.paths.models().join(&options.model_id).join("model.gguf"))?
                        || binding.runtime_path != catalog::relative(&service.paths, &runtime::directory(&service.paths)?)? {
                        return Err(InferenceError::Integrity("saved inference binding does not match its portable settings".into()));
                    }
                    if !binding.autoload { return Ok(()); }
                }
                service.start_inner(options, &token).map(|_| ())
            });
            let mut state = lock(&service.state);
            state.restoring = false;
            if let Err(error) = result
                && error != InferenceError::Cancelled
                && !token.is_stopped()
                && !service.shutdown.load(Ordering::Acquire) {
                state.options = saved_options;
                state.startup_error = Some(match error {
                    InferenceError::Integrity(_) => "Saved model or runtime failed integrity verification.",
                    InferenceError::NotFound(_) => "Saved local model or runtime is missing from this drive.",
                    InferenceError::Invalid(_) => "Saved local inference settings are invalid.",
                    _ => "Saved local inference could not start. Retry the installed model or inspect diagnostics.",
                }.into());
            }
        });
        if let Err(error) = spawned {
            let mut state = lock(&self.state);
            state.restoring = false;
            state.startup_error = Some("Local inference startup worker could not start.".into());
            return Err(InferenceError::Unavailable(error.to_string()));
        }
        Ok(true)
    }
    /// Terminal lifecycle barrier: queued restores and active launches cannot outlive Core.
    pub fn shutdown(&self) -> Result<InferenceStatus, InferenceError> {
        self.shutdown.store(true, Ordering::Release);
        self.stop()
    }
    fn launch(
        &self,
        options: &StartOptions,
        manifest: &RuntimeManifest,
        model_name: &str,
        memory_limit: u64,
        cancel: &CancelToken,
    ) -> Result<InferenceStatus, InferenceError> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let port = listener.local_addr()?.port();
        let runtime_dir = runtime::directory(&self.paths)?;
        let scratch = self
            .paths
            .ensure_dir(&self.paths.tmp().join("local-inference"))
            .map_err(|e| InferenceError::Io(e.to_string()))?;
        let request = SandboxRequest::new(SandboxLevel::Brokered, &runtime_dir, &scratch)
            .with_mount(Mount::read_only(&runtime_dir))
            .with_mount(Mount::read_only(self.paths.models()))
            .with_network(NetworkMode::Normal)
            .with_limits(ResourceLimits {
                max_memory_bytes: Some(memory_limit),
                max_output_bytes: 1024 * 1024,
                ..ResourceLimits::default()
            });
        let plan = self
            .sandbox
            .negotiate(&request)
            .map_err(|e| InferenceError::Unavailable(e.to_string()))?;
        let command = CommandSpec::new(runtime_dir.join(&manifest.executable)).args([
            "--model".into(),
            self.paths
                .models()
                .join(&options.model_id)
                .join("model.gguf")
                .to_string_lossy()
                .into_owned(),
            "--host".into(),
            "127.0.0.1".into(),
            "--port".into(),
            port.to_string(),
            "--alias".into(),
            options.model_id.clone(),
            "--ctx-size".into(),
            options.context_window.unwrap().to_string(),
            "--threads".into(),
            options.threads.unwrap().to_string(),
            "--n-gpu-layers".into(),
            "0".into(),
            "--parallel".into(),
            "1".into(),
            "--jinja".into(),
        ]);
        drop(listener);
        files::check_cancel(cancel)?;
        let process = Arc::new(
            self.sandbox
                .spawn(&plan, command)
                .map_err(|e| InferenceError::Unavailable(e.to_string()))?,
        );
        {
            let mut state = lock(&self.state);
            state.process = Some(process.clone());
            state.endpoint = Some(format!("http://127.0.0.1:{port}/v1"));
        }
        crate::readiness::wait(&process, port, cancel, START_TIMEOUT)?;
        files::check_cancel(cancel)?;
        let mut config = ProviderConfig::new(
            ProviderId::new(LOCAL_PROVIDER_ID)
                .map_err(|e| InferenceError::Invalid(e.to_string()))?,
            ProviderKind::OpenaiCompatible,
            format!("http://127.0.0.1:{port}/v1"),
        );
        config.discover_models = false;
        config.models = vec![ModelConfig::new(
            ModelId::new(options.model_id.clone())
                .map_err(|e| InferenceError::Invalid(e.to_string()))?,
            options.context_window.unwrap(),
        )];
        let inner = OpenAiCompatibleProvider::from_config(
            &config,
            Arc::new(NoVault::default()),
            self.gate.clone(),
        )
        .map_err(|e| InferenceError::Invalid(e.to_string()))?;
        let provider =
            crate::provider::LocalProvider::new(inner, &process, &options.model_id, model_name);
        self.registry
            .register(Box::new(provider))
            .map_err(|e| InferenceError::Conflict(e.to_string()))?;
        lock(&self.state).registered = true;
        files::check_cancel(cancel)?;
        lock(&self.state).starting = false;
        Ok(self.status())
    }
    /// Host memory/CPU facts and the GPU status the next start plans with.
    /// `probe_gpu` runs the opt-in GPU probe (`nvidia-smi`, or the Apple Silicon
    /// GPU as a platform fact) once and keeps its result for later starts.
    pub fn host(&self, probe_gpu: bool) -> HostReport {
        let gpu = {
            let mut cached = lock(&self.gpu);
            if probe_gpu {
                *cached = probe_gpus(&GpuProbeOptions::default());
            }
            cached.clone()
        };
        HostReport {
            resources: HostResources::current(),
            gpu,
        }
    }
    fn gpu(&self) -> GpuStatus {
        lock(&self.gpu).clone()
    }
    pub fn cancel_operations(&self) {
        if let Some(cancel) = lock(&self.restore_cancel).as_ref() {
            cancel.cancel();
        }
        if let Some(cancel) = lock(&self.cancel).as_ref() {
            cancel.cancel();
        }
    }
    fn clear_process(&self) -> Result<(), InferenceError> {
        let mut state = lock(&self.state);
        if let Some(process) = state.process.as_ref() {
            process
                .kill_tree()
                .map_err(|e| InferenceError::Unavailable(e.to_string()))?;
            if process
                .wait_timeout(Duration::from_secs(15))
                .map_err(|e| InferenceError::Unavailable(e.to_string()))?
                .is_none()
            {
                return Err(InferenceError::Unavailable(
                    "inference process did not terminate".into(),
                ));
            }
        }
        state.process = None;
        state.starting = false;
        state.options = None;
        state.endpoint = None;
        state.model_name = None;
        state.startup_error = None;
        state.plan = None;
        if state.registered {
            let _ = self
                .registry
                .unregister(&ProviderId::new(LOCAL_PROVIDER_ID).unwrap());
            state.registered = false;
        }
        Ok(())
    }
    pub fn stop(&self) -> Result<InferenceStatus, InferenceError> {
        self.cancel_operations();
        let _guard = lock(&self.operation);
        self.clear_process()?;
        lock(&self.state).restoring = false;
        Ok(self.status())
    }
    pub fn status(&self) -> InferenceStatus {
        let mut state = lock(&self.state);
        if !state.starting && state.process.as_ref().is_some_and(|p| !p.is_running()) {
            state.process = None;
            state.options = None;
            state.endpoint = None;
            state.plan = None;
            if state.registered {
                let _ = self
                    .registry
                    .unregister(&ProviderId::new(LOCAL_PROVIDER_ID).unwrap());
                state.registered = false;
            }
        }
        InferenceStatus{state:if state.starting || state.restoring{"starting"}else if state.process.is_some(){"ready"}else if state.startup_error.is_some(){"failed"}else{"stopped"}.into(),model_name:state.model_name.clone(),startup_error:state.startup_error.clone(),model_id:state.options.as_ref().map(|o|o.model_id.clone()),backend:state.options.as_ref().map(|o|o.backend),endpoint:state.endpoint.clone(),pid:state.process.as_ref().map(|p|p.pid()),context_window:state.options.as_ref().and_then(|o|o.context_window),threads:state.options.as_ref().and_then(|o|o.threads),plan:state.plan.clone(),controls:state.process.as_ref().map(|p|p.plan().controls.clone()).unwrap_or_default(),limitations:vec!["GPU availability is not proven; auto uses CPU".into(),"Brokered runtime has a killable process tree and cleared environment; filesystem and network are not OS-confined".into(),"The runtime binds IPv4 loopback only; local applications can access its credential-free API".into()]}
    }
}
impl Drop for InferenceService {
    fn drop(&mut self) {
        self.cancel_operations();
        let _ = self.clear_process();
    }
}
