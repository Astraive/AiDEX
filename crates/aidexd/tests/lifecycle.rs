//! Lifecycle: stop, drive removal, single instance, and stale-endpoint recovery.

mod common;

use aidexd::{
    Client, ClientError, Daemon, DaemonError, EndpointError, Recovery, SinkError, StopReason,
    endpoint, lifecycle,
};
use common::{PATIENCE, Raw, client, options, start};
use serde_json::{Value, json};
use std::{
    fs,
    net::TcpListener,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

fn write_endpoint(root: &std::path::Path, contents: &str) {
    fs::create_dir_all(endpoint::state_dir(root)).unwrap();
    fs::write(endpoint::state_path(root), contents).unwrap();
}

fn unused_port() -> u16 {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.local_addr().unwrap().port()
}

#[test]
fn invalid_saved_inference_does_not_block_ipc_or_replace_settings() {
    let root = common::temp_drive();
    let paths = aidex_drive::DrivePaths::open(root.path()).unwrap();
    paths.ensure_dir(&paths.config()).unwrap();
    let settings = paths.config().join("inference-settings.json");
    let invalid = b"{invalid saved settings}";
    fs::write(&settings, invalid).unwrap();
    let daemon = start(root.path(), options(), |_| {});
    let mut connection = client(daemon.endpoint());
    connection.call("daemon.ping", Value::Null).unwrap();
    let deadline = std::time::Instant::now() + PATIENCE;
    loop {
        let status = connection.call("inference.status", Value::Null).unwrap();
        if status["state"] == "failed" {
            assert!(status["startup_error"].is_string());
            assert!(status["pid"].is_null());
            break;
        }
        assert!(std::time::Instant::now() < deadline, "{status:?}");
        thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(fs::read(&settings).unwrap(), invalid);
    daemon.stop();
    daemon.wait().unwrap();
}

#[test]
fn daemon_stop_notifies_subscribers_closes_connections_and_removes_endpoint() {
    let root = common::temp_drive();
    let (closed_tx, closed_rx) = mpsc::channel::<SinkError>();
    let closed_tx = Mutex::new(closed_tx);
    let daemon = start(root.path(), options(), move |daemon| {
        daemon
            .router_mut()
            .register_stream("test.idle", move |_, _, sink| {
                let report = closed_tx.lock().unwrap().clone();
                thread::spawn(move || {
                    while !sink.is_closed() {
                        thread::sleep(Duration::from_millis(5));
                    }
                    let _ = report.send(
                        sink.notify("test.event", Value::Null)
                            .expect_err("closed sink must refuse"),
                    );
                });
                Ok(Value::Null)
            })
            .unwrap();
    });
    assert!(endpoint::state_path(root.path()).is_file());

    let mut subscriber = Raw::authenticated(daemon.endpoint());
    subscriber.send(&common::request(1, "test.idle", Value::Null));
    assert_eq!(subscriber.recv()["id"], 1);
    let mut idle = Raw::authenticated(daemon.endpoint());

    let mut controller = Client::connect(root.path(), "test-controller").unwrap();
    assert_eq!(
        controller.call("daemon.stop", Value::Null).unwrap(),
        json!({"state": "stopping"})
    );
    for raw in [&mut subscriber, &mut idle] {
        let closing = raw.recv();
        assert_eq!(closing["method"], "aidex.closing", "{closing}");
        assert_eq!(closing["params"]["code"], -32014);
        raw.expect_closed();
    }
    assert_eq!(closed_rx.recv_timeout(PATIENCE).unwrap(), SinkError::Closed);
    assert_eq!(daemon.wait().unwrap(), StopReason::Requested);
    assert!(!endpoint::state_path(root.path()).exists());
    assert!(matches!(
        controller.call("daemon.ping", Value::Null),
        Err(ClientError::Unavailable(_))
    ));
    assert!(matches!(
        Client::connect(root.path(), "late"),
        Err(ClientError::Unavailable(_))
    ));
}

#[test]
fn removed_drive_stops_the_daemon_and_closes_connections() {
    let root = common::temp_drive();
    let sentinel = root.path().join("user-data.txt");
    fs::write(&sentinel, b"preserve").unwrap();
    let removed = Arc::new(AtomicBool::new(false));
    let mut options = options();
    let probe = Arc::clone(&removed);
    options.drive_present = Some(Arc::new(move |_| !probe.load(Ordering::SeqCst)));
    let daemon = start(root.path(), options, |_| {});
    let mut connection = Raw::authenticated(daemon.endpoint());

    removed.store(true, Ordering::SeqCst);
    let closing = connection.recv();
    assert_eq!(closing["method"], "aidex.closing");
    assert!(
        closing["params"]["message"]
            .as_str()
            .unwrap()
            .contains("drive was removed")
    );
    connection.expect_closed();
    assert_eq!(daemon.wait().unwrap(), StopReason::DriveRemoved);
    assert_eq!(fs::read(sentinel).unwrap(), b"preserve");
}

/// A real rename: on Windows the open event database prevents renaming the
/// directory, which the probe-based test above covers instead.
#[cfg(not(windows))]
#[test]
fn daemon_exits_after_the_drive_directory_disappears() {
    let parent = tempfile::tempdir().unwrap();
    let root = parent.path().join("drive");
    fs::create_dir(&root).unwrap();
    common::init_drive(&root);
    fs::write(root.join("user-data.txt"), b"preserve").unwrap();
    let daemon = start(&root, options(), |_| {});
    client(daemon.endpoint())
        .call("daemon.ping", Value::Null)
        .unwrap();
    let moved = parent.path().join("drive-removed");
    fs::rename(&root, &moved).unwrap();
    assert_eq!(daemon.wait().unwrap(), StopReason::DriveRemoved);
    assert_eq!(fs::read(moved.join("user-data.txt")).unwrap(), b"preserve");
}

/// What an unplugged drive can leave at its path: an empty mount point, or
/// another drive. Neither is written to.
#[cfg(not(windows))]
#[test]
fn daemon_exits_when_something_else_takes_the_drives_place() {
    let empty = |_: &Path| {};
    let replacement = |root: &Path| common::init_drive(root);
    for put in [&empty as &dyn Fn(&Path), &replacement] {
        let parent = tempfile::tempdir().unwrap();
        let root = parent.path().join("drive");
        fs::create_dir(&root).unwrap();
        common::init_drive(&root);
        let next = parent.path().join("next");
        fs::create_dir(&next).unwrap();
        put(&next);
        let before = tree(&next);

        let daemon = start(&root, options(), |_| {});
        client(daemon.endpoint())
            .call("daemon.ping", Value::Null)
            .unwrap();
        fs::rename(&root, parent.path().join("unplugged")).unwrap();
        fs::rename(&next, &root).unwrap();

        assert_eq!(daemon.wait().unwrap(), StopReason::DriveRemoved);
        assert_eq!(tree(&root), before);
    }
}

/// Every file and folder below `root`.
#[cfg(not(windows))]
fn tree(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            found.push(path.strip_prefix(root).unwrap().to_path_buf());
            if path.is_dir() {
                folders.push(path);
            }
        }
    }
    found.sort();
    found
}

