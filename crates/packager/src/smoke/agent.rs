//! The bundled OMP: it starts from the drive with nothing of this host, and no more
//! once it was changed.
//!
//! `aidex agent test` asks OMP its version and starts its RPC mode. Here that happens
//! with an empty `PATH`, so that no Node, Bun, or OMP of the host can be used, with a
//! home and a temporary folder that must be empty again afterwards, and on Linux
//! without a network when the host lets this user cut it off (`unshare`).

use std::{
    ffi::OsString,
    fs::{self, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use aidex_bundle::{FileRole, InstallReport, layout, read_manifest};
use aidex_drive::DrivePaths;
use serde::Serialize;

use super::{Place, Ran, step};
use crate::error::PackagerError;

/// Exit code of the CLI for a file that is not the one of the bundle.
const INTEGRITY: i32 = 11;

#[derive(Debug, Serialize)]
pub struct AgentSummary {
    pub version: String,
    /// `tested`, or `untested` for a version AiDEX was not tested with.
    pub compatibility: String,
    /// It ran without a network. `false` where this host does not let us cut it off.
    pub offline: bool,
    pub refused_when_changed: bool,
}

/// The file of the bundled OMP, if the bundle has one.
fn program(place: &Place, report: &InstallReport) -> Result<Option<PathBuf>, PackagerError> {
    let paths = DrivePaths::open(place.drive)?;
    let name = report.dir.trim_start_matches("versions/");
    let bundle = layout::versions_dir(&paths).join(name);
    let (manifest, _) = read_manifest(&bundle)?;
    let omp = layout::agent_path("omp", place.host);
    let listed = manifest
        .find(&omp)
        .is_some_and(|file| file.role == FileRole::Agent);
    Ok(listed.then(|| bundle.join(omp)))
}

/// Run `aidex agent test` the way this module describes, and return its index and
/// whether it had no network. The launcher itself is started: the entry script for
/// Linux and macOS needs `uname`, which only a `PATH` finds.
fn test(place: &Place, commands: &mut Vec<Ran>) -> Result<(usize, bool), PackagerError> {
    let paths = DrivePaths::open(place.drive)?;
    let launcher = layout::launcher_path(&paths, place.host);
    let alone = place.work.join("alone");
    let mut env = place.env();
    env.push(("PATH", OsString::new()));
    let names: [(&str, &[&str]); 2] = [
        ("home", &["HOME", "USERPROFILE", "APPDATA", "LOCALAPPDATA"]),
        ("tmp", &["TMPDIR", "TEMP", "TMP"]),
    ];
    for (folder, variables) in names {
        let folder = alone.join(folder);
        fs::create_dir_all(&folder).map_err(|error| {
            PackagerError::io(format_args!("cannot create `{}`", folder.display()), error)
        })?;
        env.extend(variables.iter().map(|name| (*name, folder.clone().into())));
    }
    let arguments = ["--json", "agent", "test"];
    let cut = cut_network();
    let index = match &cut {
        Some((unshare, options)) => {
            let launcher = launcher.to_str().ok_or_else(|| {
                PackagerError::new(format!("`{}` is not UTF-8", launcher.display()))
            })?;
            let arguments = [options, &["--", launcher][..], &arguments].concat();
            step(
                unshare,
                &arguments,
                place.work,
                &env,
                place.timeout,
                commands,
            )?
        }
        None => step(
            &launcher,
            &arguments,
            place.work,
            &env,
            place.timeout,
            commands,
        )?,
    };
    for (folder, _) in names {
        let folder = alone.join(folder);
        let left = fs::read_dir(&folder).map_err(|error| {
            PackagerError::io(format_args!("cannot list `{}`", folder.display()), error)
        })?;
        let left: Vec<_> = left.flatten().map(|entry| entry.path()).collect();
        if !left.is_empty() {
            return Err(PackagerError::new(format!(
                "OMP left files on the host: {left:?}"
            )));
        }
    }
    Ok((index, cut.is_some()))
}

/// `unshare` and the options with which it starts a program without a network, if this
/// user may do that.
fn cut_network() -> Option<(&'static Path, &'static [&'static str])> {
    let unshare = Path::new("/usr/bin/unshare");
    let options: [&[&str]; 2] = [&["--net"], &["--user", "--map-root-user", "--net"]];
    options.into_iter().find_map(|options| {
        let started = Command::new(unshare)
            .args(options)
            .args(["--", "/bin/sh", "-c", ":"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        started
            .is_ok_and(|status| cfg!(target_os = "linux") && status.success())
            .then_some((unshare, options))
    })
}

/// Start the bundled OMP from where the drive is now.
pub fn check(
    place: &Place,
    report: &InstallReport,
    commands: &mut Vec<Ran>,
) -> Result<Option<AgentSummary>, PackagerError> {
    if program(place, report)?.is_none() {
        return Ok(None);
    }
    let (index, offline) = test(place, commands)?;
    let omp = commands[index].expect(&[0])?.json()?;
    let text = |name: &str| omp[name].as_str().unwrap_or_default().to_owned();
    let summary = AgentSummary {
        version: text("version"),
        compatibility: text("compatibility"),
        offline,
        refused_when_changed: false,
    };
    if omp["source"] != "bundle" || summary.compatibility != "tested" {
        return Err(PackagerError::new(format!(
            "AiDEX does not use the OMP of the bundle, or is not tested with it: {omp}"
        )));
    }
    Ok(Some(summary))
}

/// Change one byte of the bundled OMP, expect AiDEX to refuse it, and change it back.
pub fn check_refusal(
    place: &Place,
    report: &InstallReport,
    commands: &mut Vec<Ran>,
) -> Result<(), PackagerError> {
    let Some(program) = program(place, report)? else {
        return Ok(());
    };
    flip(&program)?;
    let tested = test(place, commands);
    flip(&program)?;
    let refused = commands[tested?.0].expect(&[INTEGRITY])?;
    if !refused.stderr.contains("Install AiDEX on this drive again") {
        return Err(PackagerError::new(format!(
            "the refusal of a changed OMP does not say what to do{}",
            refused.stderr_suffix()
        )));
    }
    Ok(())
}

/// Turn one bit in the middle of `program` around.
fn flip(program: &Path) -> Result<(), PackagerError> {
    let change = || {
        let mut file = OpenOptions::new().read(true).write(true).open(program)?;
        let middle = SeekFrom::Start(file.metadata()?.len() / 2);
        let mut byte = [0];
        file.seek(middle)?;
        file.read_exact(&mut byte)?;
        file.seek(middle)?;
        file.write_all(&[byte[0] ^ 1])
    };
    change().map_err(|error| {
        PackagerError::io(format_args!("cannot change `{}`", program.display()), error)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_is_undone_by_the_same_change() {
        let folder = tempfile::tempdir().unwrap();
        let program = folder.path().join("omp");
        fs::write(&program, "the program").unwrap();
        flip(&program).unwrap();
        assert_ne!(fs::read(&program).unwrap(), b"the program");
        flip(&program).unwrap();
        assert_eq!(fs::read(&program).unwrap(), b"the program");
    }
}
