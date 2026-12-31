//! Programs of another user, which no signal of this one reaches, as `sudo` starts them.
//! As root on Linux a test runs itself again as an unprivileged user, next to a copy of
//! `setpriv` that belongs to a second one. On a CI machine it uses `sudo`. Anywhere else
//! it only says that it was skipped.
//!
//! Other crates use this file too, so it needs nothing but the standard library and
//! `tempfile`.
#![allow(dead_code)]

use std::{
    fmt::Display,
    os::unix::fs::{PermissionsExt, chown},
    path::Path,
    process::Command,
    sync::atomic::{AtomicU32, Ordering},
};

/// Set for a test that root runs again as [`UNPRIVILEGED`]: the folder made by `rerun`.
const RERUN: &str = "AIDEX_TEST_OTHER_USER";
const UNPRIVILEGED: u32 = 65534;
const OTHER: u32 = 65533;

/// A number of seconds for `sleep` that nothing else uses.
pub fn marker() -> String {
    static NEXT: AtomicU32 = AtomicU32::new(10);
    let index = NEXT.fetch_add(1, Ordering::Relaxed);
    format!("{}{index}", 1_000_000 + std::process::id())
}

/// Programs of another user, known by the marker in their command line. They are ended
/// with this value.
pub struct Stubborn<'a> {
    user: &'a OtherUser,
    pub marker: String,
}

impl<'a> Stubborn<'a> {
    pub fn new(user: &'a OtherUser) -> Self {
        let marker = marker();
        Self { user, marker }
    }

    /// The ids of the ones that run.
    pub fn programs(&self) -> Vec<String> {
        self.user.programs(&self.marker)
    }

    pub fn end(&self) {
        for pid in self.programs() {
            self.user.run(&["kill", "-9", &pid]);
        }
    }
}

impl Drop for Stubborn<'_> {
    fn drop(&mut self) {
        self.end();
    }
}

/// Runs commands as a user whose programs this one may not signal.
pub struct OtherUser {
    command: Vec<String>,
    id: String,
}

impl OtherUser {
    fn new(command: &[&str]) -> Option<Self> {
        let mut user = Self {
            command: command.iter().map(ToString::to_string).collect(),
            id: String::new(),
        };
        user.id = user.run(&["id", "-u"]).trim().to_owned();
        (!user.id.is_empty() && user.id != own_id()).then_some(user)
    }

    /// `program` as a command of a shell, run by this user.
    pub fn shell(&self, program: &str) -> String {
        format!("'{}' {program}", self.command.join("' '"))
    }

    fn run(&self, args: &[&str]) -> String {
        output(
            Command::new(&self.command[0])
                .args(&self.command[1..])
                .args(args),
        )
    }

    /// This user's programs whose command line contains `marker`.
    fn programs(&self, marker: &str) -> Vec<String> {
        self.run(&["ps", "-axww", "-o", "pid=", "-o", "ruid=", "-o", "args="])
            .lines()
            .filter(|line| line.contains(marker))
            .filter_map(|line| {
                let mut fields = line.split_whitespace();
                let pid = fields.next()?.to_owned();
                (fields.next()? == self.id).then_some(pid)
            })
            .collect()
    }
}

/// What `command` prints, or nothing.
fn output(command: &mut Command) -> String {
    command.output().map_or_else(
        |_| String::new(),
        |output| String::from_utf8_lossy(&output.stdout).into_owned(),
    )
}

/// The id of the user who runs this.
pub fn own_id() -> String {
    output(Command::new("id").arg("-u")).trim().to_owned()
}

pub fn skip(test: &str, reason: impl Display) {
    eprintln!("skipped {test}: {reason}");
}

/// Whether root runs this test again.
pub fn is_rerun() -> bool {
    std::env::var_os(RERUN).is_some()
}

/// Run `check` with another user and the sandbox helper to use. That is `helper`, or a copy
/// of it beside the copy of this test program. Or say why that is not possible here.
pub fn with_other_user(test: &str, helper: &Path, check: impl FnOnce(&Path, &OtherUser)) {
    if let Some(folder) = std::env::var_os(RERUN) {
        let folder = Path::new(&folder);
        let command = folder.join("other");
        let user = OtherUser::new(&[command.to_str().expect("path"), &format!("--reuid={OTHER}")]);
        let helper = folder.join(helper.file_name().expect("helper"));
        check(&helper, &user.expect("other user"));
    } else if own_id() == "0" {
        rerun(test, helper, &[]);
    } else if std::env::var_os("CI").is_some()
        && let Some(user) = OtherUser::new(&["sudo", "-n"])
    {
        check(helper, &user);
    } else {
        skip(test, "it needs root, or a CI machine with sudo");
    }
}

/// Copy a program, in a process of its own: a program that another test starts meanwhile
/// would inherit the open copy, and nothing can run a file that is open for writing.
fn copy(from: &Path, to: &Path) -> bool {
    let output = Command::new("cp").arg(from).arg(to).output();
    output.is_ok_and(|output| output.status.success())
}

/// Run `test` again, through `wrapper`, as a user without rights.
pub fn rerun(test: &str, helper: &Path, wrapper: &[&str]) {
    let folder = tempfile::tempdir().expect("tempdir");
    let path = |name| folder.path().join(name);
    let mode = |name, mode| {
        std::fs::set_permissions(path(name), PermissionsExt::from_mode(mode)).expect("mode");
    };
    std::fs::create_dir(path("tmp")).expect("tmp");
    if !copy(Path::new("/usr/bin/setpriv"), &path("other")) {
        return skip(test, "this system has no setpriv");
    }
    for (name, owner) in [("tmp", UNPRIVILEGED), ("other", OTHER)] {
        // Root of a container may be the only user it has.
        if let Err(error) = chown(path(name), Some(owner), Some(owner)) {
            return skip(test, format!("there is no user {owner} here: {error}"));
        }
    }
    mode("", 0o755);
    mode("other", 0o4755);
    let test_program = std::env::current_exe().expect("test");
    assert!(copy(&test_program, &path("test")), "copy test");
    let name = helper.file_name().expect("helper");
    assert!(copy(helper, &folder.path().join(name)), "copy helper");

    let (user, group) = (
        format!("--reuid={UNPRIVILEGED}"),
        format!("--regid={UNPRIVILEGED}"),
    );
    let drop_rights = ["/usr/bin/setpriv", &user, &group, "--clear-groups"];
    let run = |command: &[&str]| {
        let line = [wrapper, &drop_rights, command].concat();
        Command::new(line[0])
            .args(&line[1..])
            .env(RERUN, folder.path())
            .env("TMPDIR", path("tmp"))
            .output()
            .expect("run as another user")
    };
    let other = path("other");
    let reuid = format!("--reuid={OTHER}");
    let probe = run(&[other.to_str().expect("path"), &reuid, "id", "-u"]);
    if String::from_utf8_lossy(&probe.stdout).trim() != OTHER.to_string() {
        let reason = String::from_utf8_lossy(&probe.stderr);
        return skip(test, format!("no program may change its user: {reason}"));
    }
    let output = run(&[
        path("test").to_str().expect("path"),
        "--exact",
        test,
        "--nocapture",
    ]);
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && text.contains("1 passed"),
        "{text}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
