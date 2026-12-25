//! Containment shared by the Linux and macOS backends: a process group, and a search
//! for the descendants that left it.

use std::{
    collections::BTreeSet,
    os::unix::process::CommandExt,
    process::{Child, Command},
    thread,
    time::{Duration, Instant},
};

use aidex_core::EntityId;
use nix::{
    errno::Errno,
    sys::signal::{Signal, kill, killpg},
    unistd::Pid,
};

use super::{Reach, platform};
use crate::{EnforcementPlan, Requirement, SandboxError};

/// Names the managed process in the environment of everything it starts, so a
/// descendant is still known after the process that started it has ended.
const MARK: &str = "AIDEX_PROCESS";

/// How often one stop looks for processes that started while it was looking.
const MAX_LOOKS: usize = 16;

/// How long a stop waits for processes that are already ending, and how often it looks.
const ENDING_TIMEOUT: Duration = Duration::from_secs(1);
const ENDING_INTERVAL: Duration = Duration::from_millis(10);

/// The helper (and, after `exec`, the target) leads a new process group.
pub(crate) fn configure(command: &mut Command, id: &EntityId) {
    command.process_group(0).env(MARK, id.as_str());
}

pub(crate) fn contain(child: &Child, id: &EntityId) -> Result<TreeHandle, SandboxError> {
    let pgid = i32::try_from(child.id())
        .map_err(|_| SandboxError::Spawn("process id out of range".into()))?;
    Ok(TreeHandle {
        pgid,
        mark: format!("{MARK}={id}"),
    })
}

/// A live process as the system lists it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Listed {
    pub pid: i32,
    pub parent: i32,
    pub group: i32,
}

impl Listed {
    /// Read `parent` and `group` of a process, unless `state` says that it has
    /// ended and only waits to be reaped.
    pub(crate) fn parse(pid: &str, parent: &str, group: &str, state: &str) -> Option<Self> {
        if state.starts_with('Z') {
            return None;
        }
        Some(Self {
            pid: pid.parse().ok()?,
            parent: parent.parse().ok()?,
            group: group.parse().ok()?,
        })
    }
}

/// The processes `root` accepts and everything that descends from them.
fn descendants(listed: &[Listed], root: impl Fn(&Listed) -> bool) -> BTreeSet<i32> {
    let mut tree: BTreeSet<i32> = listed.iter().filter(|p| root(p)).map(|p| p.pid).collect();
    loop {
        let known = tree.len();
        for process in listed {
            if tree.contains(&process.parent) {
                tree.insert(process.pid);
            }
        }
        if tree.len() == known {
            return tree;
        }
    }
}

/// Kill a group with `signal`; `members` lists what runs in it.
///
/// `ended_refuses` is set on macOS: a group whose processes are all ending, or only wait
/// to be reaped, answers EPERM there, as after another stop at the same moment. Elsewhere
/// EPERM always means a program that this user may not stop, and `members` may not show it.
fn end_group(
    signal: impl Fn() -> nix::Result<()>,
    members: impl Fn() -> Result<Vec<u32>, SandboxError>,
    ended_refuses: bool,
) -> nix::Result<()> {
    let started = Instant::now();
    loop {
        match signal() {
            Ok(()) | Err(Errno::ESRCH) => return Ok(()),
            Err(Errno::EPERM) if ended_refuses => match members() {
                Ok(members) if members.is_empty() => return Ok(()),
                Ok(_) if started.elapsed() < ENDING_TIMEOUT => thread::sleep(ENDING_INTERVAL),
                _ => return Err(Errno::EPERM),
            },
            Err(error) => return Err(error),
        }
    }
}

/// The process group holding the tree.
pub(crate) struct TreeHandle {
    pgid: i32,
    /// The entry of [`MARK`] in the environment of this tree's processes.
    mark: String,
}

impl TreeHandle {
    /// SIGKILL what `reach` names.
    pub(crate) fn kill(&self, reach: Reach) -> Result<(), SandboxError> {
        match reach {
            Reach::Group => self.kill_group(),
            Reach::Tree => {
                // Stopped first, so that it starts nothing while its descendants are
                // looked for, and they can still be told by their parent.
                let _ = killpg(Pid::from_raw(self.pgid), Signal::SIGSTOP);
                let strays = self.kill_strays(Some(self.pgid));
                self.kill_group().and(strays)
            }
            Reach::Strays => self.kill_strays(None),
        }
    }

    fn kill_group(&self) -> Result<(), SandboxError> {
        end_group(
            || killpg(Pid::from_raw(self.pgid), Signal::SIGKILL),
            || self.members(),
            cfg!(target_os = "macos"),
        )
        .map_err(|error| SandboxError::Io(format!("killing process group {}: {error}", self.pgid)))
    }

