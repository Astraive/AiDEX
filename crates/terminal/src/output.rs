//! What a terminal wrote, and the clients that read it.

use std::{
    collections::BTreeMap,
    sync::{Arc, Condvar, Mutex},
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};

use crate::{
    TerminalError,
    lock::locked,
    scrollback::{Decoder, Scrollback},
};

/// The most text of one [`TerminalEvent::Output`], give or take one character.
const MAX_PIECE: usize = 64 * 1024;

/// How a shell ended.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Exit {
    /// `None` when a signal ended it.
    pub code: Option<u32>,
    /// The system's name of the signal, such as `Killed`.
    pub signal: Option<String>,
}

impl From<&portable_pty::ExitStatus> for Exit {
    fn from(status: &portable_pty::ExitStatus) -> Self {
        match status.signal() {
            Some(signal) => Self {
                code: None,
                signal: Some(signal.to_owned()),
            },
            None => Self {
                code: Some(status.exit_code()),
                signal: None,
            },
        }
    }
}

/// What an [`Attachment`] reads.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TerminalEvent {
    /// `data` is the output from the place `from` up to `seq`. `from` is the `seq` of the
    /// piece before, or later when output in between was dropped before it was read.
    Output { from: u64, seq: u64, data: String },
    /// The shell has ended and all output was read. Nothing follows.
    Exited { seq: u64, exit: Exit },
}

#[derive(Debug, Default)]
struct State {
    decoder: Decoder,
    scrollback: Scrollback,
    /// The place each attachment has read up to.
    readers: BTreeMap<u64, u64>,
    attached: u64,
    /// Nothing more will be read from the pseudo-terminal.
    closed: bool,
    exit: Option<Exit>,
}

impl State {
    fn push(&mut self, text: &str) {
        let unread = self.readers.values().min().copied();
        self.scrollback.push(text, unread);
    }

    fn trim(&mut self) {
        let unread = self.readers.values().min().copied();
        self.scrollback.trim(unread);
    }
}

#[derive(Debug, Default)]
pub(crate) struct Output {
    state: Mutex<State>,
    changed: Condvar,
}

impl Output {
    /// Add what was read from the pseudo-terminal.
    pub(crate) fn add(&self, bytes: &[u8]) {
        let mut state = locked(&self.state);
        if state.exit.is_some() {
            return;
        }
        let text = state.decoder.decode(bytes);
        state.push(&text);
        drop(state);
        self.changed.notify_all();
    }

    /// Nothing more comes from the pseudo-terminal.
    pub(crate) fn close(&self) {
        locked(&self.state).closed = true;
        self.changed.notify_all();
    }

    /// Wait until nothing more comes from the pseudo-terminal, for at most `patience`.
    pub(crate) fn wait_until_closed(&self, patience: Duration) {
        let state = locked(&self.state);
        let _ = self
            .changed
            .wait_timeout_while(state, patience, |state| !state.closed);
    }

    /// The terminal has ended. What still arrives after that is left out.
    pub(crate) fn finish(&self, exit: Exit) {
        let mut state = locked(&self.state);
        let text = state.decoder.finish();
        state.push(&text);
        state.exit = Some(exit);
        drop(state);
        self.changed.notify_all();
    }

    /// Wait until the terminal has ended, for at most `patience`.
    pub(crate) fn wait_until_finished(&self, patience: Duration) -> bool {
        let state = locked(&self.state);
        self.changed
            .wait_timeout_while(state, patience, |state| state.exit.is_none())
            .is_ok_and(|(state, _)| state.exit.is_some())
    }

    pub(crate) fn exit(&self) -> Option<Exit> {
        locked(&self.state).exit.clone()
    }

    /// The place after the latest output.
    pub(crate) fn seq(&self) -> u64 {
        locked(&self.state).scrollback.end()
    }

    /// Read the output after the place `after`, or from the oldest that is kept.
    pub(crate) fn attach(self: &Arc<Self>, after: u64) -> Result<Attachment, TerminalError> {
        let mut state = locked(&self.state);
        if !state.scrollback.is_place(after) {
            return Err(TerminalError::InvalidSequence {
                latest: state.scrollback.end(),
            });
        }
        state.attached += 1;
        let id = state.attached;
        state.readers.insert(id, after);
        Ok(Attachment {
            id,
            replayed: state.scrollback.end(),
            place: after,
            over: false,
            output: Arc::clone(self),
        })
    }
}

/// Reads the output of a terminal: first what the scrollback still has of it, then what is
/// written from then on, each piece once and in order.
#[derive(Debug)]
pub struct Attachment {
    id: u64,
    replayed: u64,
    place: u64,
    over: bool,
    output: Arc<Output>,
}

impl Attachment {
    /// Output up to this place was written before the client attached.
    pub fn replayed(&self) -> u64 {
        self.replayed
    }

    /// Whether [`TerminalEvent::Exited`] was read, so that nothing follows.
    pub fn is_over(&self) -> bool {
        self.over
    }