#[test]
fn uninitialized_folders_are_refused_without_changes() {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("user-data.txt"), b"preserve").unwrap();
    let Err(error) = Daemon::new(root.path()) else {
        panic!("an uninitialized folder must be refused");
    };
    assert!(matches!(&error, DaemonError::Services(_)), "{error}");
    assert!(
        error.to_string().contains("drive service failed to start"),
        "{error}"
    );
    let entries: Vec<_> = fs::read_dir(root.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(entries, vec![std::ffi::OsString::from("user-data.txt")]);
}

#[test]
fn unavailable_drive_is_not_recreated() {
    let parent = tempfile::tempdir().unwrap();
    let missing = parent.path().join("missing");
    assert!(matches!(
        Daemon::new(&missing),
        Err(DaemonError::DriveUnavailable(_))
    ));
    assert!(!missing.exists());
}

#[test]
fn a_second_daemon_cannot_replace_a_live_endpoint() {
    let root = common::temp_drive();
    let first = start(root.path(), options(), |_| {});
    // Refused when composed: opening the services already changes the drive.
    assert!(matches!(
        Daemon::with_options(root.path(), options()),
        Err(DaemonError::Endpoint(EndpointError::Exists(_)))
    ));
    assert!(matches!(
        lifecycle::recover_stale_endpoint(root.path()),
        Err(DaemonError::AlreadyRunning { pid }) if pid == std::process::id()
    ));
    client(first.endpoint())
        .call("daemon.ping", Value::Null)
        .unwrap();
    first.stop();
    first.wait().unwrap();

    // Restart on the same drive after a clean stop.
    let restarted = start(root.path(), options(), |_| {});
    let status = Client::connect(root.path(), "test")
        .unwrap()
        .call("daemon.status", Value::Null)
        .unwrap();
    assert_eq!(status["state"], "ready");
    assert_eq!(status["contract_version"], 2);
    restarted.stop();
    restarted.wait().unwrap();
}

