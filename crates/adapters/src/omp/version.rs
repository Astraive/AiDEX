//! Which version of OMP a program is, and whether it starts.
use crate::state::error;
use aidex_native_sessions::RuntimeError;
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    ffi::OsStr,
    io::{BufRead, BufReader, Read, Write},
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc::{Receiver, RecvTimeoutError, channel},
    time::{Duration, Instant},
};
/// The version of OMP that AiDEX is tested with, and comes with.
pub const TESTED_OMP: &str = "18.8.7";
/// Whether AiDEX is tested with a version of OMP. Any other one may work too,
/// so it is started all the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OmpCompatibility {
    Tested,
    Untested,
}
impl OmpCompatibility {
    pub fn of(version: &str) -> Self {
        if version == TESTED_OMP {
            Self::Tested
        } else {
            Self::Untested
        }
    }
}
/// The version in what `omp --version` prints, which is `omp/18.8.7`.
pub(crate) fn printed_version(output: &str) -> Option<String> {
    let line = output.trim().lines().next()?;
    let version = line.strip_prefix("omp/").unwrap_or(line);
    let version = version.strip_prefix('v').unwrap_or(version);
    let known = version.len() <= 64
        && version.starts_with(|c: char| c.is_ascii_digit())
        && version
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'));
    known.then(|| version.to_owned())
}
/// The version `program` says it is, within `limit`. `path` is the `PATH` it
/// gets: the OMP that came with AiDEX needs none, and one that a package
/// manager installed finds Bun there.
pub fn omp_version(program: &Path, path: &OsStr, limit: Duration) -> Result<String, RuntimeError> {
    let alone = Alone::new()?;
    let mut omp = alone.start(program, path, &["--version"], limit)?;
    drop(omp.child.stdin.take());
    let mut printed = String::new();
    while let Some(line) = omp.line()? {
        printed.push_str(&line);
        printed.push('\n');
    }
    if !omp.ended()? {
        return Err(omp.failure("`omp --version` failed"));
    }
    printed_version(&printed).ok_or_else(|| omp.failure("OMP did not say which version it is"))
}
/// Start `program` the way AiDEX talks to it and check that it answers, within
/// `limit`. It gets an empty home, `path` and a model nobody serves, so it
/// uses no account and no network, and nothing of it stays.
pub fn test_omp(program: &Path, path: &OsStr, limit: Duration) -> Result<(), RuntimeError> {
    let alone = Alone::new()?;
    // OMP does not start without a model.
    alone.write(
        "model.js",
        "export default pi => pi.registerProvider(\"aidex-self-test\", {\
         baseUrl: \"http://127.0.0.1:9/v1\", apiKey: \"NONE\", api: \"openai-completions\", \
         models: [{id: \"none\", name: \"none\", reasoning: false, input: [\"text\"], \
         cost: {input: 0, output: 0, cacheRead: 0, cacheWrite: 0}, \
         contextWindow: 1000, maxTokens: 100}]});\n",
    )?;
    alone.write(
        "settings.yml",
        &json!({
            "launch": {"enabled": false},
            "lsp": {"shared": false},
            "startup": {"setupWizard": false},
            "marketplace": {"autoUpdate": "off"},
        })
        .to_string(),
    )?;
    let mut omp = alone.start(
        program,
        path,
        &[
            "--mode",
            "rpc",
            "--no-session",
            "--no-lsp",
            "--config",
            "settings.yml",
            "--extension",
            "model.js",
        ],
        limit,
    )?;
    omp.wait_for(|frame| frame["type"] == "ready")?;
    omp.send(json!({"type": "negotiate_protocol", "id": "protocol", "protocolVersion": 2}))?;
    omp.wait_for(|frame| frame["id"] == "protocol")?;
    omp.send(json!({"type": "get_state", "id": "state"}))?;
    let state = omp.wait_for(|frame| frame["id"] == "state")?;
    if state["success"] != true {
        return Err(omp.failure("OMP started but did not answer"));
    }
    // It ends once nothing more can come.
    drop(omp.child.stdin.take());
    while omp.line()?.is_some() {}
    if !omp.ended()? {
        return Err(omp.failure("OMP started but did not end the way it should"));
    }
    Ok(())
}
/// A folder that is all a program sees of this computer.
struct Alone(tempfile::TempDir);
impl Alone {
    fn new() -> Result<Self, RuntimeError> {
        let folder = tempfile::Builder::new().prefix("aidex-omp-").tempdir();
        let folder = folder.map_err(|e| unavailable(&e))?;
        for name in ["home", "tmp"] {
            std::fs::create_dir(folder.path().join(name)).map_err(|e| unavailable(&e))?;
        }
        Ok(Self(folder))
    }
    fn write(&self, name: &str, text: &str) -> Result<(), RuntimeError> {
        std::fs::write(self.0.path().join(name), text).map_err(|e| unavailable(&e))
    }
    fn start(
        &self,
        program: &Path,
        path: &OsStr,
        args: &[&str],
        limit: Duration,
    ) -> Result<Omp, RuntimeError> {
        let folder = self.0.path();
        let mut command = Command::new(program);
        command
            .args(args)
            .current_dir(folder)
            .env_clear()
            .env("PATH", path)
            .env("PI_AUTO_QA", "0")
            .env("OMP_SKIP_SETUP", "1")
            .env("BUN_RUNTIME_TRANSPILER_CACHE_PATH", "0")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for name in ["HOME", "USERPROFILE", "APPDATA", "LOCALAPPDATA"] {
            command.env(name, folder.join("home"));
        }
        for name in ["TMPDIR", "TEMP", "TMP"] {
            command.env(name, folder.join("tmp"));
        }
        // Windows programs do not start without them.
        for name in ["SystemRoot", "SystemDrive", "windir"] {
            if let Some(value) = std::env::var_os(name) {
                command.env(name, value);
            }
        }
        let mut child = command.spawn().map_err(|e| {
            error(
                "launch_failed",
                &format!("OMP could not be started from {}: {e}", program.display()),
            )
        })?;
        let (sender, lines) = channel();
        let output = BufReader::new(child.stdout.take().unwrap());
        std::thread::spawn(move || {
            for line in output.lines().map_while(Result::ok) {
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        let (sender, problem) = channel();
        let errors = child.stderr.take().unwrap();
        std::thread::spawn(move || {
            let mut text = Vec::new();
            let _ = errors.take(64 * 1024).read_to_end(&mut text);
            let _ = sender.send(String::from_utf8_lossy(&text).into_owned());
        });
        Ok(Omp {
            child,
            lines,
            problem,
            deadline: Instant::now() + limit,
        })
    }
}
fn unavailable(e: &std::io::Error) -> RuntimeError {
    error(
        "state_unavailable",
        &format!("A temporary folder for OMP could not be made: {e}"),
    )
}
/// An OMP that was started alone. It does not outlive this.
struct Omp {
    child: Child,
    lines: Receiver<String>,
    problem: Receiver<String>,
    deadline: Instant,
}
impl Omp {
    /// The next line it prints; `None` once it prints no more.
    fn line(&mut self) -> Result<Option<String>, RuntimeError> {
        let left = self.deadline.saturating_duration_since(Instant::now());
        match self.lines.recv_timeout(left) {
            Ok(line) => Ok(Some(line)),
            Err(RecvTimeoutError::Disconnected) => Ok(None),
            Err(RecvTimeoutError::Timeout) => Err(self.too_slow()),
        }
    }
    fn wait_for(&mut self, wanted: impl Fn(&Value) -> bool) -> Result<Value, RuntimeError> {
        while let Some(line) = self.line()? {
            if let Ok(frame) = serde_json::from_str::<Value>(&line)
                && wanted(&frame)
            {
                return Ok(frame);
            }
        }
        Err(self.failure("OMP ended before it answered"))
    }
    fn send(&mut self, command: Value) -> Result<(), RuntimeError> {
        let sent = self
            .child
            .stdin
            .as_mut()
            .map(|input| writeln!(input, "{command}").and_then(|()| input.flush()));
        match sent {
            Some(Ok(())) => Ok(()),
            _ => Err(self.failure("OMP ended before it answered")),
        }
    }
    /// Whether it ended without an error.
    fn ended(&mut self) -> Result<bool, RuntimeError> {
        loop {
            match self.child.try_wait() {
                Ok(Some(status)) => return Ok(status.success()),
                Ok(None) if Instant::now() < self.deadline => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                _ => return Err(self.too_slow()),
            }
        }
    }
    fn too_slow(&mut self) -> RuntimeError {
        self.failure("OMP did not answer in time")
    }
    /// `what` went wrong, with what the program said about it.
    fn failure(&mut self, what: &str) -> RuntimeError {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let said = self.problem.recv_timeout(Duration::from_secs(1));
        let said = said.unwrap_or_default();
        let said: String = said.trim().chars().take(600).collect();
        if said.is_empty() {
            return error("launch_failed", &format!("{what}."));
        }
        let said = aidex_events::redact_text(&said).into_owned();
        error("launch_failed", &format!("{what}. It said: {said}"))
    }
}
impl Drop for Omp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_version_is_read_and_only_the_tested_one_counts_as_tested() {
        for (output, expected) in [
            ("omp/18.8.7\n", Some("18.8.7")),
            ("18.8.7", Some("18.8.7")),
            ("omp/v19.0.0-beta.1+2\nmore", Some("19.0.0-beta.1+2")),
            ("", None),
            ("omp: command not found", None),
            ("omp/", None),
        ] {
            assert_eq!(printed_version(output).as_deref(), expected, "{output}");
        }
        assert_eq!(OmpCompatibility::of("18.8.7"), OmpCompatibility::Tested);
        for other in ["18.8.6", "18.8.70", "19.8.9"] {
            assert_eq!(OmpCompatibility::of(other), OmpCompatibility::Untested);
        }
    }
    #[cfg(unix)]
    #[test]
    fn a_program_that_is_no_omp_is_told_from_one_that_starts() {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().unwrap();
        let limit = Duration::from_secs(20);
        let program = |name: &str, script: &str| {
            let path = folder.path().join(name);
            std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            path
        };
        // Only what a shell has built in, because there is no `PATH`.
        let none = OsStr::new("");
        // A script another test's child still has open cannot be started yet.
        fn once_free<T>(run: impl Fn() -> Result<T, RuntimeError>) -> Result<T, RuntimeError> {
            loop {
                match run() {
                    Err(e) if e.message.contains("os error 26") => {
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    result => break result,
                }
            }
        }
        let omp = program(
            "omp",
            r#"[ -z "$PATH" ] && [ -d "$HOME" ] || exit 3
[ "$1" = --version ] && { echo omp/18.8.7; exit; }
echo '{"type":"ready","protocolVersion":1}'
while read -r line; do case $line in
*'"negotiate_protocol"'*) echo '{"type":"response","id":"protocol","success":true}' ;;
*'"get_state"'*) echo '{"type":"response","id":"state","success":true}' ;;
esac; done"#,
        );
        assert_eq!(
            once_free(|| omp_version(&omp, none, limit)).unwrap(),
            "18.8.7"
        );
        once_free(|| test_omp(&omp, none, limit)).unwrap();
        let broken = program("broken", "echo 'no library' >&2; exit 127");
        for e in [
            once_free(|| omp_version(&broken, none, limit)).unwrap_err(),
            once_free(|| test_omp(&broken, none, limit)).unwrap_err(),
        ] {
            assert_eq!(e.code, "launch_failed");
            assert!(e.message.contains("no library"), "{e}");
        }
        let silent = program("silent", "read -r line; read -r line; read -r line");
        let e = once_free(|| test_omp(&silent, none, Duration::from_secs(1))).unwrap_err();
        assert!(e.message.contains("in time"), "{e}");
        let missing = omp_version(&folder.path().join("missing"), none, limit).unwrap_err();
        assert_eq!(missing.code, "launch_failed");
    }
}
