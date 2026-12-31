//! Source control the user runs from a client (`scm.*`): what changed, staging by file
//! or hunk, commits, branches, and remotes.
//!
//! These are not built-in tools, so no agent is offered them. Reads run through
//! [`read_tools`]; everything else is added to the broker's registry with
//! [`register_changes`] and passes policy, the emergency stop, and the audit log.
//!
//! Every git runs with the options and containment of the other git tools. Repository
//! hooks never run. A change takes the [`RepositoryState`] the client saw and is refused
//! as `stale`, with nothing changed, when HEAD, the branch, or the staged changes are
//! different by then.

mod branches;
mod commit;
mod diff;
mod fetch;
mod identity;
mod patch;
mod problem;
mod push;
mod remotes;
mod repository;
mod snapshot;
mod stage;
mod switch;

use std::{marker::PhantomData, path::PathBuf, time::Duration};

use aidex_core::WorkspacePath;
use aidex_events::RiskLevel;
use aidex_policy::Action;
use aidex_workspace::{Access, WorkspaceError};
use schemars::JsonSchema;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;

pub use diff::{ChangeKind, DiffTarget, FileChange, FileDiff, FileList, HunkRange, expect_digest};
pub use patch::{MAX_PATCH_BYTES, TextFile, text_change, text_diff};
pub use problem::ScmProblem;
pub use snapshot::RepositoryState;

use switch::check_branch;

use super::{GitRun, contained, require_repository, run, run_with_env, validate_rev};
use crate::{
    ExecutionPermit, InputError, PathAccess, PlanFacts, PlanParts, PlanPath, RiskProfile, Tool,
    ToolContext, ToolDescriptor, ToolError, ToolOutput, ToolPlan, ToolRegistry,
    builtin::descriptor,
    fs::{parse_path, plan_path, resolve, stat},
    schema::{normalized, parse_input},
    text,
};

/// Most bytes read of one git output (lists of changes, a file's patch).
const MAX_OUTPUT_BYTES: usize = 16 * 1024 * 1024;
/// Longest time a fetch or push may take.
const NETWORK_TIMEOUT: Duration = Duration::from_secs(600);
/// Lock key of changes to the index, branches, and working tree.
const REPOSITORY_LOCK: &str = ".git";
/// Lock key of network calls, so a slow one does not hold up staging or a commit.
const NETWORK_LOCK: &str = ".git-network";

/// The read-only source control tools.
pub fn read_tools() -> Result<ToolRegistry, ToolError> {
    let mut registry = ToolRegistry::new();
    register_reads(&mut registry)?;
    Ok(registry)
}

/// Add the read-only source control tools to `registry`.
pub fn register_reads(registry: &mut ToolRegistry) -> Result<(), ToolError> {
    registry.register(Box::new(snapshot::status_tool()?))?;
    registry.register(Box::new(diff::list_tool()?))?;
    registry.register(Box::new(diff::file_tool()?))?;
    registry.register(Box::new(branches::list_tool()?))?;
    registry.register(Box::new(push::preview_tool()?))
}

/// Add the source control tools that change something to `registry`.
pub fn register_changes(registry: &mut ToolRegistry) -> Result<(), ToolError> {
    registry.register(Box::new(stage::stage_tool()?))?;
    registry.register(Box::new(stage::unstage_tool()?))?;
    registry.register(Box::new(commit::commit_tool()?))?;
    registry.register(Box::new(switch::switch_tool()?))?;
    registry.register(Box::new(switch::create_tool()?))?;
    registry.register(Box::new(fetch::fetch_tool()?))?;
    registry.register(Box::new(push::push_tool()?))
}

/// What a tool's plan reports.
struct Planned {
    facts: PlanFacts,
    summary: String,
}

/// Facts of a call that needs nothing but the repository.
fn repository_only(ctx: &ToolContext, summary: impl Into<String>) -> Result<Planned, ToolError> {
    Ok(Planned {
        facts: contained(vec![require_repository(ctx)?]),
        summary: summary.into(),
    })
}

