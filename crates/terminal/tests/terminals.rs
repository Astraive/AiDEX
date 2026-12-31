//! Terminals with the shell of the user who runs the tests: a POSIX shell, or PowerShell.

use std::{
    fs,
    time::{Duration, Instant},
};

use aidex_core::EntityId;
use aidex_terminal::{
    Attachment, End, EndReport, Exit, OpenRequest, Size, Status, TerminalError, TerminalEvent,
    TerminalInfo, Terminals,
};
use sysinfo::{Pid, ProcessStatus, ProcessesToUpdate, System};
use tempfile::TempDir;

/// A limit that only says that something hangs.
const PATIENCE: Duration = Duration::from_secs(120);

struct Setup {
    terminals: Terminals,
    folder: TempDir,
}

impl Setup {
    fn new() -> Self {
        Self {
            terminals: Terminals::default(),
            folder: tempfile::tempdir().unwrap(),
        }
    }

    fn request(&self) -> OpenRequest {
        OpenRequest {
            workspace_id: EntityId::new("workspace").unwrap(),
            folder: self.folder.path().to_path_buf(),
            size: Size::new(100, 30).unwrap(),
        }
    }

    fn try_open(&self) -> Result<TerminalInfo, TerminalError> {
        self.terminals.open(self.request(), || Ok(()))
    }

    fn open(&self) -> Client<'_> {
        let id = self.try_open().unwrap().id;
        let (_, attachment) = self.terminals.attach(&id, 0).unwrap();
        Client {
            terminals: &self.terminals,
            id,
            attachment,
            text: String::new(),
            seq: 0,
        }
    }
}

struct Client<'a> {
    terminals: &'a Terminals,
    id: EntityId,
    attachment: Attachment,
    /// Everything read so far.
    text: String,
    seq: u64,
}

impl Client<'_> {
    fn enter(&self, line: &str) {
        self.terminals
            .write(&self.id, &format!("{line}\r"))
            .unwrap();
    }

    fn info(&self) -> TerminalInfo {
        let mut listed = self.terminals.list().into_iter();
        listed.find(|one| one.id == self.id).unwrap()
    }

    /// Read one event, which must follow the one before without a gap.
    fn read(&mut self) -> Option<Exit> {
        let event = self.attachment.next(PATIENCE);
        match event.unwrap_or_else(|| panic!("nothing came after {:?}", self.text)) {
            TerminalEvent::Output { from, seq, data } => {
                assert_eq!(from, self.seq);
                assert_eq!(seq, from + data.len() as u64);
                self.seq = seq;
                self.text.push_str(&data);
                None
            }
            TerminalEvent::Exited { seq, exit } => {
                assert_eq!(seq, self.seq);
                Some(exit)
            }
        }
    }

    fn read_until(&mut self, wanted: &str) {
        while !self.text.contains(wanted) {
            assert_eq!(self.read(), None, "ended without {wanted:?}: {}", self.text);
        }
    }

    fn read_to_the_end(&mut self) -> Exit {
        loop {
            if let Some(exit) = self.read() {
                return exit;
            }
        }
    }

    /// Run `command`, which writes `pid-<number>-`, and return the number.
    fn start_program(&mut self, command: &str) -> u32 {
        let before = self.text.len();
        self.enter(command);
        loop {
            // The number is not there yet where the shell only repeats what was typed.
            let mut written = self.text[before..].split("pid-").skip(1);
            let number = written.find_map(|rest| rest.split_once('-')?.0.parse().ok());
            match number {
                Some(pid) => return pid,
                None => assert_eq!(self.read(), None, "ended: {}", self.text),
            }
        }
    }
}

fn is_running(pid: u32) -> bool {
    let pid = Pid::from_u32(pid);
    let mut system = System::new();
    system.refresh_processes(ProcessesToUpdate::Some(&[pid]), true);
    system.process(pid).is_some_and(|process| {
        !matches!(
            process.status(),
            ProcessStatus::Zombie | ProcessStatus::Dead
        )
    })
}