/// A daemon told to stop whose request in flight keeps it stopping for the whole
/// shutdown grace. The sender releases that request.
fn stopping_daemon(root: &std::path::Path) -> (aidexd::DaemonHandle, mpsc::Sender<()>) {
    let mut options = options();
    options.transport.shutdown_grace = Duration::from_secs(1);
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let gate = Mutex::new((entered_tx, release_rx));
    let daemon = start(root, options, move |daemon| {
        daemon
            .router_mut()
            .register("test.slow", move |_, _| {
                let gate = gate.lock().unwrap();
                gate.0.send(()).unwrap();
                let _ = gate.1.recv_timeout(PATIENCE);
                Ok(Value::Null)
            })
            .unwrap();
    });
    let mut slow = Raw::authenticated(daemon.endpoint());
    slow.send(&common::request(1, "test.slow", Value::Null));
    entered_rx.recv_timeout(PATIENCE).unwrap();
    daemon.stop();
    assert_eq!(slow.recv()["method"], "aidex.closing");
    assert!(!daemon.is_finished());
    (daemon, release_tx)
}

#[test]
fn start_during_shutdown_is_refused_and_never_orphans_the_new_daemon() {
    let root = common::temp_drive();
    let (daemon, release) = stopping_daemon(root.path());
    let error = lifecycle::recover_stale_endpoint(root.path()).unwrap_err();
    assert!(matches!(error, DaemonError::EndpointBusy(_)), "{error}");
    assert!(error.to_string().contains("still stopping"), "{error}");
    assert_eq!(daemon.wait().unwrap(), StopReason::Requested);
    release.send(()).unwrap();

    // Once it is gone, a new daemon keeps its own endpoint.
    assert_eq!(
        lifecycle::recover_stale_endpoint(root.path()).unwrap(),
        Recovery::NoEndpoint
    );
    let restarted = start(root.path(), options(), |_| {});
    Client::connect(root.path(), "test")
        .unwrap()
        .call("daemon.ping", Value::Null)
        .unwrap();
    restarted.stop();
    restarted.wait().unwrap();
}

#[test]
fn launch_waits_for_the_previous_daemon_to_finish_stopping() {
    let root = common::temp_drive();
    let (daemon, _release) = stopping_daemon(root.path());
    let finished = Arc::new(AtomicBool::new(false));
    let waiter = thread::spawn({
        let finished = Arc::clone(&finished);
        move || {
            // The old daemon still holds the drive for a while after closing its port.
            while !daemon.is_finished() {
                thread::sleep(Duration::from_millis(5));
            }
            thread::sleep(Duration::from_millis(300));
            finished.store(true, Ordering::SeqCst);
            daemon.wait().unwrap()
        }
    });
    let executable = std::path::Path::new(env!("CARGO_BIN_EXE_aidexd"));
    let status = lifecycle::launch(root.path(), executable).unwrap();
    assert!(finished.load(Ordering::SeqCst), "two daemons on one drive");
    assert_ne!(status.pid, std::process::id());
    assert_eq!(waiter.join().unwrap(), StopReason::Requested);
    // The old daemon left the new one's endpoint alone.
    lifecycle::stop(root.path(), PATIENCE).unwrap();
}

