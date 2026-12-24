//! `aidex-packager build --omp` and `fetch-runtime` with the shipped lock file: the
//! cache is checked before anything is compiled or written, and never filled by `build`.

use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

const PACKAGER: &str = env!("CARGO_BIN_EXE_aidex-packager");

fn packager(dir: &Path, args: &[&str]) -> Output {
    Command::new(PACKAGER)
        .current_dir(dir)
        .args(args)
        // A build that got past the cache check would fail differently.
        .env("CARGO", dir.join("no-such-cargo"))
        .output()
        .unwrap()
}

fn refused(output: &Output) -> String {
    assert_eq!(output.status.code(), Some(1));
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn names(dir: &Path) -> Vec<String> {
    fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect()
}

#[test]
fn building_with_an_empty_cache_names_the_fetch_command_and_writes_nothing() {
    let temp = tempfile::tempdir().unwrap();
    let output = packager(temp.path(), &["build", "--target", "linux-x64", "--omp"]);
    let error = refused(&output);
    assert!(
        error.contains("fetch-runtime --target linux-x64"),
        "{error}"
    );
    assert!(names(temp.path()).is_empty());
}

#[test]
fn a_cached_file_with_the_right_size_but_wrong_content_stops_the_build() {
    let temp = tempfile::tempdir().unwrap();
    let release = temp.path().join("cache").join("omp");
    let lock: serde_json::Value =
        serde_json::from_str(include_str!("../../../portable/toolchains/omp.lock.json")).unwrap();
    let release = release.join(lock["version"].as_str().unwrap());
    fs::create_dir_all(&release).unwrap();
    let text = &lock["licenses"][0];
    let size = usize::try_from(text["size"].as_u64().unwrap()).unwrap();
    let file = text["file"].as_str().unwrap();
    fs::write(release.join(file), vec![b'x'; size]).unwrap();

    let args = ["build", "--target", "linux-x64", "--omp"];
    let output = packager(
        temp.path(),
        &[&args[..], &["--runtime-cache", "cache", "--out", "dist"]].concat(),
    );
    let error = refused(&output);
    assert!(
        error.contains(file) && error.contains(text["sha256"].as_str().unwrap()),
        "{error}"
    );
    assert_eq!(names(temp.path()), ["cache"]);
}

#[test]
fn fetching_for_an_unlocked_platform_is_refused_without_a_download() {
    let temp = tempfile::tempdir().unwrap();
    let output = packager(temp.path(), &["fetch-runtime", "--target", "freebsd-x64"]);
    let error = refused(&output);
    assert!(
        error.contains("freebsd-x64") && error.contains("windows-x64"),
        "{error}"
    );
    assert!(names(temp.path()).is_empty());
}