    /// The next piece of output or the end of the terminal, or `None` when there is
    /// neither within `patience`.
    pub fn next(&mut self, patience: Duration) -> Option<TerminalEvent> {
        if self.over {
            return None;
        }
        let deadline = Instant::now() + patience;
        let mut state = locked(&self.output.state);
        loop {
            let (from, data) = state.scrollback.read(self.place, MAX_PIECE);
            if !data.is_empty() {
                let data = data.to_owned();
                let seq = from + data.len() as u64;
                self.place = seq;
                state.readers.insert(self.id, seq);
                state.trim();
                return Some(TerminalEvent::Output { from, seq, data });
            }
            if let Some(exit) = &state.exit {
                self.over = true;
                return Some(TerminalEvent::Exited {
                    seq: self.place,
                    exit: exit.clone(),
                });
            }
            let left = deadline.checked_duration_since(Instant::now())?;
            state = match self.output.changed.wait_timeout(state, left) {
                Ok((state, _)) => state,
                Err(poisoned) => poisoned.into_inner().0,
            };
        }
    }
}

impl Drop for Attachment {
    fn drop(&mut self) {
        let mut state = locked(&self.output.state);
        state.readers.remove(&self.id);
        state.trim();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MAX_BYTES, MAX_LINES};

    const SOON: Duration = Duration::from_millis(1);

    fn ended() -> Exit {
        Exit {
            code: Some(0),
            signal: None,
        }
    }

    /// Everything there is to read now, checked to have no gap and nothing twice.
    fn rest(attachment: &mut Attachment, mut place: u64) -> String {
        let mut text = String::new();
        while let Some(TerminalEvent::Output { from, seq, data }) = attachment.next(SOON) {
            assert_eq!(from, place);
            assert_eq!(seq, from + data.len() as u64);
            place = seq;
            text.push_str(&data);
        }
        text
    }

    #[test]
    fn a_client_that_attaches_again_gets_exactly_what_it_missed() {
        let output = Arc::new(Output::default());
        output.add(b"one\r\ntw");
        let mut first = output.attach(0).unwrap();
        assert_eq!(first.replayed(), 7);
        assert_eq!(rest(&mut first, 0), "one\r\ntw");
        output.add("o é\r\n".as_bytes());
        assert_eq!(rest(&mut first, 7), "o é\r\n");
        let seen = output.seq();
        drop(first);

        output.add("three €".as_bytes());
        let mut again = output.attach(seen).unwrap();
        assert_eq!(rest(&mut again, seen), "three €");
        let mut other = output.attach(0).unwrap();
        assert_eq!(rest(&mut other, 0), "one\r\ntwo é\r\nthree €");
        let latest = output.seq();
        let refused = output.attach(latest + 1).unwrap_err();
        assert_eq!(refused, TerminalError::InvalidSequence { latest });
        assert_eq!(output.attach(latest - 1).unwrap_err(), refused);
    }

    #[test]
    fn a_character_is_never_split_between_pieces() {
        let output = Arc::new(Output::default());
        let mut attachment = output.attach(0).unwrap();
        for byte in "€".as_bytes() {
            assert_eq!(attachment.next(SOON), None);
            output.add(&[*byte]);
        }
        assert_eq!(rest(&mut attachment, 0), "€");
        let long = "😀".repeat(MAX_PIECE / 2);
        output.add(long.as_bytes());
        assert_eq!(rest(&mut attachment, 3), long);
    }

    #[test]
    fn a_client_that_reads_slowly_loses_nothing_within_the_limit_of_bytes() {
        let output = Arc::new(Output::default());
        let mut attachment = output.attach(0).unwrap();
        let text = "line\n".repeat(3 * MAX_LINES);
        output.add(text.as_bytes());
        assert_eq!(rest(&mut attachment, 0), text);
        // Read by now, so only the latest lines are left for the next client.
        let mut late = output.attach(0).unwrap();
        let oldest = (2 * MAX_LINES * 5) as u64;
        assert_eq!(rest(&mut late, oldest).len(), MAX_LINES * 5);

        output.add(&b"x".repeat(MAX_BYTES + 10));
        let Some(TerminalEvent::Output { from, .. }) = attachment.next(SOON) else {
            panic!("no output");
        };
        assert_eq!(from, text.len() as u64 + 10, "the gap can be told");
    }

    #[test]
    fn the_end_comes_once_and_after_all_output() {
        let output = Arc::new(Output::default());
        let mut attachment = output.attach(0).unwrap();
        output.add(b"bye \xe2\x82");
        assert!(!output.wait_until_finished(SOON));
        output.finish(ended());
        assert!(output.wait_until_finished(SOON));
        assert_eq!(rest_and_end(&mut attachment), "bye \u{fffd}");
        assert_eq!(rest_and_end(&mut output.attach(0).unwrap()), "bye \u{fffd}");
    }

    fn rest_and_end(attachment: &mut Attachment) -> String {
        let mut text = String::new();
        loop {
            match attachment.next(SOON).expect("the end is there already") {
                TerminalEvent::Output { data, .. } => text.push_str(&data),
                TerminalEvent::Exited { seq, exit } => {
                    assert_eq!((seq, exit), (text.len() as u64, ended()));
                    assert!(attachment.is_over());
                    assert_eq!(attachment.next(SOON), None);
                    return text;
                }
            }
        }
    }
}
