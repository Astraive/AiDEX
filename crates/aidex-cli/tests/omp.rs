//! What `aidex chat` passes to Oh My Pi.

// Oh My Pi is stood in for by shell scripts.
#![cfg(unix)]

use std::{fs, os::unix::fs::PermissionsExt, path::Path, process::Command};

fn aidex(omp: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_aidex"));
    command.env("AIDEX_OMP", omp);
    command
}

/// The options Oh My Pi 18.8.7 lists in `--help` that `aidex chat` uses, and
/// whether each takes a value.
const OPTIONS: [(&str, bool); 8] = [
    ("--config", true),
    ("--no-session", false),
    ("--no-title", false),
    ("--no-extensions", false),
    ("--no-lsp", false),
    ("--no-skills", false),
    ("--approval-mode", true),
    ("--tools", true),
];

#[test]
fn chat_passes_only_options_and_tools_omp_accepts() {
    let dir = tempfile::tempdir().unwrap();
    let omp = dir.path().join("omp");
    // Records its arguments and the settings file, which is gone afterwards.
    fs::write(
        &omp,
        "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$RECORD/args\"\ncat \"$2\" > \"$RECORD/settings\"\n",
    )
    .unwrap();
    fs::set_permissions(&omp, fs::Permissions::from_mode(0o755)).unwrap();
    let temp = dir.path().join("temp");
    fs::create_dir(&temp).unwrap();
    let output = aidex(&omp)
        .args(["chat", "explain", "this"])
        .env("RECORD", dir.path())
        .env("TMPDIR", &temp)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");

    let recorded = fs::read_to_string(dir.path().join("args")).unwrap();
    let mut args = recorded.lines();
    let mut tools = None;
    while let Some(option) = args.next() {
        if option == "--" {
            break;
        }
        let (_, takes_value) = OPTIONS
            .iter()
            .find(|(known, _)| *known == option)
            .unwrap_or_else(|| panic!("Oh My Pi rejects {option}"));
        if *takes_value {
            let value = args.next().unwrap();
            if option == "--tools" {
                tools = Some(value);
            }
        }
    }
    assert_eq!(args.collect::<Vec<_>>(), ["explain this"]);
    // `find` is not a tool in 18.8.7.
    assert_eq!(tools, Some("read,grep,glob,write,edit,bash"));
    assert_eq!(
        fs::read_to_string(dir.path().join("settings")).unwrap(),
        "mcp:\n  enableProjectConfig: false\n"
    );
    assert_eq!(fs::read_dir(&temp).unwrap().count(), 0, "settings removed");
}

/// A closed terminal or a signal ends `aidex chat` before it can clean up.
#[test]
fn the_next_chat_removes_the_settings_a_killed_chat_left() {
    let dir = tempfile::tempdir().unwrap();
    let temp = dir.path().join("temp");
    fs::create_dir(&temp).unwrap();
    let script = |name: &str, body: &str| {
        let omp = dir.path().join(name);
        fs::write(&omp, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&omp, fs::Permissions::from_mode(0o755)).unwrap();
        omp
    };
    let run = |name: &str, body: &str| {
        let omp = script(name, body);
        aidex(&omp)
            .arg("chat")
            .env("TMPDIR", &temp)
            .status()
            .unwrap()
    };
    let left = || fs::read_dir(&temp).unwrap().count();

    assert!(!run("hangup", "kill -HUP $PPID").success());
    assert_eq!(left(), 1);
    // A chat that is still running keeps its file while another starts.
    let inner = format!(
        "AIDEX_OMP='{}' '{}' chat && test -f \"$2\"",
        script("quiet", "exit 0").display(),
        env!("CARGO_BIN_EXE_aidex")
    );
    assert!(run("nested", &inner).success());
    assert_eq!(left(), 0);
}

/// Run by hand against the pinned package (`bun install` first):
/// `AIDEX_TEST_OMP=$PWD/node_modules/.bin/omp cargo test -p aidex-cli --test omp -- --ignored`.
/// `-p` is added so no terminal is needed; with no provider credentials Oh My
/// Pi then stops before any request is made.
#[test]
#[ignore = "needs Oh My Pi 18.8.7 and Bun"]
fn the_pinned_omp_accepts_the_chat_options() {
    let real = std::env::var_os("AIDEX_TEST_OMP").expect("set AIDEX_TEST_OMP");
    let home = tempfile::tempdir().unwrap();
    let omp = home.path().join("omp-print");
    fs::write(&omp, "#!/bin/sh\nexec \"$REAL_OMP\" -p \"$@\"\n").unwrap();
    fs::set_permissions(&omp, fs::Permissions::from_mode(0o755)).unwrap();
    let output = aidex(&omp)
        .args(["chat", "--cwd"])
        .arg(home.path())
        .arg("hello")
        .env_clear()
        .env("AIDEX_OMP", &omp)
        .env("REAL_OMP", real)
        .env("PATH", std::env::var_os("PATH").unwrap())
        .env("HOME", home.path())
        .env("PI_CODING_AGENT_DIR", home.path().join("agent"))
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    let said = [output.stdout, output.stderr].concat();
    let said = String::from_utf8_lossy(&said);
    // It got as far as choosing a model, past its option and tool checks.
    assert!(said.contains("No default model selected"), "{said}");
}