/// Most paths one call names.
const MAX_PATHS: usize = 2_000;

/// Where the path `raw` is, as git sees it: a link is the link itself, wherever it leads.
/// The folder that holds it must be inside the workspace.
fn entry_path(
    ctx: &ToolContext,
    field: &str,
    raw: &str,
) -> Result<(WorkspacePath, PathBuf), ToolError> {
    let path = parse_path(field, raw)?;
    let absolute = match ctx.root.resolve(&path, Access::Create) {
        Err(WorkspaceError::SymlinkLeaf(_) | WorkspaceError::EscapesRoot(_)) => {
            match path.as_str().rsplit_once('/') {
                None => ctx.root.root().join(path.as_str()),
                Some((folder, name)) => {
                    let folder = parse_path(field, folder)?;
                    resolve(ctx, field, &folder, Access::Create)?.join(name)
                }
            }
        }
        resolved => resolved.map_err(|error| ToolError::from_workspace(field, error))?,
    };
    Ok((path, absolute))
}

/// Whether a call can name the listed `path` (and `orig_path`): its name may be one that
/// workspace paths leave out, or a folder that held it may lead outside by now.
fn is_selectable(ctx: &ToolContext, path: &str, orig_path: Option<&str>) -> bool {
    [Some(path), orig_path].into_iter().flatten().all(|path| {
        !path.contains(char::REPLACEMENT_CHARACTER) && entry_path(ctx, "path", path).is_ok()
    })
}

/// [`entry_path`] of every path a call names, with the facts of the call.
fn entry_paths(
    ctx: &ToolContext,
    raw: &[String],
) -> Result<(Vec<WorkspacePath>, Vec<PlanPath>), ToolError> {
    if raw.len() > MAX_PATHS {
        return Err(ToolError::invalid(
            "paths",
            InputError::OutOfRange,
            "at most 2000 paths; name folders instead",
        ));
    }
    let mut facts = vec![require_repository(ctx)?];
    let mut paths = Vec::with_capacity(raw.len());
    for (index, value) in raw.iter().enumerate() {
        let (path, absolute) = entry_path(ctx, &format!("paths[{index}]"), value)?;
        let stat = stat(&absolute)?;
        facts.push(plan_path(
            Some(&path),
            &absolute,
            PathAccess::Read,
            &stat,
            None,
        ));
        paths.push(path);
    }
    Ok((paths, facts))
}

/// One `scm.*` tool: typed input and output around a planner and what runs.
struct ScmTool<I, O> {
    descriptor: ToolDescriptor,
    lock: Option<&'static str>,
    plan: fn(&ToolContext, &I) -> Result<Planned, ToolError>,
    run: fn(&Call<'_>, I) -> Result<O, ToolError>,
    types: PhantomData<fn(I) -> O>,
}

/// What the constructors of [`ScmTool`] differ in.
struct Effect {
    risk: RiskProfile,
    capabilities: &'static [&'static str],
    lock: Option<&'static str>,
}

impl Effect {
    fn read() -> Self {
        Self {
            risk: RiskProfile {
                spawns_process: true,
                ..RiskProfile::read_only(Action::GitRead)
            },
            capabilities: &["workspace:read", "process:git"],
            lock: None,
        }
    }

    /// Changes the repository or the working tree, never a remote.
    fn change(action: Action) -> Self {
        Self {
            risk: RiskProfile {
                base_risk: RiskLevel::Medium,
                writes_workspace: true,
                spawns_process: true,
                ..RiskProfile::read_only(action)
            },
            capabilities: &["workspace:read", "repository:write", "process:git"],
            lock: Some(REPOSITORY_LOCK),
        }
    }

    fn network(action: Action) -> Self {
        let push = action == Action::GitPush;
        Self {
            risk: RiskProfile {
                base_risk: if push {
                    RiskLevel::High
                } else {
                    RiskLevel::Medium
                },
                writes_workspace: true,
                spawns_process: true,
                network: true,
                remote_write: push,
                ..RiskProfile::read_only(action)
            },
            capabilities: &["repository:write", "network:remote", "process:git"],
            lock: Some(NETWORK_LOCK),
        }
    }
}