    /// SIGKILL the tree's processes outside `group`: the ones that carry its mark or
    /// descend from the group or from one another.
    fn kill_strays(&self, group: Option<i32>) -> Result<(), SandboxError> {
        let mut strays = BTreeSet::new();
        let mut result = Ok(());
        for _ in 0..MAX_LOOKS {
            let listed = match platform::processes() {
                Ok(listed) => listed,
                Err(error) => {
                    result = Err(error);
                    break;
                }
            };
            let in_group = |process: &Listed| Some(process.group) == group;
            let mut found = descendants(&listed, |process| {
                in_group(process)
                    || strays.contains(&process.pid)
                    || platform::carries(process.pid, &self.mark)
            });
            for process in listed.iter().filter(|process| in_group(process)) {
                found.remove(&process.pid);
            }
            let new: Vec<i32> = found.difference(&strays).copied().collect();
            if new.is_empty() {
                break;
            }
            for pid in new {
                let _ = kill(Pid::from_raw(pid), Signal::SIGSTOP);
                strays.insert(pid);
            }
        }
        for pid in strays {
            match kill(Pid::from_raw(pid), Signal::SIGKILL) {
                Ok(()) | Err(Errno::ESRCH) => {}
                Err(error) => {
                    result = Err(SandboxError::Io(format!("killing process {pid}: {error}")));
                }
            }
        }
        result
    }

    /// The group and every descendant outside it.
    pub(crate) fn tree(&self) -> Result<Vec<u32>, SandboxError> {
        let tree = descendants(&platform::processes()?, |process| {
            process.group == self.pgid || platform::carries(process.pid, &self.mark)
        });
        Ok(tree
            .into_iter()
            .filter_map(|pid| u32::try_from(pid).ok())
            .collect())
    }

    pub(crate) fn members(&self) -> Result<Vec<u32>, SandboxError> {
        let mut members: Vec<u32> = platform::processes()?
            .into_iter()
            .filter(|process| process.group == self.pgid)
            .filter_map(|process| u32::try_from(process.pid).ok())
            .collect();
        members.sort_unstable();
        Ok(members)
    }
}

/// Unix limits are kernel-enforced rlimits; no sampling watchdog is needed.
pub(crate) struct Watchdog;

impl Watchdog {
    pub(crate) fn for_plan(_plan: &EnforcementPlan) -> Option<Self> {
        None
    }

    pub(crate) fn check(&mut self, _tree: &TreeHandle) -> Option<Requirement> {
        None
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    #[test]
    fn a_tree_is_followed_through_other_groups() {
        let process = |pid, parent, group| Listed { pid, parent, group };
        let listed = [
            // Listed before its parent.
            process(9, 8, 9),
            process(5, 1, 5),
            process(6, 5, 5),
            process(8, 6, 8),
            process(20, 1, 20),
            process(21, 20, 20),
        ];
        let tree = descendants(&listed, |process| process.group == 5);
        assert_eq!(tree, BTreeSet::from([5, 6, 8, 9]));
        assert!(descendants(&listed, |_| false).is_empty());
    }

    #[test]
    fn a_group_that_only_waits_to_be_reaped_is_stopped() {
        let id = EntityId::new("proc").unwrap();
        let mut command = Command::new("/bin/sleep");
        command.arg("60");
        configure(&mut command, &id);
        let mut child = command.spawn().unwrap();
        let tree = contain(&child, &id).unwrap();
        tree.kill(Reach::Tree).unwrap();
        let started = Instant::now();
        while !tree.members().unwrap().is_empty() {
            assert!(started.elapsed() < Duration::from_secs(30), "still running");
        }
        // Nobody has waited for it yet, so its group still exists.
        for reach in [Reach::Group, Reach::Tree, Reach::Strays] {
            tree.kill(reach).unwrap();
        }
        assert!(!child.wait().unwrap().success());
    }

    #[test]
    fn a_refused_stop_counts_only_when_nothing_runs() {
        let refused = || Err(Errno::EPERM);
        let nothing = || Ok(vec![]);
        assert_eq!(end_group(refused, nothing, true), Ok(()));
        // On Linux a program of another user can run without being listed.
        assert_eq!(end_group(refused, nothing, false), Err(Errno::EPERM));
        let unknown = || Err(SandboxError::Io("listing processes".into()));
        assert_eq!(end_group(refused, unknown, true), Err(Errno::EPERM));
        // One that goes on running is never counted as stopped.
        assert_eq!(end_group(refused, || Ok(vec![7]), true), Err(Errno::EPERM));
        // One that is still ending is waited for.
        let looks = Cell::new(0);
        let ending = || {
            looks.set(looks.get() + 1);
            Ok(if looks.get() < 3 { vec![7] } else { vec![] })
        };
        assert_eq!(end_group(refused, ending, true), Ok(()));
        assert_eq!(looks.get(), 3);
    }

    #[test]
    fn a_process_that_ended_is_not_listed() {
        let live = Some(Listed {
            pid: 7,
            parent: 1,
            group: 7,
        });
        assert_eq!(Listed::parse("7", "1", "7", "Ss+"), live);
        assert_eq!(Listed::parse("7", "1", "7", "Z+"), None);
        assert_eq!(Listed::parse("PID", "PPID", "PGID", "STAT"), None);
    }
}
