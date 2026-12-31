use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use nix::{
    sys::signal::{Signal, kill},
    unistd::Pid,
};
use portable_pty::Child;

use super::{GRACE, INTERVAL};
use crate::{End, environment::MARK, lock::locked};

/// How long killed processes have to be gone.
const KILL_TIMEOUT: Duration = Duration::from_secs(5);
/// How many processes a message names.
const MAX_NAMED: usize = 5;

/// A process the system lists that has not ended.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Listed {
    pid: i32,
    parent: i32,
    session: i32,
    /// When it was started, as the system says it: another process that has the same
    /// number later was started at another time.
    start: String,
}

#[derive(Default)]
struct State {
    /// Nothing was left at the last look, so there is nothing to look for any more.
    ended: bool,
    /// What the last look found, by number and start. A process is still known by it when
    /// the one that started it is gone.
    known: BTreeMap<i32, String>,
    /// Why the last try to end everything failed.
    failure: String,
}

/// The processes of a terminal: the session the shell leads, whatever carries the
/// terminal's mark in its environment, and what descends from any of them.
pub(crate) struct Tree {
    shell: i32,
    mark: String,
    /// The shell was waited for, so its number can belong to another process.
    reaped: AtomicBool,
    /// How often it was tried in vain to end everything.
    failures: AtomicUsize,
    state: Mutex<State>,
}

impl Tree {
    pub(crate) fn contain(child: &dyn Child, id: &str) -> Result<Self, String> {
        let shell = child.process_id().and_then(|pid| i32::try_from(pid).ok());
        Ok(Self {
            shell: shell.ok_or("the shell has no process id")?,
            mark: format!("{MARK}={id}"),
            reaped: AtomicBool::new(false),
            failures: AtomicUsize::new(0),
            state: Mutex::new(State::default()),
        })
    }

    pub(crate) fn shell_ended(&self) {
        self.reaped.store(true, Ordering::SeqCst);
    }

    pub(crate) fn has_ended(&self) -> bool {
        locked(&self.state).ended
    }

    #[cfg(test)]
    pub(crate) fn busy(&self) -> std::sync::MutexGuard<'_, impl Sized> {
        locked(&self.state)
    }

    /// End everything. An error means that something is or may be still running.
    pub(crate) fn end(&self, how: End) -> Result<(), String> {
        let failures = self.failures.load(Ordering::SeqCst);
        let mut state = locked(&self.state);
        if state.ended {
            return Ok(());
        }
        if self.failures.load(Ordering::SeqCst) != failures {
            // Another call tried it while this one waited for its turn.
            return Err(state.failure.clone());
        }
        let ended = self.end_all(&mut state, how);
        if let Err(failure) = &ended {
            self.failures.fetch_add(1, Ordering::SeqCst);
            state.failure.clone_from(failure);
            if !self.reaped.load(Ordering::SeqCst) {
                // At least the shell, also when the system does not list its processes.
                signal(self.shell, Signal::SIGKILL);
            }
        }
        state.ended = ended.is_ok();
        ended
    }

    fn end_all(&self, state: &mut State, how: End) -> Result<(), String> {
        if how == End::Hangup {
            for pid in self.look(state)? {
                signal(pid, Signal::SIGHUP);
                signal(pid, Signal::SIGCONT);
            }
            let deadline = Instant::now() + GRACE;
            while Instant::now() < deadline {
                if self.look(state)?.is_empty() {
                    return Ok(());
                }
                thread::sleep(INTERVAL);
            }
        }
        let deadline = Instant::now() + KILL_TIMEOUT;
        loop {
            // Stopped first, so that nothing new is started while the rest is looked for.
            let mut found = BTreeSet::new();
            loop {
                let new: Vec<i32> = self.look(state)?.difference(&found).copied().collect();
                if new.is_empty() || (!found.is_empty() && Instant::now() > deadline) {
                    break;
                }
                for pid in new {
                    signal(pid, Signal::SIGSTOP);
                    found.insert(pid);
                }
            }
            if found.is_empty() {
                return Ok(());
            }
            for pid in &found {
                signal(*pid, Signal::SIGKILL);
            }
            if Instant::now() > deadline {
                return Err(still_running(&found));
            }
            thread::sleep(INTERVAL);
        }
    }

    fn look(&self, state: &mut State) -> Result<BTreeSet<i32>, String> {
        // Asked before the list is made: a shell that is still in it was not waited for.
        let reaped = self.reaped.load(Ordering::SeqCst);
        let listed = platform::processes()
            .map_err(|error| format!("the running programs cannot be listed: {error}"))?;
        if !listed.iter().any(|one| one.pid == Pid::this().as_raw()) {
            return Err("the list of running programs is not complete".into());
        }
        let is_reused = reaped && listed.iter().any(|one| one.pid == self.shell);
        let tree = descendants(&listed, |one| {
            (one.session == self.shell && !is_reused)
                || state.known.get(&one.pid) == Some(&one.start)
                || platform::carries(one.pid, &self.mark)
        });
        state.known = listed
            .into_iter()
            .filter(|one| tree.contains(&one.pid))
            .map(|one| (one.pid, one.start))
            .collect();
        Ok(tree)
    }
}

