//! Which OMP to start. A runtime that names a program uses that one.
//! [`BUNDLED_OMP`] stands for the one that came with AiDEX: it is a name and
//! not a path, so it holds on a drive with another letter or mount and after
//! an update, and what it stands for is checked before it runs. A runtime that
//! only says `omp` gets that one or, when AiDEX came without, the one on
//! `PATH`. The program `AIDEX_OMP` names replaces both.
use aidex_native_sessions::RuntimeError;
use serde::Serialize;
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};
/// What a runtime says to use the OMP that came with AiDEX.
pub const BUNDLED_OMP: &str = "bundle:omp";
/// What a runtime says to have AiDEX look for OMP.
const FIND: &str = "omp";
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
/// An OMP that is the one AiDEX came with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckedOmp {
    pub program: PathBuf,
    pub sha256: String,
}
/// The OMP that came with AiDEX, as the embedder knows it.
pub trait BundledOmp: Send + Sync {
    /// Where it belongs, whether it is there and intact or not. `None` only
    /// when AiDEX came without one, because then the one on `PATH` is used.
    /// When that cannot be told any more it says a place, and `check` refuses.
    fn find(&self) -> Option<PathBuf>;
    /// The program, if it is still what AiDEX came with (`integrity_failed`
    /// when it is not). Every start asks, so an answer that holds is kept.
    fn check(&self) -> Result<CheckedOmp, RuntimeError>;
}
/// The program for the configured `executable`. `None` when none was found.
/// A program that is named but missing is returned: another one is not a
/// silent substitute for it. One from the [`ExecutableSource::Bundle`] is not
/// checked yet.
pub(crate) fn find_omp(
    executable: &str,
    drive: &Path,
    variable: impl Fn(&str) -> Option<OsString>,
    bundle: Option<&dyn BundledOmp>,
) -> Option<(PathBuf, ExecutableSource)> {
    let configured = drive.join(executable);
    if executable != BUNDLED_OMP && (executable != FIND || configured.is_file()) {
        return Some((configured, ExecutableSource::Configured));
    }
    // A runtime that wants the one that came with AiDEX gets no other.
    default_omp(variable, bundle)
        .filter(|(_, source)| executable != BUNDLED_OMP || *source != ExecutableSource::Path)
}
/// The OMP to start when nothing names one: `AIDEX_OMP`, else the one that
/// came with AiDEX, else the one on `PATH`. As with a runtime, the first two
/// are returned even when their file is missing.
pub fn default_omp(
    variable: impl Fn(&str) -> Option<OsString>,
    bundle: Option<&dyn BundledOmp>,
) -> Option<(PathBuf, ExecutableSource)> {
    // The launcher puts the folder with the programs of AiDEX first in `PATH`.
    // OMP is not one of them, so a file of that name there is not the one of
    // this computer.
    let own = variable("AIDEX_BUNDLE_DIR").filter(|own| !own.is_empty());
    let on_path = |name: &Path| {
        std::env::split_paths(&variable("PATH")?)
            .filter(|folder| folder.is_absolute())
            .filter(|folder| own.as_ref().is_none_or(|own| !folder.starts_with(own)))
            .map(|folder| folder.join(name))
            .find(|program| program.is_file())
    };
    let given = variable("AIDEX_OMP").filter(|given| !given.is_empty());
    if let Some(given) = given.map(PathBuf::from) {
        let program = if given.components().count() == 1 {
            on_path(&given).unwrap_or(given)
        } else {
            // OMP is not started in the folder this is relative to.
            std::path::absolute(&given).unwrap_or(given)
        };
        return Some((program, ExecutableSource::Override));
    }
    if let Some(bundled) = bundle.and_then(BundledOmp::find) {
        return Some((bundled, ExecutableSource::Bundle));
    }
    let program = PathBuf::from(format!("{FIND}{}", std::env::consts::EXE_SUFFIX));
    on_path(&program).map(|found| (found, ExecutableSource::Path))
}
/// `path` in the one spelling the system has for it: without links, and on
/// Windows with the letters and the prefix it uses itself. What is missing at
/// its end stays as it is.
pub(crate) fn real(path: &Path) -> PathBuf {
    let mut missing = vec![];
    for place in path.ancestors() {
        if let Ok(mut real) = place.canonicalize() {
            real.extend(missing.iter().rev());
            return real;
        }
        let Some(name) = place.file_name() else {
            break;
        };
        missing.push(name);
    }
    path.to_owned()
}
/// Whether `program` is the OMP of some version of AiDEX on the drive, however
/// its path is written. The folder of a version goes once updates replaced it,
/// so no runtime names it.
pub(crate) fn came_with_aidex(program: &Path, bundle: &dyn BundledOmp) -> bool {
    let Some(current) = bundle.find() else {
        return false;
    };
    let (program, current) = (real(program), real(&current));
    // <versions>/<version>/runtime/omp/omp
    let Some(versions) = current.ancestors().nth(4) else {
        return false;
    };
    let in_version = |omp: &Path| {
        let of_any = omp.strip_prefix(versions).ok()?;
        Some(of_any.components().skip(1).collect::<PathBuf>())
    };
    in_version(&program).is_some_and(|omp| Some(omp) == in_version(&current))
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    struct Bundle(Option<PathBuf>);
    impl BundledOmp for Bundle {
        fn find(&self) -> Option<PathBuf> {
            self.0.clone()
        }
        fn check(&self) -> Result<CheckedOmp, RuntimeError> {
            unreachable!("looking for OMP does not check it")
        }
    }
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
        for folder in ["drive", "bin"] {
            fs::create_dir(place(folder)).unwrap();
        }
        let mut bundle = Bundle(None);
        // As the launcher starts AiDEX: its own programs are first in `PATH`.
        let path = [
            PathBuf::from("."),
            place("aidex/bin"),
            place("aidex/bin/more"),
            place("bin"),
        ];
        let find = |executable: &str, given: Option<PathBuf>, bundle: &Bundle| {
            let given = given.map(PathBuf::into_os_string);
            let variable = |name: &str| match name {
                "AIDEX_OMP" => given.clone(),
                "AIDEX_BUNDLE_DIR" => Some(place("aidex").into()),
                "PATH" => Some(std::env::join_paths(&path).unwrap()),
                _ => None,
            };
            find_omp(executable, &place("drive"), variable, Some(bundle))
        };
        // OMP is none of the programs of AiDEX.
        put("aidex/bin", &program);
        put("aidex/bin/more", &program);
        assert_eq!(find("omp", None, &bundle), None);
        let installed = put("bin", &program);
        assert_eq!(
            find("omp", None, &bundle),
            Some((installed.clone(), ExecutableSource::Path))
        );
        // A runtime that wants the one of AiDEX gets no other.
        assert_eq!(find(BUNDLED_OMP, None, &bundle), None);
        // It counts as found when its file is gone: that is damage, and not a
        // reason to start another one.
        bundle.0 = Some(place("bundle/runtime/omp").join(&program));
        for executable in ["omp", BUNDLED_OMP] {
            let bundled = bundle.0.clone().unwrap();
            assert_eq!(
                find(executable, None, &bundle),
                Some((bundled, ExecutableSource::Bundle))
            );
        }
        let given = put("other", "my-omp");
        for (given, expected) in [
            (given.clone(), given),
            // A name alone is looked up, and a missing program stays the choice.
            (PathBuf::from(&program), installed),
            (place("missing/omp"), place("missing/omp")),
            // Not relative to the folder OMP is started in later.
            (
                PathBuf::from("./tools/omp"),
                std::env::current_dir().unwrap().join("tools/omp"),
            ),
        ] {
            let expected = Some((expected, ExecutableSource::Override));
            for executable in ["omp", BUNDLED_OMP] {
                assert_eq!(find(executable, Some(given.clone()), &bundle), expected);
            }
        }
        // What the runtime names comes before all of them.
        let named = place("drive").join("tools/omp");
        for executable in ["tools/omp", named.to_str().unwrap()] {
            let expected = Some((named.clone(), ExecutableSource::Configured));
            let given = Some(place("other/my-omp"));
            assert_eq!(find(executable, given, &bundle), expected);
        }
        let on_drive = put("drive", "omp");
        assert_eq!(
            find("omp", None, &bundle),
            Some((on_drive, ExecutableSource::Configured))
        );
    }
    #[test]
    fn the_omp_of_any_version_of_aidex_is_known() {
        let bundle = Bundle(Some("/drive/app/versions/0.2.0-b/runtime/omp/omp".into()));
        for (program, expected) in [
            ("/drive/app/versions/0.2.0-b/runtime/omp/omp", true),
            ("/drive/app/versions/0.1.0-a/runtime/omp/omp", true),
            ("/drive/app/versions/0.1.0-a/runtime/omp/other", false),
            ("/drive/app/versions/runtime/omp/omp", false),
            ("/other/app/versions/0.1.0-a/runtime/omp/omp", false),
            ("/drive/tools/omp", false),
        ] {
            assert_eq!(
                came_with_aidex(Path::new(program), &bundle),
                expected,
                "{program}"
            );
            assert!(!came_with_aidex(Path::new(program), &Bundle(None)));
        }
    }
}