/// Opening the services interrupts runs and cancels approvals, as after a crash.
#[test]
fn a_second_daemon_is_refused_before_it_opens_any_store() {
    let root = common::temp_drive();
    // Composed but not started: only the instance lock says the drive is taken.
    let first = Daemon::with_options(root.path(), options()).unwrap();
    let refused =
        |expected: fn(&DaemonError) -> bool| match Daemon::with_options(root.path(), options()) {
            Err(error) => assert!(expected(&error), "{error}"),
            Ok(_) => panic!("a second daemon was composed on a live drive"),
        };
    refused(|error| matches!(error, DaemonError::EndpointBusy(_)));
    assert!(matches!(
        lifecycle::recover_stale_endpoint(root.path()),
        Err(DaemonError::EndpointBusy(_))
    ));

    let first = first.start().unwrap();
    let mut client = client(first.endpoint());
    let workspace = client
        .call("workspace.create_drive", json!({"name": "project"}))
        .unwrap();
    let session = client
        .call(
            "session.create",
            json!({"workspace_id": workspace["id"], "agent_id": "aidex", "title": "live"}),
        )
        .unwrap();
    client
        .call("policy.profile.set", json!({"profile": "safe"}))
        .unwrap();
    let file = std::path::Path::new(workspace["path"].as_str().unwrap()).join("a.txt");
    fs::write(file, "x").unwrap();
    let outcome = client
        .call(
            "tool.invoke",
            json!({"session": session["id"], "tool": "fs.delete", "input": {"path": "a.txt"}}),
        )
        .unwrap();
    assert_eq!(outcome["outcome"], "pending_approval", "{outcome}");
    let database = aidex_drive::DrivePaths::open(root.path())
        .unwrap()
        .sessions()
        .join("native.sqlite3");
    let native = rusqlite::Connection::open(database).unwrap();
    native
        .execute("INSERT INTO runs VALUES('run_1','session_1','running')", [])
        .unwrap();

    refused(|error| matches!(error, DaemonError::Endpoint(EndpointError::Exists(_))));
    let status: String = native
        .query_row("SELECT status FROM runs WHERE id='run_1'", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(status, "running");
    let pending = client
        .call("broker.approval.list", json!({"state": "pending"}))
        .unwrap();
    assert_eq!(pending["approvals"].as_array().unwrap().len(), 1);
    first.stop();
    first.wait().unwrap();
}

#[test]
fn a_lock_file_left_by_a_dead_daemon_does_not_block_a_start() {
    let root = common::temp_drive();
    fs::create_dir_all(endpoint::state_dir(root.path())).unwrap();
    fs::write(endpoint::state_dir(root.path()).join("daemon.lock"), b"").unwrap();
    assert_eq!(
        lifecycle::recover_stale_endpoint(root.path()).unwrap(),
        Recovery::NoEndpoint
    );
    let daemon = start(root.path(), options(), |_| {});
    client(daemon.endpoint())
        .call("daemon.ping", Value::Null)
        .unwrap();
    daemon.stop();
    daemon.wait().unwrap();
}

#[test]
fn stale_endpoint_recovery_removes_only_unreachable_daemon_metadata() {
    let root = common::temp_drive();
    let sentinel = root.path().join("user-data.txt");
    fs::write(&sentinel, b"preserve").unwrap();
    assert_eq!(
        lifecycle::recover_stale_endpoint(root.path()).unwrap(),
        Recovery::NoEndpoint
    );

    // A crashed v2 daemon: valid file, nothing listening.
    let daemon = start(root.path(), options(), |_| {});
    let published = fs::read(endpoint::state_path(root.path())).unwrap();
    daemon.stop();
    daemon.wait().unwrap();
    fs::write(endpoint::state_path(root.path()), &published).unwrap();
    assert!(matches!(
        Client::connect(root.path(), "test"),
        Err(ClientError::Unavailable(_))
    ));
    assert_eq!(
        lifecycle::recover_stale_endpoint(root.path()).unwrap(),
        Recovery::RemovedStale
    );
    assert!(!endpoint::state_path(root.path()).exists());

    // A crashed v1 daemon is recoverable once unreachable.
    write_endpoint(
        root.path(),
        &format!(
            r#"{{"version":1,"pid":1,"port":{},"token":"opaque"}}"#,
            unused_port()
        ),
    );
    assert_eq!(
        lifecycle::recover_stale_endpoint(root.path()).unwrap(),
        Recovery::RemovedStale
    );
    assert_eq!(fs::read(&sentinel).unwrap(), b"preserve");
    assert!(endpoint::state_dir(root.path()).is_dir());
}

#[test]
fn reachable_or_unreadable_endpoints_are_never_removed() {
    let root = common::temp_drive();
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    write_endpoint(
        root.path(),
        &format!(r#"{{"version":1,"pid":1,"port":{port},"token":"opaque"}}"#),
    );
    assert!(matches!(
        Client::connect(root.path(), "test"),
        Err(ClientError::Incompatible { .. })
    ));
    let error = lifecycle::recover_stale_endpoint(root.path()).unwrap_err();
    assert!(matches!(error, DaemonError::EndpointBusy(_)), "{error}");
    assert!(error.to_string().contains("contract-v1"));
    assert!(endpoint::state_path(root.path()).exists());
    drop(listener);

    write_endpoint(root.path(), "{corrupt");
    assert!(matches!(
        lifecycle::recover_stale_endpoint(root.path()),
        Err(DaemonError::EndpointBusy(_))
    ));
    assert!(endpoint::state_path(root.path()).exists());
}

#[cfg(unix)]
#[test]
fn symlinked_runtime_directories_are_refused() {
    let root = common::temp_drive();
    let elsewhere = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(elsewhere.path(), root.path().join(".aidex")).unwrap();
    assert!(matches!(
        Daemon::new(root.path()),
        Err(DaemonError::Services(_))
    ));
}

#[cfg(windows)]
#[test]
fn stale_foreign_dpapi_credentials_are_unavailable_and_recreated_without_touching_data() {
    let root = common::temp_drive();
    let sentinel = root.path().join("preserve-history-and-vault.txt");
    fs::write(&sentinel, b"preserve").unwrap();
    write_endpoint(
        root.path(),
        &format!(
            r#"{{"version":2,"pid":9,"port":{},"token":"AQIDBA=="}}"#,
            unused_port()
        ),
    );
    let client = Client::connect(root.path(), "portable-test");
    assert!(
        matches!(client, Err(ClientError::Unavailable(_))),
        "dead endpoint must be detected before DPAPI unprotect: {client:?}"
    );
    assert_eq!(
        lifecycle::recover_stale_endpoint(root.path()).unwrap(),
        Recovery::RemovedStale
    );
    assert_eq!(fs::read(&sentinel).unwrap(), b"preserve");
    let daemon = start(root.path(), options(), |_| {});
    Client::connect(root.path(), "portable-test")
        .unwrap()
        .call("daemon.ping", Value::Null)
        .unwrap();
    daemon.stop();
    daemon.wait().unwrap();
}
#[cfg(windows)]
#[test]
fn reachable_peer_with_foreign_dpapi_is_never_granted_access_or_replaced() {
    let root = common::temp_drive();
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    write_endpoint(
        root.path(),
        &format!(
            r#"{{"version":2,"pid":9,"port":{},"token":"AQIDBA=="}}"#,
            listener.local_addr().unwrap().port()
        ),
    );
    let before = fs::read(endpoint::state_path(root.path())).unwrap();
    let error = Client::connect(root.path(), "portable-test").unwrap_err();
    assert!(matches!(error, ClientError::Unauthorized(_)));
    let message = error.to_string();
    assert!(message.contains("temporary Core credential"));
    for forbidden in ["AQIDBA==", "At line:", "CategoryInfo", "Exception calling"] {
        assert!(!message.contains(forbidden), "unsafe diagnostic: {message}");
    }
    assert!(matches!(
        lifecycle::recover_stale_endpoint(root.path()),
        Err(DaemonError::EndpointBusy(_))
    ));
    assert_eq!(fs::read(endpoint::state_path(root.path())).unwrap(), before);
}

fn native_scratch(root: &Path) -> PathBuf {
    aidex_drive::DrivePaths::open(root)
        .unwrap()
        .runtime_state()
        .join("native-processes")
}

/// Wait until the background removal has emptied `folder`.
fn wait_until_empty(folder: &Path) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while fs::read_dir(folder).unwrap().next().is_some() {
        assert!(Instant::now() < deadline, "leftovers remain");
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_start_removes_process_scratch_left_by_an_earlier_daemon() {
    let root = common::temp_drive();
    let scratch = native_scratch(root.path());
    let left = scratch.join("call_left").join("home");
    fs::create_dir_all(&left).unwrap();
    fs::write(left.join("history"), b"old").unwrap();

    let daemon = start(root.path(), options(), |_| {});
    wait_until_empty(&scratch);
    daemon.stop();
    daemon.wait().unwrap();
}

/// Many leftover files must not hold back the start, or a stop.
#[test]
fn the_daemon_answers_and_stops_while_leftover_scratch_is_being_removed() {
    let root = common::temp_drive();
    let scratch = native_scratch(root.path());
    for call in 0..200 {
        let home = scratch.join(format!("call_{call:03}")).join("home");
        fs::create_dir_all(&home).unwrap();
        for file in 0..250 {
            fs::File::create(home.join(file.to_string())).unwrap();
        }
    }

    let daemon = start(root.path(), options(), |_| {});
    client(daemon.endpoint())
        .call("daemon.ping", Value::Null)
        .unwrap();
    daemon.stop();
    daemon.wait().unwrap();
    assert!(
        fs::read_dir(&scratch).unwrap().next().is_some(),
        "the start or the stop waited for the whole removal"
    );

    let daemon = start(root.path(), options(), |_| {});
    wait_until_empty(&scratch);
    daemon.stop();
    daemon.wait().unwrap();
}
