//! Containment shared by the Linux and macOS backends: a process group, and a search
//! for the descendants that left it.

use std::{
    collections::{BTreeMap, BTreeSet},
    mem,
    os::unix::process::CommandExt,
    process::{Child, Command},
    sync::{Mutex, MutexGuard, OnceLock, PoisonError},
    thread,
    time::{Duration, Instant},
};

use aidex_core::EntityId;
use nix::{
    errno::Errno,
    sys::signal::{Signal, kill, killpg},
    unistd::Pid,
};

use super::{Reach, Wait, platform};
use crate::{EnforcementPlan, Requirement, SandboxError};

/// Names the managed process in the environment of everything it starts, so a
/// descendant is still known after the process that started it has ended.
const MARK: &str = "AIDEX_PROCESS";

/// How often a stop looks in a row for processes that started while it was looking.
const MAX_LOOKS: usize = 16;

/// How long a stop waits before it looks again for what still runs. The wait doubles
/// from the first to the longest.
const FIRST_WAIT: Duration = Duration::from_millis(5);
const LONGEST_WAIT: Duration = Duration::from_millis(100);

/// How many of the programs that still run a message names.
const NAMED: usize = 5;

/// The helper (and, after `exec`, the target) leads a new process group.
pub(crate) fn configure(command: &mut Command, id: &EntityId) {
    command.process_group(0).env(MARK, id.as_str());
}

pub(crate) fn contain(child: &Child, id: &EntityId) -> Result<TreeHandle, SandboxError> {
    let pgid = i32::try_from(child.id())
        .map_err(|_| SandboxError::Spawn("process id out of range".into()))?;
    let mark = format!("{MARK}={id}");
    Ok(TreeHandle {
        pgid,
        list: Box::new(move || platform::processes(&mark)),
        lists_everyone: platform::lists_everyone,
        pause_one: |pid| kill(Pid::from_raw(pid), Signal::SIGSTOP),
        seen: Mutex::default(),
        refused: Mutex::default(),
        missed: OnceLock::new(),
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
    /// It has the variable [`MARK`] of the tree that is looked for in its environment.
    pub marked: bool,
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
            marked: false,
        })
    }
}

/// Accept the list `listed` only if it has `own`, the id of this process: a list that was
/// cut short, or that belongs to other processes, must not pass for a whole one.
pub(crate) fn whole(listed: Vec<Listed>, own: u32) -> Result<Vec<Listed>, String> {
    let own = i32::try_from(own).ok();
    if listed.iter().any(|process| Some(process.pid) == own) {
        Ok(listed)
    } else {
        Err("the list of processes is not complete".into())
    }
}

/// Read what macOS's `ps` wrote: id, parent, group, state, and start of each process.
/// `ps` can fail, write nothing and still report success.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn parse_ps(text: &str, own: u32) -> Result<Vec<Listed>, String> {
    let listed = text
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let (pid, parent, group) = (fields.next()?, fields.next()?, fields.next()?);
            let state = fields.next()?;
            let started = fields.collect::<Vec<_>>().join(" ");
            Listed::parse(pid, parent, group, state, started)
        })
        .collect();
    whole(listed, own)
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

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether `group` has no process left, not even one that waits to be reaped.
fn is_empty(group: i32) -> bool {
    killpg(Pid::from_raw(group), None) == Err(Errno::ESRCH)
}

