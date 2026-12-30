//! Containment shared by the Linux and macOS backends: a process group, and a search
//! for the descendants that left it.

use std::{
    collections::{BTreeMap, BTreeSet},
    os::unix::process::CommandExt,
    process::{Child, Command},
    sync::{Mutex, MutexGuard, PoisonError},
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

/// How long a stop waits before it looks again for what still runs. The wait doubles
/// from the first to the longest.
const FIRST_WAIT: Duration = Duration::from_millis(5);
const LONGEST_WAIT: Duration = Duration::from_millis(100);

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
        seen: Mutex::default(),
    })
}

/// A process as the system lists it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Listed {
    pub pid: i32,
    pub parent: i32,
    pub group: i32,
    /// It has ended and only waits to be reaped.
    pub ended: bool,
    /// When it started, as the system writes it. Tells the process from a later one with
    /// the same id.
    pub started: String,
}

impl Listed {
    pub(crate) fn parse(
        pid: &str,
        parent: &str,
        group: &str,
        state: &str,
        started: String,
    ) -> Option<Self> {
        Some(Self {
            pid: pid.parse().ok()?,
            parent: parent.parse().ok()?,
            group: group.parse().ok()?,
            ended: state.starts_with('Z'),
            started,
        })
    }
}

/// Read what macOS's `ps` wrote: id, parent, group, state, and start of each process.
///
/// `ps` can fail, write nothing and still report success. A true list has `own`, the id
/// of this process.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn parse_ps(text: &str, own: u32) -> Result<Vec<Listed>, String> {
    let listed: Vec<Listed> = text
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let (pid, parent, group) = (fields.next()?, fields.next()?, fields.next()?);
            let state = fields.next()?;
            let started = fields.collect::<Vec<_>>().join(" ");
            Listed::parse(pid, parent, group, state, started)
        })
        .collect();
    let own = i32::try_from(own).ok();
    if listed.iter().any(|process| Some(process.pid) == own) {
        Ok(listed)
    } else {
        Err("ps left out this process".into())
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

/// Signal `group`, and each of `programs` outside it. What cannot be signalled is still
/// there at the next look.
fn send(group: Option<i32>, programs: &[Listed], signal: Signal) {
    if let Some(group) = group {
        let _ = killpg(Pid::from_raw(group), signal);
    }
    for program in programs.iter().filter(|p| Some(p.group) != group) {
        let _ = kill(Pid::from_raw(program.pid), signal);
    }
}

/// The ids of `programs`, in order.
fn ids(programs: &[Listed]) -> Vec<u32> {
    let mut ids: Vec<u32> = programs
        .iter()
        .filter_map(|program| u32::try_from(program.pid).ok())
        .collect();
    ids.sort_unstable();
    ids
}

/// Call `look`, which gives the ids of what still runs, until nothing does or `deadline`
/// has passed. It looks at least once.
fn confirm(
    mut look: impl FnMut() -> Result<Vec<u32>, String>,
    deadline: Instant,
) -> Result<(), SandboxError> {
    let mut wait = FIRST_WAIT;
    loop {
        let left = look();
        if left.as_ref().is_ok_and(Vec::is_empty) {
            return Ok(());
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(SandboxError::NotStopped(match left {
                Ok(left) => still_running(&left),
                Err(reason) => format!("could not check that every program ended: {reason}"),
            }));
        }
        thread::sleep(wait.min(remaining));
        wait = (wait * 2).min(LONGEST_WAIT);
    }
}

fn still_running(left: &[u32]) -> String {
    let ids: Vec<String> = left.iter().map(ToString::to_string).collect();
    match &ids[..] {
        [id] => format!("a program is still running (process {id})"),
        ids => format!(
            "{} programs are still running (processes {})",
            ids.len(),
            ids.join(", ")
        ),
    }
}

/// The process group holding the tree.
pub(crate) struct TreeHandle {
    pgid: i32,
    /// The entry of [`MARK`] in the environment of this tree's processes.
    mark: String,
    /// The id and start of every program a look has found in the tree. What a stop could
    /// not end is known by it to a later one, even when nothing else tells it any more.
    seen: Mutex<BTreeMap<i32, String>>,
}

impl TreeHandle {
    /// SIGKILL what `reach` names. A stop also waits until all of it has ended, and
    /// fails when something still runs at `deadline` or that cannot be told.
    pub(crate) fn kill(&self, reach: Reach, deadline: Instant) -> Result<(), SandboxError> {
        match reach {
            Reach::Group => {
                // Usually nothing was left. Otherwise a later stop has to know about it.
                if killpg(Pid::from_raw(self.pgid), Signal::SIGKILL) != Err(Errno::ESRCH) {
                    let _ = self.look(Some(self.pgid));
                }
                Ok(())
            }
            Reach::Tree => self.stop(Some(self.pgid), deadline, platform::lists_everyone()),
            Reach::Strays => self.stop(None, deadline, platform::lists_everyone()),
        }
    }

    /// Stop `group` and the tree's programs outside it. `everyone` says whether the
    /// system lists the programs of other users too.
    fn stop(
        &self,
        mut group: Option<i32>,
        deadline: Instant,
        everyone: bool,
    ) -> Result<(), SandboxError> {
        // Paused first, so that nothing starts while the descendants are looked for, and
        // they can still be told by their parent.
        send(group, &[], Signal::SIGSTOP);
        let mut found: Vec<Listed> = Vec::new();
        for _ in 0..MAX_LOOKS {
            let Ok(mut new) = self.look(group) else {
                break;
            };
            new.retain(|program| !found.iter().any(|known| known.pid == program.pid));
            if new.is_empty() {
                break;
            }
            send(group, &new, Signal::SIGSTOP);
            found.append(&mut new);
        }
        send(group, &found, Signal::SIGKILL);
        // A signal to a group succeeds as soon as it reaches one member, and says nothing
        // about a member that this user may not stop. Only a look tells what is left.
        confirm(
            || {
                // Once the group is empty, its id may name another one.
                if group
                    .is_some_and(|group| killpg(Pid::from_raw(group), None) == Err(Errno::ESRCH))
                {
                    group = None;
                }
                let left = self.look(group)?;
                send(None, &left, Signal::SIGKILL);
                if left.is_empty() && group.is_some() && !everyone {
                    return Err("the system hides the programs of other users".into());
                }
                Ok(ids(&left))
            },
            deadline,
        )
    }

    fn seen(&self) -> MutexGuard<'_, BTreeMap<i32, String>> {
        self.seen.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What runs of the tree now: the programs in `group`, the ones that carry the mark or
    /// were seen before, and everything that descends from them.
    fn look(&self, group: Option<i32>) -> Result<Vec<Listed>, String> {
        let mut listed = platform::processes()?;
        listed.retain(|process| !process.ended);
        let seen = self.seen().clone();
        let tree = descendants(&listed, |process| {
            Some(process.group) == group
                || seen.get(&process.pid) == Some(&process.started)
                || platform::carries(process.pid, &self.mark)
        });
        listed.retain(|process| tree.contains(&process.pid));
        let found = listed.iter().map(|p| (p.pid, p.started.clone()));
        self.seen().extend(found);
        Ok(listed)
    }

    /// The group and every descendant outside it.
    pub(crate) fn tree(&self) -> Result<Vec<u32>, SandboxError> {
        let tree = self.look(Some(self.pgid)).map_err(SandboxError::Io)?;
        Ok(ids(&tree))
    }

    pub(crate) fn members(&self) -> Result<Vec<u32>, SandboxError> {
        let mut listed = platform::processes().map_err(SandboxError::Io)?;
        listed.retain(|process| process.group == self.pgid && !process.ended);
        Ok(ids(&listed))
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

    /// Far more than any look or stop here needs, also on a slow machine.
    fn later() -> Instant {
        Instant::now() + Duration::from_secs(60)
    }

    /// A program that leads its own group and does not carry the mark of `tree`.
    fn unmarked() -> (Child, TreeHandle) {
        let mut command = Command::new("/bin/sleep");
        command.arg("60").process_group(0);
        let child = command.spawn().unwrap();
        let tree = contain(&child, &EntityId::generate("proc").unwrap()).unwrap();
        (child, tree)
    }

    #[test]
    fn a_tree_is_followed_through_other_groups() {
        let process = |pid: i32, parent, group| Listed {
            pid,
            parent,
            group,
            ended: false,
            started: String::new(),
        };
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
        let (mut child, tree) = unmarked();
        tree.kill(Reach::Tree, later()).unwrap();
        assert!(tree.members().unwrap().is_empty());
        // Nobody has waited for it yet, so its group still exists.
        for reach in [Reach::Group, Reach::Tree, Reach::Strays] {
            tree.kill(reach, later()).unwrap();
        }
        assert!(!child.wait().unwrap().success());
    }

    /// Where the system hides the programs of other users, a group that has any process
    /// left may hold one of them.
    #[test]
    fn a_list_without_other_users_confirms_only_an_empty_group() {
        let (mut child, tree) = unmarked();
        let group = Some(tree.pgid);
        tree.stop(group, later(), true).unwrap();
        // Nobody has waited for the program yet, so its group is not empty.
        let error = tree.stop(group, Instant::now(), false).unwrap_err();
        assert!(error.to_string().contains("hides the programs"), "{error}");
        child.wait().unwrap();
        tree.stop(group, Instant::now(), false).unwrap();
    }

    /// A stop that does not know the group any more still knows what it saw in it, but not
    /// a later program that got the same id.
    #[test]
    fn a_program_seen_once_is_told_from_a_later_one_with_its_id() {
        let (mut child, tree) = unmarked();
        assert_eq!(tree.look(None).unwrap(), []);
        let found = tree.look(Some(tree.pgid)).unwrap();
        assert_eq!(found.len(), 1);
        assert!(!found[0].started.is_empty());
        assert_eq!(tree.look(None).unwrap(), found);
        tree.seen().insert(found[0].pid, "another time".into());
        assert_eq!(tree.look(None).unwrap(), []);
        tree.kill(Reach::Tree, later()).unwrap();
        child.wait().unwrap();
    }

    #[test]
    fn a_stop_waits_for_what_is_ending_and_names_what_goes_on() {
        // One that is still ending is waited for, also when one look fails.
        let looks = Cell::new(0);
        let ending = || {
            looks.set(looks.get() + 1);
            match looks.get() {
                1 => Ok(vec![7, 9]),
                2 => Err("ps failed".into()),
                3 => Ok(vec![7]),
                _ => Ok(vec![]),
            }
        };
        confirm(ending, later()).unwrap();
        assert_eq!(looks.get(), 4);

        let failure = |left: Result<Vec<u32>, String>| {
            confirm(|| left.clone(), Instant::now())
                .unwrap_err()
                .to_string()
        };
        assert_eq!(
            failure(Ok(vec![7])),
            "a program is still running (process 7)"
        );
        assert_eq!(
            failure(Ok(vec![7, 9])),
            "2 programs are still running (processes 7, 9)"
        );
        assert_eq!(
            failure(Err("ps failed".into())),
            "could not check that every program ended: ps failed"
        );
    }

    #[test]
    fn a_ps_list_without_this_process_is_an_error() {
        let list = "    1     0     1 Ss   Mon Dec 28 06:20:33 2026    \n\
                    \x20  70     1    70 S+   Mon Dec 28 06:28:31 2026\n\
                    \x20  71    70    70 Z    Mon Dec 28 06:28:32 2026\n";
        let listed = parse_ps(list, 70).unwrap();
        assert_eq!(listed.len(), 3);
        assert_eq!(
            listed[1],
            Listed {
                pid: 70,
                parent: 1,
                group: 70,
                ended: false,
                started: "Mon Dec 28 06:28:31 2026".into(),
            }
        );
        assert!(listed[2].ended);
        assert_eq!(listed[2].parent, 70);
        // `ps` can print nothing, or a part, and still report success.
        for part in ["", "PID PPID PGID STAT STARTED\n", list] {
            assert!(parse_ps(part, 72).is_err(), "{part:?}");
        }
    }
}
