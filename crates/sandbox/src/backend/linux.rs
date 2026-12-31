//! Linux backend: process groups, rlimits, Landlock, and user/network namespaces,
//! applied by `aidex-sandbox-exec` to itself before it `exec`s the target.

use std::{
    fs,
    io::{self, Read},
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use nix::errno::Errno;

use super::unix::{Listed, whole};
pub(crate) use super::unix::{TreeHandle, Watchdog, configure, contain};
use crate::{
    BackendCapabilities, BackendKind, Capability, Enforcement, EnforcementPlan, HelperStatus,
    Mount, MountAccess, Requirement, SandboxError,
    helper::protocol::{HelperPlan, LINUX_SYSTEM_READ_PATHS, LandlockPlan, ProbeReport},
    paths,
};

const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

/// Run `aidex-sandbox-exec --probe` and read its report.
fn run_probe(helper: &Path) -> Result<ProbeReport, String> {
    let mut child = Command::new(helper)
        .arg("--probe")
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("starting probe: {error}"))?;
    let deadline = Instant::now() + PROBE_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(5)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("probe timed out".into());
            }
            Err(error) => return Err(format!("waiting for probe: {error}")),
        }
    }
    let mut json = Vec::new();
    if let Some(mut stdout) = child.stdout.take() {
        stdout
            .read_to_end(&mut json)
            .map_err(|error| format!("reading probe: {error}"))?;
    }
    serde_json::from_slice(&json).map_err(|error| format!("parsing probe report: {error}"))
}

pub(crate) fn probe(helper: HelperStatus) -> BackendCapabilities {
    let report = match &helper {
        HelperStatus::Available { path } => run_probe(path),
        HelperStatus::Missing { reason, .. } => Err(format!("helper missing: {reason}")),
    };
    let (report, probe_error) = match report {
        Ok(report) => (report, None),
        Err(error) => (ProbeReport::default(), Some(error)),
    };
    let unavailable = |fallback: &Option<String>| {
        Enforcement::unavailable(
            probe_error
                .clone()
                .or_else(|| fallback.clone())
                .unwrap_or_else(|| "not supported by this kernel".into()),
        )
    };

    let mut facts = Vec::new();
    if let Some(error) = &probe_error {
        facts.push(format!("probe_error={error}"));
    }
    facts.push(match report.landlock_abi {
        Some(abi) => format!("landlock_abi={abi}"),
        None => "landlock_abi=unsupported".into(),
    });
    facts.push(format!("user_namespace={}", report.user_namespace));
    facts.push(format!("process_limit={}", report.process_limit));
    facts.push(format!("network_namespace={}", report.network_namespace));

    let filesystem = if report.landlock_enforced && report.landlock_abi.is_some_and(|abi| abi >= 3)
    {
        Enforcement::enforced(format!(
            "Landlock (kernel ABI v{}, ABI v3 filesystem rights handled)",
            report.landlock_abi.unwrap_or(3)
        ))
    } else if report.landlock_abi.is_some_and(|abi| abi < 3) {
        Enforcement::unavailable(
            "Landlock ABI < 3 cannot deny truncate(2) outside the mounts; Linux 6.2+ is required",
        )
    } else {
        unavailable(&report.landlock_error)
    };
    let scope_note = if report.landlock_abi.is_some_and(|abi| abi >= 6) {
        None
    } else {
        Some(
            "signals and abstract unix sockets outside the sandbox are reachable (Landlock ABI < 6)",
        )
    };
    let with_scope_note = |capability: Capability| match scope_note {
        Some(note) => capability.limited(note),
        None => capability,
    };

    let capabilities = vec![
        Capability::new(
            Requirement::ProcessTreeTermination,
            Enforcement::enforced("SIGKILL to the process group led by the target and, on a stop, to its descendants outside the group; the target dies with its parent thread (PR_SET_PDEATHSIG)"),
        )
        .limited("a descendant outside the group outlives a target that ends by itself")
        .limited("a descendant outside the group that cleared or overwrote its environment is not found once the target has ended")
        .limited("a program that runs as another user cannot be ended; the stop fails then"),
        if report.process_limit {
            Capability::new(
                Requirement::ProcessCountLimit,
                Enforcement::enforced("RLIMIT_NPROC inside a private user namespace"),
            )
            .limited("the kernel counts threads, not only processes")
        } else {
            Capability::new(
                Requirement::ProcessCountLimit,
                unavailable(&report.process_limit_error),
            )
        },
        Capability::new(
            Requirement::MemoryLimit,
            Enforcement::enforced("RLIMIT_AS per process"),
        )
        .limited("bounds virtual address space, which can be much larger than resident memory"),
        Capability::new(
            Requirement::CpuTimeLimit,
            Enforcement::enforced("RLIMIT_CPU per process (SIGKILL at the limit)"),
        ),
        Capability::new(
            Requirement::WallTimeout,
            Enforcement::enforced("parent deadline; process group SIGKILL"),
        ),
        Capability::new(
            Requirement::EnvIsolation,
            Enforcement::enforced("cleared environment plus allowlist"),
        )
        .limited("without Landlock a same-user process can read other processes' /proc/<pid>/environ unless they are non-dumpable"),
        with_scope_note(Capability::new(Requirement::FilesystemReadConfinement, filesystem.clone())),
        with_scope_note(Capability::new(Requirement::FilesystemWriteConfinement, filesystem)),
        if report.network_namespace {
            Capability::new(
                Requirement::NetworkDeny,
                Enforcement::enforced("private network namespace without interfaces"),
            )
            .limited("loopback is down too, so local servers are unreachable")
        } else {
            Capability::new(
                Requirement::NetworkDeny,
                unavailable(&report.network_namespace_error),
            )
        },
        Capability::new(
            Requirement::NetworkAllowlist,
            Enforcement::not_enforced("no enforcing egress proxy is implemented"),
        ),
        Capability::new(
            Requirement::EphemeralEnvironment,
            Enforcement::not_enforced("no container, VM, or overlay backend is implemented"),
        ),
    ];
    BackendCapabilities::build(BackendKind::LinuxLandlock, helper, capabilities, facts)
}