/// Whether `group` has only programs of other users left. On Linux a program that this
/// user may signal counts until it is reaped.
fn refuses(group: i32) -> bool {
    killpg(Pid::from_raw(group), None) == Err(Errno::EPERM)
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

/// What a stop has found of a tree.
#[derive(Default)]
struct Found {
    programs: Vec<Listed>,
    /// The id and start of each that belongs to another user, so that no signal reaches it.
    refused: BTreeMap<i32, String>,
}

impl Found {
    /// Whether every program refuses a stop.
    fn all_refuse(&self) -> bool {
        self.programs
            .iter()
            .all(|p| self.refused.contains_key(&p.pid))
    }

    /// Whether one of the programs is in `refused`.
    fn has_one_of(&self, refused: &BTreeMap<i32, String>) -> bool {
        self.programs
            .iter()
            .any(|p| refused.get(&p.pid) == Some(&p.started))
    }
}

/// Repeat `attempt` until it succeeds, or until one that began after `deadline` fails.
fn retry<T>(
    deadline: Instant,
    mut attempt: impl FnMut() -> Result<T, String>,
) -> Result<T, String> {
    let remaining = || deadline.saturating_duration_since(Instant::now());
    let mut wait = FIRST_WAIT;
    loop {
        let last = remaining().is_zero();
        let result = attempt();
        if result.is_ok() || last {
            return result;
        }
        thread::sleep(wait.min(remaining()));
        wait = (wait * 2).min(LONGEST_WAIT);
    }
}

/// The failure of an attempt in [`retry`]: a last one if it is `hopeless`, and otherwise
/// one after which it is worth to look again.
fn give_up(hopeless: bool, reason: String) -> Result<Result<(), String>, String> {
    if hopeless {
        Ok(Err(reason))
    } else {
        Err(reason)
    }
}

/// Tell what still runs. Names a few, and first the ones that none of the others started:
/// they are what a person has to end.
fn still_running(left: &[Listed]) -> String {
    let ids: BTreeSet<i32> = left.iter().map(|program| program.pid).collect();
    let mut order: Vec<(bool, i32)> = left
        .iter()
        .map(|program| (ids.contains(&program.parent), program.pid))
        .collect();
    order.sort_unstable();
    let named: Vec<String> = order
        .iter()
        .take(NAMED)
        .map(|(_, p)| p.to_string())
        .collect();
    let (count, named) = (order.len(), named.join(", "));
    match count {
        1 => format!("a program is still running (process {named})"),
        ..=NAMED => format!("{count} programs are still running (processes {named})"),
        _ => {
            let more = count - NAMED;
            format!("{count} programs are still running (processes {named} and {more} more)")
        }
    }
}

fn unchecked(reason: &str) -> String {
    format!("could not check that every program ended: {reason}")
}

/// Lists the system's processes, or tells why it cannot.
type List = Box<dyn Fn() -> Result<Vec<Listed>, String> + Send + Sync>;

/// The process group holding the tree.
pub(crate) struct TreeHandle {
    pgid: i32,
    list: List,
    /// Whether `list` has the programs of other users too.
    lists_everyone: fn() -> Result<bool, String>,
    /// Pauses one process.
    pause_one: fn(i32) -> nix::Result<()>,
    /// The id and start of every program a look has found in the tree. What a stop could
    /// not end is known by it to a later one, even when nothing else tells it any more.
    seen: Mutex<BTreeMap<i32, String>>,
    /// The id and start of every program that a stop has waited for in vain, because it
    /// refuses the stop. A later one does not wait for them again.
    refused: Mutex<BTreeMap<i32, String>>,
    /// Why a part of the tree may have been missed for good: programs were killed before
    /// it was known what they had started. No later look can make up for that.
    missed: OnceLock<String>,
}

impl TreeHandle {
    /// SIGKILL what `reach` names. A stop also waits, as `wait` says, until all of it has
    /// ended, and fails when something still runs then or that cannot be told.
    pub(crate) fn kill(&self, reach: Reach, wait: Wait) -> Result<(), SandboxError> {
        match reach {
            Reach::Group => {
                self.kill_group(wait.until);
                Ok(())
            }
            Reach::Tree => self.stop(Some(self.pgid), wait),
            Reach::Strays => self.stop(None, wait),
        }
    }

    /// Whether nothing of the tree runs any more, once its target has ended. False when
    /// that cannot be told.
    pub(crate) fn is_over(&self) -> bool {
        self.missed.get().is_none() && self.look(None).is_ok_and(|left| left.is_empty())
    }

    /// Kill the group. Usually nothing is left in it. Otherwise a later stop has to know
    /// about it, so this looks what it is, until `deadline` if it has to.
    fn kill_group(&self, deadline: Instant) {
        let looked = retry(deadline, || {
            if killpg(Pid::from_raw(self.pgid), Signal::SIGKILL) == Err(Errno::ESRCH) {
                return Ok(());
            }
            self.look(Some(self.pgid)).map(drop)
        });
        if let Err(reason) = looked {
            let _ = self.missed.set(reason);
        }
    }

    /// Stop `group` and the tree's programs outside it.
    ///
    /// A signal to a group succeeds as soon as it reaches one member, and says nothing
    /// about a member that this user may not stop. So this looks and kills until a look
    /// finds nothing any more.
    fn stop(&self, mut group: Option<i32>, wait: Wait) -> Result<(), SandboxError> {
        // Once a program is killed, nothing tells any more what it had started. So for
        // half of the time none is killed before all are found. They are paused by then.
        let now = Instant::now();
        let patience = now + wait.until.saturating_duration_since(now) / 2;
        let refused = locked(&self.refused).clone();
        let (mut found, mut left) = (Found::default(), Found::default());
        let mut killed = false;
        let stopped = retry(wait.until, || {
            // Once the group is empty, its id may name another one.
            group = group.filter(|group| !is_empty(*group));
            let paused = self.pause(group, &mut found);
            if let Err(reason) = &paused {
                if Instant::now() < patience {
                    return Err(unchecked(reason));
                }
                if !found.programs.is_empty() || (group.is_some() && !killed) {
                    let _ = self.missed.set(reason.clone());
                }
            }
            send(group, &found.programs, Signal::SIGKILL);
            killed = true;
            left = mem::take(&mut found);
            paused.map_err(|reason| unchecked(&reason))?;
            if !left.programs.is_empty() {
                let running = still_running(&left.programs);
                let waits = wait.for_others && !left.has_one_of(&refused);
                return give_up(left.all_refuse() && !waits, running);
            }
            if let Some(group) = group
                && !(self.lists_everyone)().map_err(|reason| unchecked(&reason))?
            {
                let hidden = unchecked("the system hides the programs of other users");
                return give_up(!wait.for_others && refuses(group), hidden);
            }
            Ok(Ok(()))
        });
        let stopped = stopped.unwrap_or_else(Err);
        if stopped.is_err() && wait.for_others {
            locked(&self.refused).extend(left.refused);
        }
        stopped
            .and_then(|()| match self.missed.get() {
                Some(reason) => Err(unchecked(reason)),
                None => Ok(()),
            })
            .map_err(SandboxError::NotStopped)
    }

    /// Pause `group` and the tree's programs outside it, so that they start nothing while
    /// their descendants are looked for. Succeeds once all are paused that can be; `found`
    /// is then what runs of the tree. After a failure it is what is known to be paused.
    fn pause(&self, group: Option<i32>, found: &mut Found) -> Result<(), String> {
        send(group, &[], Signal::SIGSTOP);
        let mut settled = false;
        for _ in 0..MAX_LOOKS {
            let mut listed = self.look(group)?;
            let (mut paused, mut ended) = (false, BTreeSet::new());
            for program in listed.iter().filter(|p| !found.programs.contains(p)) {
                match (self.pause_one)(program.pid) {
                    Err(Errno::EPERM) => {
                        let started = program.started.clone();
                        found.refused.insert(program.pid, started);
                    }
                    Err(Errno::ESRCH) => {
                        ended.insert(program.pid);
                    }
                    _ => paused = true,
                }
            }
            // A program of another user goes on, and may start others all the time. When
            // one of them ends before it is paused, that is no sign of a tree that grows.
            let theirs = descendants(&listed, |p| found.refused.contains_key(&p.pid));
            settled = !paused && ended.is_subset(&theirs);
            listed.retain(|program| !ended.contains(&program.pid));
            found.programs = listed;
            // One that has ended may have started another, so this looks once more.
            if settled && ended.is_empty() {
                break;
            }
        }
        match settled {
            true => Ok(()),
            false => Err("new programs kept starting".into()),
        }
    }

    /// What runs of the tree now: the programs in `group`, the ones that carry the mark or
    /// were seen before, and everything that descends from them.
    fn look(&self, group: Option<i32>) -> Result<Vec<Listed>, String> {
        let mut listed = (self.list)()?;
        listed.retain(|process| !process.ended);
        let seen = locked(&self.seen).clone();
        let tree = descendants(&listed, |process| {
            Some(process.group) == group
                || seen.get(&process.pid) == Some(&process.started)
                || process.marked
        });
        listed.retain(|process| tree.contains(&process.pid));
        let found = listed.iter().map(|p| (p.pid, p.started.clone()));
        locked(&self.seen).extend(found);
        Ok(listed)
    }

    /// The group and every descendant outside it.
    pub(crate) fn tree(&self) -> Result<Vec<u32>, SandboxError> {
        let tree = self.look(Some(self.pgid)).map_err(SandboxError::Io)?;
        Ok(ids(&tree))
    }

    pub(crate) fn members(&self) -> Result<Vec<u32>, SandboxError> {
        let mut listed = (self.list)().map_err(SandboxError::Io)?;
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
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    const UNREADABLE: &str = "could not check that every program ended: ps failed";

    /// The system's processes. No program has this mark, also not one of a tree here.
    fn system() -> Result<Vec<Listed>, String> {
        platform::processes("AIDEX_PROCESS=proc_none")
    }

    /// Far more than any look or stop here needs, also on a slow machine.
    fn later() -> Wait {
        Wait::all(Instant::now() + Duration::from_secs(60))
    }

    /// For a stop that cannot succeed, and so takes this long.
    fn soon() -> Wait {
        Wait::all(Instant::now() + Duration::from_millis(600))
    }

    fn at_once() -> Wait {
        Wait::all(Instant::now())
    }

    /// Run `command` as the leader of its own group. It does not carry the mark of the tree.
    fn lead(command: &mut Command) -> (Child, TreeHandle) {
        let child = command.process_group(0).spawn().unwrap();
        let tree = contain(&child, &EntityId::generate("proc").unwrap()).unwrap();
        (child, tree)
    }

    fn unmarked() -> (Child, TreeHandle) {
        lead(Command::new("/bin/sleep").arg("60"))
    }

    /// Have `tree` see `list` in place of the system's processes. `list` gets them, whether
    /// the group still runs, and how often it was asked before.
    fn show(
        tree: &mut TreeHandle,
        list: impl Fn(Vec<Listed>, bool, usize) -> Result<Vec<Listed>, String> + Send + Sync + 'static,
    ) {
        let (group, asked) = (tree.pgid, AtomicUsize::new(0));
        tree.list = Box::new(move || {
            let listed = system()?;
            let runs = listed.iter().any(|p| p.group == group && !p.ended);
            list(listed, runs, asked.fetch_add(1, Ordering::Relaxed))
        });
    }

    fn failure(result: Result<(), SandboxError>) -> String {
        match result {
            Err(error @ SandboxError::NotStopped(_)) => error.to_string(),
            other => panic!("expected a stop that failed, got {other:?}"),
        }
    }

    /// A tree with a program that left the group. Only its parent, which leads the group,
    /// tells that it belongs to the tree. Both are ended with this value.
    struct Detached {
        leader: Child,
        tree: TreeHandle,
        program: Listed,
    }

    impl Detached {
        fn start() -> Self {
            // Job control gives the program a group of its own.
            let script = "set -m; sleep 600 & wait";
            let (mut leader, tree) = lead(Command::new("/bin/bash").args(["-c", script]));
            let mut program = None;
            let started = retry(later().until, || {
                let listed = system()?;
                program = listed
                    .into_iter()
                    .find(|p| p.parent == tree.pgid && p.group != tree.pgid);
                program.as_ref().map(|_| ()).ok_or("not started".into())
            });
            let Some(program) = program else {
                let _ = leader.kill();
                panic!("no program outside the group: {started:?}");
            };
            Self {
                leader,
                tree,
                program,
            }
        }

        fn runs(&self) -> bool {
            system()
                .unwrap()
                .iter()
                .any(|p| p.pid == self.program.pid && p.started == self.program.started && !p.ended)
        }
    }

    impl Drop for Detached {
        fn drop(&mut self) {
            if self.runs() {
                let _ = kill(Pid::from_raw(self.program.pid), Signal::SIGKILL);
            }
            let _ = self.leader.kill();
            let _ = self.leader.wait();
        }
    }

    fn program(pid: i32, parent: i32, group: i32) -> Listed {
        Listed {
            pid,
            parent,
            group,
            ended: false,
            started: String::new(),
            marked: false,
        }
    }

    #[test]
    fn a_tree_is_followed_through_other_groups() {
        let listed = [
            // Listed before its parent.
            program(9, 8, 9),
            program(5, 1, 5),
            program(6, 5, 5),
            program(8, 6, 8),
            program(20, 1, 20),
            program(21, 20, 20),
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
        let (mut child, mut tree) = unmarked();
        tree.kill(Reach::Tree, later()).unwrap();
        // Nobody has waited for the program yet, so its group is not empty.
        tree.lists_everyone = || Ok(false);
        let error = failure(tree.kill(Reach::Tree, at_once()));
        assert!(error.contains("hides the programs"), "{error}");
        // Not to wait for others is no reason to give up on this one.
        if cfg!(target_os = "linux") {
            let wait = Wait::own(soon().until);
            assert_eq!(failure(tree.kill(Reach::Tree, wait)), error);
            assert!(Instant::now() >= wait.until, "it did not wait");
        }
        // Not to know it is something else.
        tree.lists_everyone = || Err("ps failed".into());
        let error = failure(tree.kill(Reach::Tree, at_once()));
        assert_eq!(error, UNREADABLE);
        child.wait().unwrap();
        tree.kill(Reach::Tree, at_once()).unwrap();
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
        locked(&tree.seen).insert(found[0].pid, "another time".into());
        assert_eq!(tree.look(None).unwrap(), []);
        tree.kill(Reach::Tree, later()).unwrap();
        child.wait().unwrap();
    }

    #[test]
    fn an_attempt_is_repeated_until_it_succeeds_or_the_time_is_over() {
        let mut attempts = 0;
        retry(later().until, || {
            attempts += 1;
            (attempts == 4).then_some(()).ok_or(String::new())
        })
        .unwrap();
        assert_eq!(attempts, 4);

        // The last one begins when the time is over, so there are two if there is any time.
        for (deadline, least) in [(Instant::now(), 1), (soon().until, 2)] {
            let mut attempts = 0;
            let result: Result<(), String> = retry(deadline, || {
                attempts += 1;
                Err(attempts.to_string())
            });
            assert_eq!(result, Err(attempts.to_string()));
            assert!(attempts >= least, "{attempts}");
            assert!(Instant::now() >= deadline);
        }
    }

    #[test]
    fn a_failed_stop_names_what_still_runs() {
        let left = |programs: &[(i32, i32)]| {
            let listed = programs
                .iter()
                .map(|(pid, parent)| program(*pid, *parent, *pid));
            still_running(&listed.collect::<Vec<_>>())
        };
        assert_eq!(left(&[(7, 1)]), "a program is still running (process 7)");
        // The one that started the other comes first.
        assert_eq!(
            left(&[(7, 9), (9, 1)]),
            "2 programs are still running (processes 9, 7)"
        );
        let mut many = vec![(3, 90), (90, 1), (4, 3), (5, 90), (6, 90)];
        assert_eq!(
            left(&many),
            "5 programs are still running (processes 90, 3, 4, 5, 6)"
        );
        many.extend((100..240).map(|pid| (pid, 90)));
        assert_eq!(
            left(&many),
            "145 programs are still running (processes 90, 3, 4, 5, 6 and 140 more)"
        );
    }

    /// Fails unless the process `pid` is paused, or soon will be.
    fn expect_paused(pid: i32) {
        let deadline = Instant::now() + Duration::from_secs(20);
        let paused = retry(deadline, || {
            let pid = pid.to_string();
            let output = Command::new("ps")
                .args(["-o", "stat=", "-p", &pid])
                .output();
            let state = output.map_err(|error| error.to_string())?.stdout;
            let paused = state.starts_with(b"T");
            paused.then_some(()).ok_or(format!("{state:?}"))
        });
        assert_eq!(paused, Ok(()));
    }

    /// The tree is paused instead, so that it starts nothing meanwhile.
    #[test]
    fn nothing_is_killed_before_the_whole_tree_is_found() {
        let mut detached = Detached::start();
        let (leader, program) = (detached.tree.pgid, detached.program.pid);
        show(&mut detached.tree, move |listed, _, asked| {
            match asked {
                0 => expect_paused(leader),
                // The look before has found the program.
                2 => expect_paused(program),
                _ => return Ok(listed),
            }
            Err("ps failed".into())
        });
        detached.tree.kill(Reach::Tree, later()).unwrap();
        assert!(!detached.runs());
    }

    /// As when the tree has used up the processes of this user, and `ps` starts only once
    /// the tree is gone.
    #[test]
    fn a_tree_that_was_never_seen_does_not_count_as_stopped() {
        let mut detached = Detached::start();
        show(&mut detached.tree, |listed, runs, _| match runs {
            true => Err("ps failed".into()),
            false => Ok(listed),
        });
        let error = failure(detached.tree.kill(Reach::Tree, soon()));
        assert_eq!(error, UNREADABLE);
        assert_eq!(detached.tree.members(), Ok(vec![]), "the group goes on");
        assert!(detached.runs(), "it was found after all");
        // A later stop does not find it either, and says so without waiting.
        let wait = later();
        for reach in [Reach::Tree, Reach::Strays] {
            assert_eq!(failure(detached.tree.kill(reach, wait)), UNREADABLE);
        }
        assert!(Instant::now() < wait.until, "it waited");
        // Nothing is known to run, but that is not the end of it.
        assert!(!detached.tree.is_over());
    }

    #[test]
    fn a_stop_fails_when_it_cannot_see_the_end() {
        let mut detached = Detached::start();
        // The first look finds the tree, and the second one that this was all of it.
        show(&mut detached.tree, |listed, _, asked| match asked {
            0..2 => Ok(listed),
            _ => Err("ps failed".into()),
        });
        let error = failure(detached.tree.kill(Reach::Tree, soon()));
        assert_eq!(error, UNREADABLE);
        // Nothing was missed, so a later stop that can look succeeds.
        show(&mut detached.tree, |listed, _, _| Ok(listed));
        detached.tree.kill(Reach::Tree, later()).unwrap();
        assert!(!detached.runs());
    }

    #[test]
    fn a_stop_ends_what_it_finds_only_after_its_first_kill() {
        let mut detached = Detached::start();
        let program = detached.program.pid;
        // Seen once, so that it is known without its parent.
        let known = detached.tree.tree().unwrap();
        assert!(known.contains(&u32::try_from(program).unwrap()));
        show(&mut detached.tree, move |mut listed, runs, _| {
            listed.retain(|process| process.pid != program || !runs);
            Ok(listed)
        });
        detached.tree.kill(Reach::Tree, later()).unwrap();
        assert!(!detached.runs());
    }

    #[test]
    fn a_tree_that_changes_at_every_look_does_not_count_as_stopped() {
        let changing = || {
            let (child, mut tree) = unmarked();
            let group = tree.pgid;
            show(&mut tree, move |mut listed, _, asked| {
                // Each time the program looks like one that has just started.
                for process in listed.iter_mut().filter(|p| p.group == group) {
                    process.started = asked.to_string();
                }
                Ok(listed)
            });
            (child, tree)
        };
        // Programs that start others faster than they can be paused.
        let (mut child, tree) = changing();
        for reach in [Reach::Tree, Reach::Strays] {
            let error = failure(tree.kill(reach, soon()));
            assert!(error.ends_with("new programs kept starting"), "{error}");
        }
        assert!(!child.wait().unwrap().success());

        // A program of another user goes on, so waiting for it is of no use.
        let (mut child, mut tree) = changing();
        tree.pause_one = |_| Err(Errno::EPERM);
        tree.kill(Reach::Tree, later()).unwrap();
        assert!(!child.wait().unwrap().success());
    }

    /// As with `sudo make`: each look finds another program that has ended before it could
    /// be paused. That matters only if its starter cannot go on starting others.
    #[test]
    fn a_short_program_of_another_user_does_not_hide_the_tree() {
        const STARTER: i32 = i32::MAX - 1;
        const SHORT: i32 = i32::MAX - 2;
        let stop = |pause_one| {
            let (mut child, mut tree) = unmarked();
            let group = tree.pgid;
            tree.pause_one = pause_one;
            show(&mut tree, move |mut listed, _, asked| {
                // Both are in the group, so no signal is sent to these ids.
                if !is_empty(group) {
                    listed.push(program(STARTER, group, group));
                    listed.push(Listed {
                        started: asked.to_string(),
                        ..program(SHORT, STARTER, group)
                    });
                }
                Ok(listed)
            });
            let first = failure(tree.kill(Reach::Tree, soon()));
            child.wait().unwrap();
            (first, tree.kill(Reach::Tree, later()))
        };
        let (first, then) = stop(|pid| match pid {
            STARTER => Err(Errno::EPERM),
            SHORT => Err(Errno::ESRCH),
            _ => Ok(()),
        });
        // The one that has ended is not named, and nothing of the tree was missed.
        let only_starter = format!("a program is still running (process {STARTER})");
        assert_eq!((first, then), (only_starter, Ok(())));

        let (first, then) = stop(|pid| match pid {
            SHORT => Err(Errno::ESRCH),
            _ => Ok(()),
        });
        assert!(first.ends_with("new programs kept starting"), "{first}");
        assert_eq!(failure(then), first);
    }

    /// A program of another user refuses every signal, and only ends by itself.
    #[test]
    fn a_stop_waits_for_what_refuses_it_only_once() {
        const OTHER: i32 = i32::MAX - 1;
        let refuses = |pid| match pid {
            OTHER => Err(Errno::EPERM),
            _ => Ok(()),
        };
        let (mut child, mut tree) = unmarked();
        let group = tree.pgid;
        let show_other = |tree: &mut TreeHandle, looks_child_runs| {
            show(tree, move |mut listed, _, asked| {
                if asked < looks_child_runs {
                    let child = listed.iter_mut().find(|p| p.pid == group);
                    child.unwrap().ended = false;
                }
                // It is in the group, so no signal is sent to this id.
                if !is_empty(group) {
                    listed.push(program(OTHER, group, group));
                }
                Ok(listed)
            });
        };
        let waits = |tree: &TreeHandle, wait: Wait| {
            let error = failure(tree.kill(Reach::Tree, wait));
            let only_other = format!("a program is still running (process {OTHER})");
            assert_eq!(error, only_other);
            Instant::now() >= wait.until
        };
        tree.pause_one = refuses;
        // A stop that nobody waits for does not count as the one time.
        for _ in 0..2 {
            // The rest of the tree still gets its time to end.
            show_other(&mut tree, 4);
            assert!(!waits(&tree, Wait::own(later().until)));
        }
        show_other(&mut tree, 0);
        assert!(waits(&tree, soon()), "it may end by itself");
        show_other(&mut tree, 4);
        assert!(!waits(&tree, later()));
        // Another one that got the same id.
        locked(&tree.refused).insert(OTHER, "another time".into());
        assert!(waits(&tree, soon()));
        // This user may signal it now, so it will end.
        tree.pause_one = |_| Ok(());
        assert!(waits(&tree, soon()));
        assert!(waits(&tree, Wait::own(soon().until)));
        child.wait().unwrap();
        tree.kill(Reach::Tree, later()).unwrap();
    }

    /// The group of a program that ended by itself is killed, too, and what cannot be
    /// killed in it must be known to a later stop.
    #[test]
    fn a_group_that_could_not_be_looked_at_does_not_count_as_stopped() {
        let stop_after = |mut child: Child, mut tree: TreeHandle, failures, wait| {
            show(&mut tree, move |listed, _, asked| {
                let fails = asked < failures;
                (!fails).then_some(listed).ok_or("ps failed".into())
            });
            tree.kill(Reach::Group, wait).unwrap();
            child.wait().unwrap();
            show(&mut tree, |listed, _, _| Ok(listed));
            tree.kill(Reach::Strays, later())
        };
        let (child, tree) = unmarked();
        let result = stop_after(child, tree, usize::MAX, soon());
        assert_eq!(failure(result), UNREADABLE);
        // One look is enough.
        let (child, tree) = unmarked();
        stop_after(child, tree, 3, later()).unwrap();
        // Usually the group is empty, and nothing has to be looked at.
        let (mut child, tree) = unmarked();
        child.kill().unwrap();
        child.wait().unwrap();
        stop_after(child, tree, usize::MAX, soon()).unwrap();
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
                marked: false,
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