impl<I: JsonSchema, O: JsonSchema> ScmTool<I, O> {
    fn new(
        id: &str,
        description: &str,
        effect: Effect,
        plan: fn(&ToolContext, &I) -> Result<Planned, ToolError>,
        run: fn(&Call<'_>, I) -> Result<O, ToolError>,
    ) -> Result<Self, ToolError> {
        Ok(Self {
            descriptor: descriptor::<I, O>(id, 1, description, effect.risk, effect.capabilities)?,
            lock: effect.lock,
            plan,
            run,
            types: PhantomData,
        })
    }
}

impl<I, O> Tool for ScmTool<I, O>
where
    I: DeserializeOwned + Serialize,
    O: DeserializeOwned + Serialize,
{
    fn descriptor(&self) -> &ToolDescriptor {
        &self.descriptor
    }

    fn plan(&self, ctx: &ToolContext, input: Value) -> Result<ToolPlan, ToolError> {
        let input: I = parse_input(input)?;
        let planned = (self.plan)(ctx, &input)?;
        ToolPlan::new(
            ctx,
            &self.descriptor,
            PlanParts::new(normalized(&input)?, planned.summary).with_facts(planned.facts),
        )
    }

    fn execute(
        &self,
        ctx: &ToolContext,
        plan: &ToolPlan,
        permit: &ExecutionPermit,
    ) -> Result<ToolOutput, ToolError> {
        let input: I = parse_input(plan.input().clone())?;
        let output = (self.run)(&Call { ctx, plan, permit }, input)?;
        ToolOutput::typed(plan.summary(), &output)
    }

    fn write_locks(&self, _plan: &ToolPlan) -> Vec<String> {
        self.lock.map(str::to_owned).into_iter().collect()
    }
}

/// One permitted call and the git processes it may run.
struct Call<'a> {
    ctx: &'a ToolContext,
    plan: &'a ToolPlan,
    permit: &'a ExecutionPermit,
}

/// Standard output of a git that succeeded.
struct Output {
    bytes: Vec<u8>,
    truncated: bool,
}

impl Output {
    /// The output as one line (an object id, a ref name, which may end in a wide space).
    fn line(&self) -> String {
        String::from_utf8_lossy(self.bytes.trim_ascii()).into_owned()
    }
}

fn owned(args: &[&str]) -> Vec<String> {
    args.iter().map(|arg| (*arg).to_owned()).collect()
}