fn assert_ends(pid: u32) {
    let started = Instant::now();
    while is_running(pid) {
        assert!(started.elapsed() < PATIENCE, "process {pid} still runs");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Write `size-<rows>x<columns>`.
const SAY_SIZE: &str = if cfg!(windows) {
    "'size-{0}x{1}' -f $Host.UI.RawUI.WindowSize.Height, $Host.UI.RawUI.WindowSize.Width"
} else {
    r#"printf 'size-%s\n' "$(stty size | tr ' ' x)""#
};

/// Start a program that runs on beside the shell.
const RUN_ON: &str = if cfg!(windows) {
    "'pid-{0}-' -f (Start-Process ping -ArgumentList '-n 6000 127.0.0.1' -WindowStyle Hidden -PassThru).Id"
} else {
    r#"sleep 6000 & printf 'pid-%s-\n' "$!""#
};

const SAY_MANY_LINES: &str = if cfg!(windows) {
    "1..1500 | % { \"line $_ of many\" }; 'all-' + 'said'"
} else {
    "i=0; while [ $i -lt 1500 ]; do i=$((i+1)); echo \"line $i of many\"; done; printf 'all-%s\\n' said"
};

#[test]
fn a_shell_starts_in_the_folder_and_says_how_it_ended() {
    let setup = Setup::new();
    fs::write(setup.folder.path().join("note.txt"), "read from here\n").unwrap();
    let mut client = setup.open();
    let info = client.info();
    assert_eq!((info.cols, info.rows), (100, 30));
    assert_eq!((info.status, &info.exit), (Status::Running, &None));
    assert!(!info.shell.is_empty());

    client.enter("cat note.txt");
    client.read_until("read from here");
    client.enter("exit 7");
    let exit = client.read_to_the_end();
    assert_eq!((exit.code, &exit.signal), (Some(7), &None));
    let info = client.info();
    assert_eq!((info.status, info.exit), (Status::Exited, Some(exit)));
    assert_eq!(info.seq, client.seq);

    let refused = setup.terminals.write(&client.id, "x").unwrap_err();
    assert_eq!(refused, TerminalError::Exited);
    let size = Size::new(80, 24).unwrap();
    let refused = setup.terminals.resize(&client.id, size).unwrap_err();
    assert_eq!(refused, TerminalError::Exited);
    setup.terminals.close(&client.id).unwrap();
    assert!(setup.terminals.list().is_empty());
}

#[test]
fn a_program_sees_the_new_size() {
    let setup = Setup::new();
    let mut client = setup.open();
    client.enter(SAY_SIZE);
    client.read_until("size-30x100");
    let size = Size::new(132, 43).unwrap();
    let info = setup.terminals.resize(&client.id, size).unwrap();
    assert_eq!((info.cols, info.rows), (132, 43));
    client.enter(SAY_SIZE);
    client.read_until("size-43x132");

    for (cols, rows) in [(0, 24), (1, 24), (1001, 24), (80, 0), (80, 1001)] {
        assert_eq!(Size::new(cols, rows), Err(TerminalError::InvalidSize));
    }
}

#[test]
fn a_client_that_comes_back_gets_what_it_missed_once() {
    let setup = Setup::new();
    let mut first = setup.open();
    first.enter(SAY_MANY_LINES);
    first.read_until("1 of many");
    // Leaves while the shell may still write, and comes back later.
    let Client { text, seq, id, .. } = first;
    let (_, mut other) = setup.terminals.attach(&id, seq).unwrap();
    // What this one reads is lost with it.
    other.next(Duration::from_millis(1));
    drop(other);
    let (_, attachment) = setup.terminals.attach(&id, seq).unwrap();
    let mut again = Client {
        terminals: &setup.terminals,
        id: id.clone(),
        attachment,
        text,
        seq,
    };
    again.read_until("all-said");
    let whole = &again.text;

    let (info, attachment) = setup.terminals.attach(&id, 0).unwrap();
    assert!(attachment.replayed() >= again.seq);
    assert!(info.seq >= again.seq);
    let mut late = Client {
        terminals: &setup.terminals,
        id: id.clone(),
        attachment,
        text: String::new(),
        seq: 0,
    };
    while late.seq < again.seq {
        late.read();
    }
    assert_eq!(&late.text[..whole.len()], whole);
    if cfg!(unix) {
        // What was typed has no number between the words.
        let said = whole.split("line ").skip(1);
        let said = said.filter_map(|rest| rest.split_once(" of many")?.0.parse().ok());
        assert_eq!(said.collect::<Vec<u32>>(), (1..=1500).collect::<Vec<u32>>());
    }

    let refused = setup.terminals.attach(&id, u64::MAX).unwrap_err();
    assert!(matches!(refused, TerminalError::InvalidSequence { .. }));
}

#[test]
fn closing_a_terminal_ends_what_was_started_in_it() {
    let setup = Setup::new();
    let mut client = setup.open();
    let mut programs = vec![client.start_program(RUN_ON)];
    if cfg!(unix) {
        // Told to ignore the end of its terminal, and to start something itself.
        programs.push(client.start_program(
            r#"nohup sh -c 'trap "" HUP TERM; sleep 6000 & printf "pid-%s-\n" "$!" >&3; wait' 3>&1 >/dev/null 2>&1 &"#,
        ));
    }
    if cfg!(target_os = "linux") {
        // In a session of its own, and the program that started it is gone.
        programs.push(
            client.start_program(r#"setsid -f sh -c 'printf "pid-%s-\n" "$$"; exec sleep 6000'"#),
        );
    }
    for pid in &programs {
        assert!(is_running(*pid), "{pid}");
    }
    setup.terminals.close(&client.id).unwrap();
    for pid in programs {
        assert_ends(pid);
    }
    client.read_to_the_end();
    assert!(setup.terminals.list().is_empty());
    let refused = setup.terminals.close(&client.id).unwrap_err();
    assert_eq!(refused, TerminalError::NotFound);
}

#[test]
fn all_terminals_end_together_and_none_opens_after_that() {
    let setup = Setup::new();
    let mut first = setup.open();
    let program = first.start_program(RUN_ON);
    let mut second = setup.open();
    let report = setup.terminals.end_all(End::Kill).wait();
    assert_eq!(
        report,
        EndReport {
            ended: 2,
            failed: 0
        }
    );
    assert_ends(program);
    first.read_to_the_end();
    second.read_to_the_end();
    let listed = setup.terminals.list();
    assert_eq!(listed.len(), 2, "their output can still be read");
    assert!(listed.iter().all(|one| one.status == Status::Exited));

    let third = setup.open();
    let ending = setup.terminals.shut_down(End::Hangup);
    assert_eq!(
        ending.wait(),
        EndReport {
            ended: 1,
            failed: 0
        }
    );
    assert_eq!(third.info().status, Status::Exited);
    assert_eq!(setup.try_open().unwrap_err(), TerminalError::Stopping);
}

#[test]
fn nothing_starts_when_it_is_refused_or_the_folder_is_gone() {
    let setup = Setup::new();
    let refused = setup.terminals.open(setup.request(), || {
        Err(TerminalError::Start("not now".into()))
    });
    assert_eq!(refused, Err(TerminalError::Start("not now".into())));
    let mut request = setup.request();
    request.folder.push("missing");
    let refused = setup.terminals.open(request, || Ok(()));
    assert!(matches!(refused, Err(TerminalError::Start(_))));
    assert!(setup.terminals.list().is_empty());
}

#[test]
fn the_programs_end_when_the_last_owner_is_gone() {
    let setup = Setup::new();
    let program = setup.open().start_program(RUN_ON);
    drop(setup);
    assert_ends(program);
}

#[cfg(unix)]
mod unix {
    use aidex_terminal::MAX_TERMINALS;

    use super::*;

    #[test]
    fn a_character_written_in_two_parts_arrives_as_one() {
        let setup = Setup::new();
        let mut client = setup.open();
        client.enter(
            r"printf 'a\303'; sleep 0.3; printf '\251\360\237'; sleep 0.3; printf '\230\200b\n'",
        );
        client.read_until("aé😀b");
        assert!(!client.text.contains(char::REPLACEMENT_CHARACTER));
    }

    #[test]
    fn what_a_shell_leaves_behind_ends_with_it() {
        let setup = Setup::new();
        let mut client = setup.open();
        let program =
            client.start_program(r#"nohup sleep 6000 >/dev/null 2>&1 & printf 'pid-%s-\n' "$!""#);
        client.enter("kill -9 $$");
        let exit = client.read_to_the_end();
        assert_eq!(exit.code, None);
        assert!(exit.signal.is_some());
        assert!(!is_running(program));
    }

    #[test]
    fn programs_are_told_that_their_terminal_is_closed() {
        let setup = Setup::new();
        let mut client = setup.open();
        client.enter(
            r#"sh -c 'trap "echo saved >saved.txt; exit" HUP; printf "wait-%s\n" now; while :; do sleep 0.1; done'"#,
        );
        client.read_until("wait-now");
        setup.terminals.close(&client.id).unwrap();
        let saved = fs::read_to_string(setup.folder.path().join("saved.txt")).unwrap();
        assert_eq!(saved, "saved\n");
    }

    #[test]
    fn the_environment_names_the_terminal() {
        let setup = Setup::new();
        let mut client = setup.open();
        client.enter(r#"printf 'mark-%s-%s\n' "$AIDEX_TERMINAL" "$TERM""#);
        let wanted = format!("mark-{}-xterm-256color", client.id);
        client.read_until(&wanted);
    }

    #[test]
    fn input_nobody_reads_is_refused_at_a_limit() {
        let setup = Setup::new();
        let mut client = setup.open();
        client.enter(r"stty raw -echo; printf 'not-%s' reading; sleep 6000");
        client.read_until("not-reading");
        let input = "x".repeat(256 * 1024);
        let refused = (0..8)
            .find_map(|_| setup.terminals.write(&client.id, &input).err())
            .unwrap();
        assert!(matches!(refused, TerminalError::InputFull { .. }));
        setup.terminals.close(&client.id).unwrap();
    }

    #[test]
    fn an_ended_terminal_makes_room_for_a_new_one() {
        let setup = Setup::new();
        let mut first = setup.open();
        for _ in 1..MAX_TERMINALS {
            setup.try_open().unwrap();
        }
        let refused = setup.try_open().unwrap_err();
        assert!(matches!(refused, TerminalError::TooMany { .. }));
        first.enter("kill -9 $$");
        first.read_to_the_end();
        setup.try_open().unwrap();
        let listed = setup.terminals.list();
        assert_eq!(listed.len(), MAX_TERMINALS);
        assert!(listed.iter().all(|one| one.id != first.id));
    }
}
