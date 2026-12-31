//! The pseudo-terminal between AiDEX and a shell: a thread that reads what the programs
//! write, and one that writes what the user types.

use std::{
    io::{Read, Write},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc::{Receiver, Sender, channel},
    },
    thread,
};

#[cfg(unix)]
use filedescriptor::FileDescriptor;
use portable_pty::{MasterPty, PtySize};

use crate::{Size, TerminalError, lock::locked, output::Output};

/// How much input waits for the programs to read it.
pub(crate) const MAX_INPUT: usize = 1024 * 1024;

pub(crate) struct Line {
    /// `None` once the line is closed.
    master: Mutex<Option<Box<dyn MasterPty + Send>>>,
    input: Mutex<Sender<Vec<u8>>>,
    waiting: Arc<AtomicUsize>,
}

impl Line {
    /// Read from `master` into `output`, and be ready to write to it.
    pub(crate) fn start(
        master: Box<dyn MasterPty + Send>,
        output: &Arc<Output>,
    ) -> Result<Self, String> {
        let reader = master.try_clone_reader().map_err(|e| e.to_string())?;
        let writer = writer(master.as_ref())?;
        let output = Arc::clone(output);
        let (input, typed) = channel();
        let waiting = Arc::new(AtomicUsize::new(0));
        let written = Arc::clone(&waiting);
        spawn("aidex-terminal-read", move || read(reader, &output))?;
        spawn("aidex-terminal-write", move || {
            write(writer, &typed, &written);
        })?;
        Ok(Self {
            master: Mutex::new(Some(master)),
            input: Mutex::new(input),
            waiting,
        })
    }

    /// Queue `input`: a program that does not read must not hold the caller up.
    pub(crate) fn write(&self, input: &[u8]) -> Result<(), TerminalError> {
        let queue = locked(&self.input);
        if self.waiting.load(Ordering::SeqCst) + input.len() > MAX_INPUT {
            return Err(TerminalError::InputFull { limit: MAX_INPUT });
        }
        self.waiting.fetch_add(input.len(), Ordering::SeqCst);
        queue
            .send(input.to_vec())
            .map_err(|_| TerminalError::Exited)
    }

    pub(crate) fn resize(&self, size: Size) -> Result<(), TerminalError> {
        let master = locked(&self.master);
        let resized = master.as_ref().map(|master| master.resize(size.into()));
        // The system refuses a new size only when the other end is gone.
        resized.and_then(Result::ok).ok_or(TerminalError::Exited)
    }

    /// Let go of the pseudo-terminal. On Windows this tells the programs in it to end,
    /// and it can take until they did, so nobody waits for it.
    pub(crate) fn close(&self) {
        if let Some(master) = locked(&self.master).take() {
            // Without a new thread it is dropped here.
            let _ = spawn("aidex-terminal-close", move || drop(master));
        }
    }
}

pub(crate) fn spawn(name: &str, work: impl FnOnce() + Send + 'static) -> Result<(), String> {
    thread::Builder::new()
        .name(name.into())
        .spawn(work)
        .map(drop)
        .map_err(|error| format!("cannot start a thread: {error}"))
}

/// What the user types goes in here. It adds nothing when it is dropped, unlike the writer of
/// `portable-pty`, which then enters the line that was begun and ends the input: a program
/// that goes on after its terminal must not take that for something the user did.
#[cfg(unix)]
fn writer(master: &(dyn MasterPty + Send)) -> Result<Box<dyn Write + Send>, String> {
    let master = master.as_raw_fd().ok_or("the terminal has no descriptor")?;
    let writer = FileDescriptor::dup(&master).map_err(|e| e.to_string())?;
    Ok(Box::new(writer))
}

#[cfg(windows)]
fn writer(master: &(dyn MasterPty + Send)) -> Result<Box<dyn Write + Send>, String> {
    master.take_writer().map_err(|e| e.to_string())
}

/// Ends when no program has the terminal open any more.
fn read(mut reader: Box<dyn Read + Send>, output: &Output) {
    let mut buffer = vec![0; 32 * 1024];
    let mut greeting = Greeting::new(cfg!(windows));
    loop {
        match reader.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(read) => output.add(greeting.pass(&buffer[..read])),
        }
    }
    output.close();
}

fn write(mut writer: Box<dyn Write + Send>, typed: &Receiver<Vec<u8>>, waiting: &AtomicUsize) {
    if cfg!(windows) && writer.write_all(Greeting::ANSWER).is_err() {
        return;
    }
    while let Ok(input) = typed.recv() {
        let written = writer.write_all(&input).and_then(|()| writer.flush());
        waiting.fetch_sub(input.len(), Ordering::SeqCst);
        if written.is_err() {
            break;
        }
    }
}

impl From<Size> for PtySize {
    fn from(size: Size) -> Self {
        Self {
            rows: size.rows,
            cols: size.cols,
            pixel_width: 0,
            pixel_height: 0,
        }
    }
}

/// Windows first asks where the cursor is and starts nothing before it has the answer,
/// but no client is there yet. It is told that the screen is empty, and the question is
/// kept from clients, whose answer would arrive as input. Other systems ask nothing.
struct Greeting {
    expected: bool,
    rest: Vec<u8>,
}

impl Greeting {
    const QUESTION: &'static [u8] = b"\x1b[6n";
    const ANSWER: &'static [u8] = b"\x1b[1;1R";

    fn new(expected: bool) -> Self {
        Self {
            expected,
            rest: Vec::new(),
        }
    }

    /// `output` without the first question.
    fn pass<'a>(&'a mut self, output: &'a [u8]) -> &'a [u8] {
        let question = Self::QUESTION;
        let mut places = output.windows(question.len());
        match places.position(|place| self.expected && place == question) {
            None => output,
            Some(at) => {
                self.expected = false;
                self.rest = [&output[..at], &output[at + question.len()..]].concat();
                &self.rest
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_first_question_of_the_system_is_kept_from_clients() {
        let mut windows = Greeting::new(true);
        assert_eq!(windows.pass(b"\x1b[?25h"), b"\x1b[?25h");
        assert_eq!(windows.pass(b"a\x1b[6nb"), b"ab");
        assert_eq!(windows.pass(b"\x1b[6n"), b"\x1b[6n");
        let mut other = Greeting::new(false);
        assert_eq!(other.pass(b"\x1b[6n"), b"\x1b[6n");
    }
    #[cfg(unix)]
    #[test]
    fn a_line_that_was_not_entered_stays_so_when_nobody_types_any_more() {
        let folder = tempfile::tempdir().unwrap();
        let size = Size::new(80, 24).unwrap();
        let pair = portable_pty::native_pty_system()
            .openpty(size.into())
            .unwrap();
        let mut command = portable_pty::CommandBuilder::new("/bin/sh");
        command.args(["-c", "exec cat >received"]);
        command.cwd(folder.path());
        let mut program = pair.slave.spawn_command(command).unwrap();
        // Type `text` and be gone, as when a terminal is given up.
        let type_only = |text: &str| {
            let (input, typed) = channel();
            input.send(text.into()).unwrap();
            drop(input);
            let waiting = AtomicUsize::new(text.len());
            write(writer(pair.master.as_ref()).unwrap(), &typed, &waiting);
            assert_eq!(waiting.into_inner(), 0);
        };
        type_only("entered\nonly begun");
        // The end of the input, which counts only after a line that was entered.
        type_only(", then entered\n\x04");
        assert!(program.wait().unwrap().success());
        let received = std::fs::read_to_string(folder.path().join("received")).unwrap();
        assert_eq!(received, "entered\nonly begun, then entered\n");
    }
}