impl Call<'_> {
    fn options(writes: bool) -> GitRun {
        GitRun {
            writes,
            private: true,
            max_output: Some(MAX_OUTPUT_BYTES),
            ..GitRun::default()
        }
    }

    fn git(&self, args: Vec<String>, options: GitRun) -> Result<Output, ToolError> {
        let outcome = run(self.ctx, self.plan, self.permit, args, options, None)?;
        Ok(Output {
            bytes: outcome.output.stdout.bytes,
            truncated: outcome.output.stdout.truncated,
        })
    }

    /// Run a git that only reads.
    fn read(&self, args: Vec<String>) -> Result<Output, ToolError> {
        self.git(args, Self::options(false))
    }

    /// [`read`](Self::read) for a git that answers "nothing" with exit status 1.
    fn read_optional(&self, args: Vec<String>) -> Result<Option<Output>, ToolError> {
        match self.read(args) {
            Ok(output) => Ok(Some(output)),
            Err(ToolError::ProcessFailed {
                exit_code: Some(1), ..
            }) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Run a git that changes the index, refs, or working tree.
    fn write(&self, args: Vec<String>, stdin: Option<Vec<u8>>) -> Result<(), ToolError> {
        self.write_as(args, stdin, &[]).map(|_| ())
    }

    /// [`write`](Self::write) with further environment variables, and the line it prints.
    fn write_as(
        &self,
        args: Vec<String>,
        stdin: Option<Vec<u8>>,
        env: &[(&str, &str)],
    ) -> Result<String, ToolError> {
        let options = Self::options(true);
        let outcome = run_with_env(self.ctx, self.plan, self.permit, args, options, stdin, env)?;
        let bytes = outcome.output.stdout.bytes;
        Ok(String::from_utf8_lossy(bytes.trim_ascii()).into_owned())
    }

    /// The commit `rev` names, or `None` when nothing does. `rev` is a full ref name, an
    /// object id, or a name that passed `check_commitish`.
    fn commit_id(&self, rev: &str) -> Result<Option<String>, ToolError> {
        let commit = format!("{rev}^{{commit}}");
        let args = owned(&[
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            &commit,
        ]);
        Ok(self
            .read_optional(args)?
            .map(|output| output.line())
            .filter(|oid| is_object_id(oid)))
    }

    /// The commit a client means by `name`, which passed `check_commitish`, and the branch
    /// it belongs to. A name `scm.branches` lists is that branch, also when a tag has the
    /// same name; git itself would take the tag.
    fn named_commit(&self, name: &str) -> Result<Option<Named>, ToolError> {
        if !is_object_id(name) && check_branch("name", name).is_ok() {
            for branch in [format!("refs/heads/{name}"), format!("refs/remotes/{name}")] {
                if let Some(oid) = self.commit_id(&branch)? {
                    let branch = Some(branch);
                    return Ok(Some(Named { oid, branch }));
                }
            }
        }
        let oid = self.commit_id(name)?;
        Ok(oid.map(|oid| Named { oid, branch: None }))
    }
}

/// See [`Call::named_commit`].
struct Named {
    oid: String,
    /// Full name of the branch.
    branch: Option<String>,
}

/// Whether `text` is a full object id (SHA-1 or SHA-256).
fn is_object_id(text: &str) -> bool {
    matches!(text.len(), 40 | 64) && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// A branch, a tag, or a revision like `HEAD~2`: neither an option, nor a range, nor what
/// git leaves out (`^name`).
fn check_commitish(field: &str, name: &str) -> Result<(), ToolError> {
    if name.starts_with('^') {
        return Err(ToolError::invalid(
            field,
            InputError::InvalidValue,
            "a revision must not start with `^`",
        ));
    }
    check_branch(field, name).or_else(|_| validate_rev(field, name, false))
}

/// Longest commit subject or author shown, in bytes, so that a list of commits fits one
/// message whatever the commits hold.
const MAX_LABEL_BYTES: usize = 512;

fn label(text: &str) -> String {
    text::truncate(text, MAX_LABEL_BYTES)
}

/// A page of a list: at most `limit` items and [`PAGE_BYTES`] of JSON.
struct Page<T> {
    items: Vec<T>,
    offset: u32,
    total: u32,
    next_offset: Option<u32>,
}

/// Most bytes of JSON in one page, so a result fits one message with room to spare.
const PAGE_BYTES: usize = 640 * 1024;
const DEFAULT_PAGE: u32 = 500;
const MAX_PAGE: u32 = 2_000;

fn page<S, T: Serialize>(
    all: &[S],
    offset: u32,
    limit: Option<u32>,
    mut item: impl FnMut(&S) -> T,
) -> Page<T> {
    let limit = limit.unwrap_or(DEFAULT_PAGE).clamp(1, MAX_PAGE) as usize;
    let start = (offset as usize).min(all.len());
    let mut items = Vec::new();
    let mut bytes = 0;
    for source in all[start..].iter().take(limit) {
        let next = item(source);
        bytes += serde_json::to_vec(&next).map_or(PAGE_BYTES, |json| json.len());
        if bytes > PAGE_BYTES && !items.is_empty() {
            break;
        }
        items.push(next);
    }
    let end = start + items.len();
    let count = |value: usize| u32::try_from(value).unwrap_or(u32::MAX);
    Page {
        items,
        offset: count(start),
        total: count(all.len()),
        next_offset: (end < all.len()).then(|| count(end)),
    }
}