pub(crate) fn request_enforcement(
    capabilities: &BackendCapabilities,
    requirement: Requirement,
    _mounts: &[Mount],
) -> Enforcement {
    capabilities.enforcement(requirement)
}

fn mount_paths(plan: &EnforcementPlan, access: MountAccess) -> Result<Vec<String>, SandboxError> {
    plan.mounts
        .iter()
        .filter(|mount| mount.access == access)
        .map(|mount| paths::utf8(&mount.host_path, "mount"))
        .collect()
}

pub(crate) fn helper_plan(
    plan: &EnforcementPlan,
    mut base: HelperPlan,
) -> Result<HelperPlan, SandboxError> {
    let count = plan.applies(Requirement::ProcessCountLimit);
    let network = plan.applies(Requirement::NetworkDeny);
    base.user_namespace = count || network;
    base.network_namespace = network;
    if count {
        base.rlimits.max_tasks = plan.limits.max_processes.map(u64::from);
    }
    if plan.applies(Requirement::MemoryLimit) {
        base.rlimits.address_space_bytes = plan.limits.max_memory_bytes;
    }
    if plan.applies(Requirement::CpuTimeLimit) {
        base.rlimits.cpu_seconds = plan.limits.max_cpu_time.map(super::cpu_seconds);
    }
    if plan.applies(Requirement::FilesystemReadConfinement)
        || plan.applies(Requirement::FilesystemWriteConfinement)
    {
        base.landlock = Some(LandlockPlan {
            read_only: mount_paths(plan, MountAccess::ReadOnly)?,
            read_write: mount_paths(plan, MountAccess::ReadWrite)?,
        });
    }
    Ok(base)
}