/// A process that is gone or belongs to another user is told by the next look.
fn signal(pid: i32, signal: Signal) {
    let _ = kill(Pid::from_raw(pid), signal);
}

fn still_running(found: &BTreeSet<i32>) -> String {
    let named: Vec<String> = found
        .iter()
        .take(MAX_NAMED)
        .map(ToString::to_string)
        .collect();
    let more = found.len().saturating_sub(MAX_NAMED);
    let more = match more {
        0 => String::new(),
        more => format!(" and {more} more"),
    };
    format!("process {}{more} could not be ended", named.join(", "))
}

/// The processes `is_root` accepts and everything that descends from them.
fn descendants(listed: &[Listed], is_root: impl Fn(&Listed) -> bool) -> BTreeSet<i32> {
    let roots = listed.iter().filter(|one| is_root(one));
    let mut tree: BTreeSet<i32> = roots.map(|one| one.pid).collect();
    loop {
        let known = tree.len();
        for one in listed {
            if tree.contains(&one.parent) {
                tree.insert(one.pid);
            }
        }
        if tree.len() == known {
            return tree;
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod platform {
    use std::{fs, io};

    use super::Listed;

    /// Every process, from `/proc`.
    pub(super) fn processes() -> io::Result<Vec<Listed>> {
        let entries = fs::read_dir("/proc")?;
        Ok(entries
            .flatten()
            .filter_map(|entry| {
                let pid = entry.file_name().to_str()?.parse().ok()?;
                parse(
                    pid,
                    &String::from_utf8_lossy(&fs::read(entry.path().join("stat")).ok()?),
                )
            })
            .collect())
    }

    /// Read `/proc/<pid>/stat`, unless the process has ended and only waits to be reaped.
    /// One whose first thread has ended says the same while its other threads run.
    pub(super) fn parse(pid: i32, stat: &str) -> Option<Listed> {
        // Fields after the command, which is in parentheses and can hold any character:
        // state ppid pgrp session … num_threads (18th) … starttime (20th).
        let fields: Vec<&str> = stat[stat.rfind(')')? + 1..].split_whitespace().collect();
        let threads: u64 = fields.get(17)?.parse().ok()?;
        match *fields.first()? {
            "X" | "x" => return None,
            "Z" if threads <= 1 => return None,
            _ => {}
        }
        Some(Listed {
            pid,
            parent: fields.get(1)?.parse().ok()?,
            session: fields.get(3)?.parse().ok()?,
            start: (*fields.get(19)?).to_owned(),
        })
    }

    /// Whether `pid` was started with `entry` in its environment. Not told of a process of
    /// another user.
    pub(super) fn carries(pid: i32, entry: &str) -> bool {
        fs::read(format!("/proc/{pid}/environ")).is_ok_and(|environment| {
            environment
                .split(|byte| *byte == 0)
                .any(|found| found == entry.as_bytes())
        })
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use std::{
        io,
        process::{Command, Stdio},
        sync::mpsc,
        thread,
        time::Duration,
    };

    use nix::unistd::{Pid, getsid};

    use super::Listed;

    const LIST_TIMEOUT: Duration = Duration::from_secs(5);

    /// Every process, as `ps` lists them: macOS has no `/proc`.
    pub(super) fn processes() -> io::Result<Vec<Listed>> {
        // On a thread of its own, so a `ps` that hangs cannot hold up a stop.
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let mut ps = Command::new("/bin/ps");
            ps.env_clear().stdin(Stdio::null()).arg("-ax");
            for field in ["pid=", "ppid=", "stat=", "lstart="] {
                ps.args(["-o", field]);
            }
            let _ = sender.send(ps.output());
        });
        let output = receiver
            .recv_timeout(LIST_TIMEOUT)
            .map_err(|_| io::Error::other("ps did not answer"))??;
        if !output.status.success() {
            return Err(io::Error::other("ps failed"));
        }
        let lines = String::from_utf8_lossy(&output.stdout);
        Ok(lines.lines().filter_map(parse).collect())
    }

    fn parse(line: &str) -> Option<Listed> {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let [pid, parent, state, start @ ..] = fields.as_slice() else {
            return None;
        };
        if state.starts_with('Z') {
            return None;
        }
        let pid = pid.parse().ok()?;
        Some(Listed {
            pid,
            parent: parent.parse().ok()?,
            session: getsid(Some(Pid::from_raw(pid))).map_or(0, Pid::as_raw),
            start: start.join(" "),
        })
    }

    /// macOS hides the environment of its own programs, so processes are told only by
    /// their session and by the one that started them.
    pub(super) fn carries(_pid: i32, _entry: &str) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tree_is_followed_through_other_sessions() {
        let process = |pid, parent, session| Listed {
            pid,
            parent,
            session,
            start: "1".into(),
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
        let tree = descendants(&listed, |one| one.session == 5);
        assert_eq!(tree, BTreeSet::from([5, 6, 8, 9]));
        assert!(descendants(&listed, |_| false).is_empty());
    }

    #[test]
    fn this_process_is_listed_with_its_parent_and_session() {
        let listed = platform::processes().unwrap();
        let this = Pid::this();
        let found = listed.iter().find(|one| one.pid == this.as_raw()).unwrap();
        assert_eq!(found.parent, Pid::parent().as_raw());
        let session = nix::unistd::getsid(None).unwrap();
        assert_eq!(found.session, session.as_raw());
        assert!(!found.start.is_empty());
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn a_process_that_waits_to_be_reaped_has_ended() {
        let stat = |state: &str, threads: u32| {
            let middle = "-1 4194560 1 0 0 0 0 0 0 0 20 0";
            format!("7 (a ) (b) {state} 5 7 6 34816 {middle} {threads} 0 8899 0 0")
        };
        let running = platform::parse(7, &stat("S", 1)).unwrap();
        assert_eq!((running.parent, running.session), (5, 6));
        assert_eq!(running.start, "8899");
        assert_eq!(platform::parse(7, &stat("Z", 1)), None);
        assert_eq!(platform::parse(7, &stat("Z", 3)), Some(running));
    }

    #[test]
    fn a_message_names_only_a_few_processes() {
        assert_eq!(
            still_running(&BTreeSet::from([4])),
            "process 4 could not be ended"
        );
        assert_eq!(
            still_running(&(1..=7).collect()),
            "process 1, 2, 3, 4, 5 and 2 more could not be ended"
        );
    }
}
