//! An emergency stop holds the native agent whatever model it uses, one on this computer
//! included, until operations are resumed.

mod common;

use aidex_vault::KdfParams;
use aidexd::{
    Client, ClientError, DaemonHandle, ErrorCode,
    methods::{emergency, models::PROVIDER_ADD, vault},
};
use common::{eventually, options, start};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};

/// An OpenAI-compatible model server on this computer.
#[derive(Clone, Default)]
struct LocalModel {
    /// Chat requests received.
    asked: Arc<AtomicUsize>,
    /// Answer until the client hangs up instead of with one sentence.
    endless: Arc<AtomicBool>,
    /// Pieces of endless answers sent.
    pieces: Arc<AtomicUsize>,
    /// The client hung up on an endless answer.
    hung_up: Arc<AtomicBool>,
}

impl LocalModel {
    /// Start the server; returns it with the base URL of its API.
    fn start() -> (Self, String) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        let model = Self::default();
        let served = model.clone();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { return };
                let model = served.clone();
                thread::spawn(move || model.serve(stream));
            }
        });
        (model, url)
    }

    fn serve(&self, mut stream: TcpStream) {
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let (mut request, mut length) = (String::new(), 0);
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                break;
            }
            if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                length = value.trim().parse().unwrap();
            }
            request.push_str(&line);
        }
        let _ = reader.read_exact(&mut vec![0; length]);
        if request.starts_with("GET ") {
            let models = r#"{"object":"list","data":[{"id":"coder","context_length":65536}]}"#;
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
                 Connection: close\r\n\r\n{models}",
                models.len()
            );
            return;
        }
        self.asked.fetch_add(1, Ordering::SeqCst);
        let _ = write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n"
        );
        let mut piece = |delta: Value, finish: Value| {
            let chunk = json!({
                "id": "x", "object": "chat.completion.chunk", "model": "coder",
                "choices": [{"index": 0, "delta": delta, "finish_reason": finish}],
            });
            write!(stream, "data: {chunk}\n\n").and_then(|()| stream.flush())
        };
        let words = json!({"role": "assistant", "content": "word "});
        while self.endless.load(Ordering::SeqCst) {
            if piece(words.clone(), Value::Null).is_err() {
                self.hung_up.store(true, Ordering::SeqCst);
                return;
            }
            self.pieces.fetch_add(1, Ordering::SeqCst);
            thread::sleep(Duration::from_millis(20));
        }
        let _ = piece(words, Value::Null);
        let _ = piece(json!({}), json!("stop"));
        let _ = write!(stream, "data: [DONE]\n\n");
    }

    fn asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }
}

/// A daemon with a conversation that uses the model at `url`.
struct Setup {
    _daemon: DaemonHandle,
    client: Client,
    conversation: String,
}

impl Setup {
    fn new(root: &Path, url: &str) -> Self {
        let daemon = start(root, options(), |daemon| {
            let kdf = KdfParams::new(8, 1, 1).unwrap();
            daemon.services().vault().set_kdf_params(kdf);
        });
        let mut client = Client::connect(root, "test-emergency").unwrap();
        client
            .call(vault::INIT, json!({"passphrase": "fixture passphrase"}))
            .unwrap();
        client
            .call(PROVIDER_ADD, json!({"id": "local", "base_url": url}))
            .unwrap();
        let configuration = json!({
            "title": "fixture", "mode": "chat", "provider_id": "local", "model_id": "coder",
        });
        let created = client.call("conversation.create", configuration).unwrap();
        Self {
            _daemon: daemon,
            client,
            conversation: created["id"].as_str().unwrap().to_owned(),
        }
    }

    /// Send the message `id`: the id of its run.
    fn send(&mut self, id: &str) -> Result<String, ClientError> {
        let message =
            json!({"session_id": self.conversation, "content": "hello", "command_id": id});
        let run = self.client.call("message.send", message)?;
        Ok(run["id"].as_str().unwrap().to_owned())
    }

    /// How `run` ended.
    fn ended(&mut self, run: &str) -> String {
        let mut status = String::new();
        eventually("the run to end", || {
            let run = self.client.call("run.get", json!({"id": run})).unwrap();
            status = run["status"].as_str().unwrap().to_owned();
            !matches!(status.as_str(), "pending" | "running")
        });
        status
    }

    /// The messages and runs the conversation holds.
    fn stored(&mut self) -> (Value, Value) {
        let id = json!({"id": self.conversation});
        let mut found = self.client.call("conversation.get", id).unwrap();
        (found["messages"].take(), found["runs"].take())
    }
}

fn assert_stopped(refused: ClientError) {
    assert_eq!(refused.rpc_kind(), Some(ErrorCode::PolicyDenied));
    let ClientError::Rpc {
        message,
        data: Some(data),
        ..
    } = refused
    else {
        panic!("{refused}")
    };
    assert_eq!(data["reason"], "emergency_stop");
    assert!(message.contains("emergency stop is in effect"), "{message}");
}

#[test]
fn an_emergency_stop_holds_a_conversation_with_a_local_model_until_it_is_lifted() {
    let root = common::temp_drive();
    let (model, url) = LocalModel::start();
    let mut s = Setup::new(root.path(), &url);
    let first = s.send("first").unwrap();
    assert_eq!(s.ended(&first), "completed");

    // The answer being written ends, and the model is told so.
    model.endless.store(true, Ordering::SeqCst);
    let running = s.send("running").unwrap();
    eventually("the answer to begin", || {
        model.pieces.load(Ordering::SeqCst) > 2
    });
    s.client.call(emergency::STOP, json!({})).unwrap();
    assert_eq!(s.ended(&running), "cancelled");
    eventually("the daemon to hang up", || {
        model.hung_up.load(Ordering::SeqCst)
    });
    model.endless.store(false, Ordering::SeqCst);
    let (stored, asked) = (s.stored(), model.asked());

    // The next message is refused, and nothing of it is stored.
    assert_stopped(s.send("next").unwrap_err());
    // Sending an accepted message again starts nothing: it names its run.
    assert_eq!(s.send("running").unwrap(), running);
    assert_eq!(s.ended(&running), "cancelled");
    assert_eq!(s.stored(), stored);
    assert_eq!(model.asked(), asked);

    // Once the stop is lifted the same message is taken.
    s.client.call(emergency::RESUME, json!({})).unwrap();
    let next = s.send("next").unwrap();
    assert_eq!(s.ended(&next), "completed");
    assert_eq!(model.asked(), asked + 1);
}