/// Under Landlock the program must live in a mount or a read-only system path.
pub(crate) fn check_program(plan: &EnforcementPlan, program: &Path) -> Result<(), SandboxError> {
    if !plan.applies(Requirement::FilesystemReadConfinement) {
        return Ok(());
    }
    let allowed = plan
        .mounts
        .iter()
        .map(|mount| mount.host_path.as_path())
        .chain(LINUX_SYSTEM_READ_PATHS.iter().map(Path::new))
        .any(|root| paths::is_within(program, root));
    if allowed {
        Ok(())
    } else {
        Err(SandboxError::invalid(format!(
            "{} is outside every mount and system path, so Landlock would deny executing it",
            program.display()
        )))
    }
}

/// Every process that `/proc` shows. The ones with `mark` in their environment are marked.
pub(crate) fn processes(mark: &str) -> Result<Vec<Listed>, String> {
    list(Path::new("/proc"), mark, std::process::id())
}

fn list(proc: &Path, mark: &str, own: u32) -> Result<Vec<Listed>, String> {
    let failed = |error| format!("reading {}: {error}", proc.display());
    let mut listed = Vec::new();
    for entry in fs::read_dir(proc).map_err(failed)? {
        let entry = entry.map_err(failed)?;
        let name = entry.file_name();
        let Some(pid) = name.to_str().filter(|name| name.parse::<u32>().is_ok()) else {
            continue;
        };
        let path = entry.path();
        // Read before the state, which then tells whether to ask the other threads.
        let mut environment = read(&path.join("environ"))?;
        let Some(stat) = read(&path.join("stat"))? else {
            continue;
        };
        let (mut process, first_thread_ended) = parse_stat(pid, &String::from_utf8_lossy(&stat))
            .ok_or_else(|| format!("reading process {pid}: unknown format"))?;
        if first_thread_ended && !process.ended {
            environment = environment_of_threads(&path)?;
        }
        process.marked = environment.is_some_and(|environment| {
            environment
                .split(|byte| *byte == 0)
                // An environment ends with an empty entry, which marks nothing.
                .any(|found| !found.is_empty() && found == mark.as_bytes())
        });
        listed.push(process);
    }
    whole(listed, own)
}

/// Read a file of a process, as [`content`] tells.
fn read(path: &Path) -> Result<Option<Vec<u8>>, String> {
    content(path, fs::read(path))
}

/// The environment of the process at `path` as the threads that still run have it: one
/// that has ended has none.
fn environment_of_threads(path: &Path) -> Result<Option<Vec<u8>>, String> {
    let path = path.join("task");
    let Some(threads) = content(&path, fs::read_dir(&path))? else {
        return Ok(None);
    };
    for thread in threads {
        if let Some(thread) = content(&path, thread)?
            && let Some(environment) = read(&thread.path().join("environ"))?
            && !environment.is_empty()
        {
            return Ok(Some(environment));
        }
    }
    Ok(None)
}

/// What was read at `path`, which belongs to a process. Nothing when the process has ended
/// or hides it from this user. Any other failure, as too many open files, says nothing
/// about the process.
fn content<T>(path: &Path, read: io::Result<T>) -> Result<Option<T>, String> {
    match read {
        Ok(content) => Ok(Some(content)),
        Err(error) => match error.raw_os_error().map(Errno::from_raw) {
            Some(Errno::ENOENT | Errno::ESRCH | Errno::EACCES | Errno::EPERM) => Ok(None),
            _ => Err(format!("reading {}: {error}", path.display())),
        },
    }
}

