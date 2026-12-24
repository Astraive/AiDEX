//! Which OMP to start. A runtime that names a program uses that one. One that
//! only says `omp` gets the first of: the program `AIDEX_OMP` names, the one
//! in the AiDEX bundle, and the one on `PATH`.
use serde::Serialize;
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};
/// What a runtime says to have AiDEX look for OMP.
pub(crate) const FIND: &str = "omp";
/// Where the program a runtime starts was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecutableSource {
    /// The runtime names it.
    Configured,
    /// `AIDEX_OMP` names it.
    Override,
    /// It came with AiDEX.
    Bundle,
    /// It is installed on this computer.
    Path,
}
/// The program for the configured `executable`. `None` when none was found.
/// A program that is named but missing is returned: another one is not a
/// silent substitute for it.
pub(crate) fn resolve(
    executable: &str,
    drive: &Path,
    variable: impl Fn(&str) -> Option<OsString>,
) -> Option<(PathBuf, ExecutableSource)> {
    let configured = drive.join(executable);
    if executable != FIND || configured.is_file() {
        return Some((configured, ExecutableSource::Configured));
    }
    let on_path = |name: &Path| {
        std::env::split_paths(&variable("PATH")?)
            .filter(|folder| folder.is_absolute())
            .map(|folder| folder.join(name))
            .find(|program| program.is_file())
    };
    let program = PathBuf::from(format!("{FIND}{}", std::env::consts::EXE_SUFFIX));
    let given = variable("AIDEX_OMP").filter(|given| !given.is_empty());
    if let Some(given) = given.map(PathBuf::from) {
        let found = if given.components().count() == 1 {
            on_path(&given)
        } else {
            None
        };
        return Some((found.unwrap_or(given), ExecutableSource::Override));
    }
    let bundled = variable("AIDEX_BUNDLE_DIR")
        .map(|bundle| PathBuf::from(bundle).join("runtime/omp").join(&program))
        .filter(|bundled| bundled.is_file());
    if let Some(bundled) = bundled {
        return Some((bundled, ExecutableSource::Bundle));
    }
    on_path(&program).map(|found| (found, ExecutableSource::Path))
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn the_first_omp_that_is_there_is_used_and_named() {
        let host = tempfile::tempdir().unwrap();
        let program = format!("omp{}", std::env::consts::EXE_SUFFIX);
        let place = |path: &str| host.path().join(path);
        let put = |folder: &str, name: &str| {
            fs::create_dir_all(place(folder)).unwrap();
            fs::write(place(folder).join(name), "").unwrap();
            place(folder).join(name)
        };
        for folder in ["drive", "bin", "bundle"] {
            fs::create_dir(place(folder)).unwrap();
        }
        let find = |executable: &str, given: Option<PathBuf>| {
            let given = given.map(PathBuf::into_os_string);
            resolve(executable, &place("drive"), |name| match name {
                "AIDEX_OMP" => given.clone(),
                "AIDEX_BUNDLE_DIR" => Some(place("bundle").into()),
                "PATH" => Some(std::env::join_paths([PathBuf::from("."), place("bin")]).unwrap()),
                _ => None,
            })
        };
        assert_eq!(find("omp", None), None);
        let installed = put("bin", &program);
        assert_eq!(
            find("omp", None),
            Some((installed.clone(), ExecutableSource::Path))
        );
        let bundled = put("bundle/runtime/omp", &program);
        assert_eq!(find("omp", None), Some((bundled, ExecutableSource::Bundle)));
        let given = put("other", "my-omp");
        for (given, expected) in [
            (given.clone(), given),
            // A name alone is looked up, and a missing program stays the choice.
            (PathBuf::from(&program), installed),
            (place("missing/omp"), place("missing/omp")),
        ] {
            let expected = Some((expected, ExecutableSource::Override));
            assert_eq!(find("omp", Some(given)), expected);
        }
        // What the runtime names comes before all of them.
        let named = place("drive").join("tools/omp");
        for executable in ["tools/omp", named.to_str().unwrap()] {
            let expected = Some((named.clone(), ExecutableSource::Configured));
            assert_eq!(find(executable, Some(place("other/my-omp"))), expected);
        }
        let on_drive = put("drive", "omp");
        assert_eq!(
            find("omp", None),
            Some((on_drive, ExecutableSource::Configured))
        );
    }
}