/// Read the `stat` file of `pid`, and tell whether its first thread has ended. Its fields
/// after the parenthesised command: state ppid pgrp, as the 18th the number of threads,
/// and as the 20th the start in clock ticks since the system started.
fn parse_stat(pid: &str, stat: &str) -> Option<(Listed, bool)> {
    let mut fields = stat[stat.rfind(')')? + 1..].split_whitespace();
    let (state, parent, group) = (fields.next()?, fields.next()?, fields.next()?);
    let threads: u64 = fields.nth(14)?.parse().ok()?;
    let started = fields.nth(1)?.to_owned();
    let mut process = Listed::parse(pid, parent, group, state, started)?;
    // The state is the one of the first thread, and a program can go on without it.
    let first_thread_ended = process.ended;
    process.ended = first_thread_ended && threads <= 1;
    Some((process, first_thread_ended))
}

/// Whether [`processes`] has the programs of other users too: the `hidepid` option of
/// `/proc` can hide them.
pub(crate) fn lists_everyone() -> Result<bool, String> {
    shows_everyone(fs::read_to_string("/proc/self/mounts"))
}

fn shows_everyone(mounts: io::Result<String>) -> Result<bool, String> {
    let mounts = mounts.map_err(|error| format!("reading /proc/self/mounts: {error}"))?;
    let options = mounts.lines().rev().find_map(|line| {
        let mut fields = line.split_whitespace().skip(1);
        (fields.next() == Some("/proc")).then(|| fields.nth(1))?
    });
    let options = options.ok_or("the options of /proc are not known")?;
    // The kernel leaves the option out when it hides nothing.
    Ok(!options.split(',').any(|o| o.starts_with("hidepid=")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_programs_are_told_by_the_mount_of_proc() {
        let shows = |mounts: &str| shows_everyone(Ok(mounts.into()));
        let open = "proc /proc proc rw,relatime 0 0\nproc /srv/proc proc rw,hidepid=2 0 0\n";
        assert_eq!(shows(open), Ok(true));
        // The last mount is the one in use. Kernels before 5.8 write a number.
        for hidden in ["hidepid=invisible", "gid=4,hidepid=2"] {
            let mounts = format!("{open}proc /proc proc rw,relatime,{hidden} 0 0\n");
            assert_eq!(shows(&mounts), Ok(false), "{hidden}");
        }
        // Not to know it is not the same as hidden.
        assert!(shows("tmpfs /tmp tmpfs rw 0 0\n").is_err());
        let error = shows_everyone(Err(Errno::EMFILE.into())).unwrap_err();
        assert!(error.contains("Too many open files"), "{error}");
    }

    #[test]
    fn this_process_is_listed_with_its_start() {
        let own = i32::try_from(std::process::id()).unwrap();
        let find = || {
            processes("MARK=1")
                .unwrap()
                .into_iter()
                .find(|p| p.pid == own)
        };
        let listed = find().unwrap();
        assert!(!listed.ended);
        assert!(listed.started.parse::<u64>().unwrap() > 0);
        assert_eq!(find(), Some(listed));
    }

    /// The `stat` file of a program in group 70 with the command `a) b`.
    fn stat(pid: &str, state: &str, threads: u32) -> String {
        format!("{pid} (a) b) {state} 1 70 70 0 -1 0 0 0 0 0 0 0 0 0 20 0 {threads} 0 4711 0 0")
    }

    /// The state in the list is the one of the first thread only.
    #[test]
    fn a_program_without_its_first_thread_still_runs() {
        for (state, threads, ended) in [("S", 1, false), ("Z", 1, true), ("Z", 2, false)] {
            let (process, first) = parse_stat("71", &stat("71", state, threads)).unwrap();
            assert_eq!((process.ended, first), (ended, state == "Z"), "{state}");
        }

        let folder = tempfile::tempdir().unwrap();
        let add = |pid: &str, state, threads, environments: [&[u8]; 2]| {
            let path = folder.path().join(pid);
            let first = path.join("task").join(pid);
            let second = path.join("task").join("900");
            for (path, environment) in [(&path, 0), (&first, 0), (&second, 1)] {
                fs::create_dir_all(path).unwrap();
                fs::write(path.join("environ"), environments[environment]).unwrap();
            }
            fs::write(path.join("stat"), stat(pid, state, threads)).unwrap();
            second.join("environ")
        };
        let mark: &[u8] = b"HOME=/\0MARK=1\0";
        add("70", "S", 2, [b"", mark]);
        add("71", "Z", 1, [b"", b""]);
        let thread = add("72", "Z", 2, [b"", mark]);
        add("73", "Z", 2, [b"", b"MARK=2\0"]);
        let list = || list(folder.path(), "MARK=1", 70);
        let mut listed = list().unwrap();
        listed.sort_by_key(|process| process.pid);
        let found = listed.iter().map(|p| (p.pid, p.ended, p.marked));
        let expected = [
            // It has an environment of its own to show, and that is empty.
            (70, false, false),
            (71, true, false),
            (72, false, true),
            (73, false, false),
        ];
        assert_eq!(found.collect::<Vec<_>>(), expected);

        // Not to know the environment is not the same as to have none.
        fs::remove_file(&thread).unwrap();
        fs::create_dir(&thread).unwrap();
        let error = list().unwrap_err();
        assert!(error.contains(thread.to_str().unwrap()), "{error}");
    }

    /// A list that was read only in part must not pass for a whole one.
    #[test]
    fn a_process_that_cannot_be_read_makes_the_list_fail() {
        let folder = tempfile::tempdir().unwrap();
        let proc = folder.path();
        let add = |pid: &str, environment: &[u8]| {
            fs::create_dir(proc.join(pid)).unwrap();
            fs::write(proc.join(pid).join("stat"), stat(pid, "S", 1)).unwrap();
            fs::write(proc.join(pid).join("environ"), environment).unwrap();
        };
        let marked = |mark| list(proc, mark, 70).unwrap().iter().any(|p| p.marked);
        let list = |own| list(proc, "MARK=1", own);
        add("70", b"HOME=/\0MARK=1\0");
        add("71", b"MARK=12\0");
        // One that ended meanwhile, and something that is no process.
        fs::create_dir(proc.join("72")).unwrap();
        fs::create_dir(proc.join("sys")).unwrap();
        let mut listed = list(70).unwrap();
        listed.sort_by_key(|process| process.pid);
        assert_eq!(listed.len(), 2);
        assert_eq!((listed[0].pid, listed[0].marked), (70, true));
        assert_eq!((listed[1].pid, listed[1].marked), (71, false));
        assert_eq!((listed[1].parent, listed[1].group), (1, 70));
        assert_eq!(listed[1].started, "4711");
        // Anything that is marked is killed by a stop, so no other entry may count.
        assert!(marked("MARK=12"));
        for other in ["", "MARK", "MARK=", "MARK=123"] {
            assert!(!marked(other), "{other:?}");
        }
        // Without the process that reads it, it is not the list of this system.
        assert!(list(72).is_err());

        for file in ["stat", "environ"] {
            // Reading a folder fails, and not because the process has ended.
            add("73", b"");
            let path = proc.join("73").join(file);
            fs::remove_file(&path).unwrap();
            fs::create_dir(&path).unwrap();
            let error = list(70).unwrap_err();
            assert!(error.contains(path.to_str().unwrap()), "{error}");
            fs::remove_dir_all(proc.join("73")).unwrap();
        }
        add("73", b"");
        fs::write(proc.join("73").join("stat"), "73 (a) S").unwrap();
        assert!(list(70).is_err());
        assert!(super::list(&proc.join("none"), "MARK=1", 70).is_err());
    }

    #[test]
    fn only_a_process_that_ended_or_is_hidden_is_left_out() {
        for (error, left_out) in [
            (Errno::ENOENT, true),
            (Errno::ESRCH, true),
            (Errno::EACCES, true),
            (Errno::EPERM, true),
            (Errno::EMFILE, false),
            (Errno::ENFILE, false),
            (Errno::ENOMEM, false),
        ] {
            let read = content::<()>(Path::new("/proc/1/stat"), Err(error.into()));
            assert_eq!(read.is_ok(), left_out, "{error}");
        }
    }
}
