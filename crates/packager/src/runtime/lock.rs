//! `portable/toolchains/omp.lock.json`: the exact Oh My Pi release files AiDEX accepts.
//!
//! The lock is compiled into the packager, so no option can point it at other digests.
//! It pins one executable per platform and every license text that ships with them, each
//! by URL, size, and SHA-256. The release's own checksum file is not consulted: it lives
//! next to the files it describes and can be replaced together with them.

use std::collections::HashSet;

use aidex_bundle::{is_sha256_hex, validate_bundle_path, validate_version};
use serde::Deserialize;

use crate::error::PackagerError;

const OMP_LOCK: &str = include_str!("../../../../portable/toolchains/omp.lock.json");
const LOCK_SCHEMA_VERSION: u32 = 1;

/// Largest runtime file AiDEX packages. The runtime installer in `aidex-adapters` has
/// the same limit. Raising it is a decision about USB size and update time, so a release
/// that outgrows it must fail here instead of quietly making every drive larger.
pub const MAX_RUNTIME_FILE_BYTES: u64 = 256 * 1024 * 1024;

/// A file that is accepted only with exactly this size and digest.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Pinned<'a> {
    pub file: &'a str,
    pub url: &'a str,
    pub size: u64,
    pub sha256: &'a str,
}

/// The parsed lock file.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeLock {
    schema_version: u32,
    /// Component name; also the directory under `runtime/` and `licenses/`.
    pub component: String,
    pub version: String,
    /// One standalone executable per platform.
    pub assets: Vec<LockedAsset>,
    /// Texts that must accompany every asset.
    pub licenses: Vec<LockedText>,
}

/// The executable for one platform.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LockedAsset {
    /// `<os>-<arch>`. Not every platform is a bundle target yet (`windows-arm64`).
    pub platform: String,
    file: String,
    url: String,
    size: u64,
    sha256: String,
}

/// A license text and the component it covers.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LockedText {
    pub component: String,
    pub version: String,
    /// SPDX expression, or `NOASSERTION` when the text itself lists many licenses.
    pub spdx: String,
    /// Project the component comes from.
    pub source: String,
    pub purl: Option<String>,
    file: String,
    url: String,
    size: u64,
    sha256: String,
}

impl LockedAsset {
    pub fn pinned(&self) -> Pinned<'_> {
        Pinned {
            file: &self.file,
            url: &self.url,
            size: self.size,
            sha256: &self.sha256,
        }
    }
}

impl LockedText {
    pub fn pinned(&self) -> Pinned<'_> {
        Pinned {
            file: &self.file,
            url: &self.url,
            size: self.size,
            sha256: &self.sha256,
        }
    }
}

impl RuntimeLock {
    /// The Oh My Pi lock this packager was built with.
    pub fn omp() -> Result<Self, PackagerError> {
        Self::parse(OMP_LOCK.as_bytes())
            .map_err(|error| PackagerError::new(format!("omp.lock.json: {error}")))
    }

    pub fn parse(json: &[u8]) -> Result<Self, PackagerError> {
        let lock: Self = serde_json::from_slice(json)
            .map_err(|error| PackagerError::new(format!("malformed runtime lock: {error}")))?;
        lock.validate()?;
        Ok(lock)
    }

    /// The executable for `platform` (`linux-x64`, ...).
    pub fn asset(&self, platform: &str) -> Result<&LockedAsset, PackagerError> {
        self.assets
            .iter()
            .find(|asset| asset.platform == platform)
            .ok_or_else(|| {
                PackagerError::new(format!(
                    "{} {} has no file for `{platform}` (available: {})",
                    self.component,
                    self.version,
                    self.platforms().join(", ")
                ))
            })
    }

    pub fn platforms(&self) -> Vec<&str> {
        self.assets
            .iter()
            .map(|asset| asset.platform.as_str())
            .collect()
    }

    fn validate(&self) -> Result<(), PackagerError> {
        let refuse = |reason: String| Err(PackagerError::new(reason));
        if self.schema_version != LOCK_SCHEMA_VERSION {
            return refuse(format!(
                "runtime lock schema {} is not supported (this packager reads {LOCK_SCHEMA_VERSION})",
                self.schema_version
            ));
        }
        let plain = |name: &str| !name.contains('/') && validate_bundle_path(name).is_ok();
        if !plain(&self.component) {
            return refuse(format!("`{}` is not a component name", self.component));
        }
        validate_version(&self.version).map_err(PackagerError::new)?;
        if !self
            .licenses
            .iter()
            .any(|text| text.component == self.component && text.version == self.version)
        {
            return refuse(format!(
                "the lock has no license text for {} {}",
                self.component, self.version
            ));
        }
        let mut platforms = HashSet::new();
        if let Some(asset) = self
            .assets
            .iter()
            .find(|asset| !platforms.insert(asset.platform.as_str()))
        {
            return refuse(format!("`{}` is locked twice", asset.platform));
        }
        let mut names = HashSet::new();
        for pinned in self
            .assets
            .iter()
            .map(LockedAsset::pinned)
            .chain(self.texts())
        {
            let Pinned {
                file, url, size, ..
            } = pinned;
            if !plain(file) || !names.insert(file.to_ascii_lowercase()) {
                return refuse(format!("`{file}` is not a unique plain file name"));
            }
            if !url.starts_with("https://") {
                return refuse(format!("`{file}` must be downloaded over https"));
            }
            if !is_sha256_hex(pinned.sha256) {
                return refuse(format!("`{file}` has no lowercase SHA-256"));
            }
            if size == 0 {
                return refuse(format!("`{file}` has no size"));
            }
            if size > MAX_RUNTIME_FILE_BYTES {
                return refuse(format!(
                    "`{file}` of {} {} is {size} bytes, more than the {MAX_RUNTIME_FILE_BYTES} bytes ({} MiB) AiDEX allows for one runtime file; keep the last version that fits, or raise the limit deliberately in the packager and the runtime installer",
                    self.component,
                    self.version,
                    MAX_RUNTIME_FILE_BYTES / (1024 * 1024)
                ));
            }
        }
        Ok(())
    }

    /// Every license text as a pinned file.
    pub fn texts(&self) -> impl Iterator<Item = Pinned<'_>> {
        self.licenses.iter().map(LockedText::pinned)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use aidex_bundle::{Target, sha256_hex};
    use serde_json::{Value, json};

    /// A small lock whose files are `omp <platform>` and `text <component>`.
    pub(crate) fn sample() -> Value {
        let pinned = |file: &str, contents: &str| {
            json!({
                "file": file,
                "url": format!("https://example.invalid/v1.2.3/{file}"),
                "size": contents.len(),
                "sha256": sha256_hex(contents.as_bytes()),
            })
        };
        let merge = |mut base: Value, extra: Value| {
            base.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            base
        };
        let assets: Vec<Value> = Target::ALL
            .iter()
            .map(|target| {
                let platform = target.as_str();
                merge(
                    json!({ "platform": platform }),
                    pinned(&format!("omp-{platform}"), &format!("omp {platform}")),
                )
            })
            .collect();
        let text = |component: &str, spdx: &str, purl: Value, file: &str| {
            merge(
                json!({
                    "component": component,
                    "version": "1.2.3",
                    "spdx": spdx,
                    "source": format!("https://example.invalid/{component}"),
                    "purl": purl,
                }),
                pinned(file, &format!("text {component}")),
            )
        };
        json!({
            "schema_version": 1,
            "component": "omp",
            "version": "1.2.3",
            "assets": assets,
            "licenses": [
                text("omp", "MIT", "pkg:github/example/omp@v1.2.3".into(), "LICENSE"),
                text("omp-third-party", "NOASSERTION", Value::Null, "THIRD-PARTY-NOTICES.txt"),
                text("bun", "MIT", "pkg:github/example/bun@v1.2.3".into(), "BUN-LICENSE.md"),
            ],
        })
    }

    pub(crate) fn sample_lock() -> RuntimeLock {
        parse(&sample()).unwrap()
    }

    fn parse(value: &Value) -> Result<RuntimeLock, PackagerError> {
        RuntimeLock::parse(value.to_string().as_bytes())
    }

    #[test]
    fn the_shipped_lock_covers_every_bundle_target_with_one_omp_release() {
        let lock = RuntimeLock::omp().unwrap();
        assert_eq!(lock.component, "omp");
        assert_eq!(lock.assets.len(), 6);
        for target in Target::ALL {
            let asset = lock.asset(target.as_str()).unwrap().pinned();
            assert_eq!(asset.file.ends_with(".exe"), target.is_windows());
        }
        // The musl build needs a musl loader and libstdc++ from the host; the glibc one
        // runs on ordinary distributions.
        assert!(lock.assets.iter().all(|asset| !asset.file.contains("musl")));
        let release = format!("/v{}/", lock.version);
        for asset in &lock.assets {
            assert!(asset.url.contains(&release), "{}", asset.url);
        }
        let covered: Vec<_> = lock
            .licenses
            .iter()
            .map(|text| text.component.as_str())
            .collect();
        assert_eq!(covered, ["omp", "omp-third-party", "bun"]);
    }

    #[test]
    fn the_locked_release_is_the_version_the_workspace_develops_against() {
        let package: Value =
            serde_json::from_str(include_str!("../../../../package.json")).unwrap();
        if let Some(version) = package["dependencies"]["@oh-my-pi/pi-coding-agent"].as_str() {
            assert_eq!(version, RuntimeLock::omp().unwrap().version);
        }
    }

    #[test]
    fn a_release_that_outgrows_the_file_limit_is_refused_with_its_size() {
        let mut lock = sample();
        lock["assets"][0]["size"] = MAX_RUNTIME_FILE_BYTES.into();
        parse(&lock).unwrap();
        lock["assets"][0]["size"] = 387_324_432_u64.into();
        let error = parse(&lock).unwrap_err().to_string();
        for part in ["omp-windows-x64", "1.2.3", "387324432", "256 MiB"] {
            assert!(error.contains(part), "{part}: {error}");
        }
    }

    #[test]
    fn an_unknown_platform_names_the_available_ones() {
        let error = sample_lock().asset("plan9-x64").unwrap_err().to_string();
        assert!(
            error.contains("plan9-x64") && error.contains("linux-x64"),
            "{error}"
        );
    }

    #[test]
    fn incomplete_or_loose_locks_are_refused() {
        type Edit = fn(&mut Value);
        let edits: [(&str, Edit); 11] = [
            ("schema", |v| v["schema_version"] = 2.into()),
            ("unknown field", |v| v["mirror"] = "https://x".into()),
            ("version", |v| v["version"] = "latest".into()),
            ("component", |v| v["component"] = "../omp".into()),
            ("plain http", |v| {
                v["assets"][0]["url"] = "http://example.invalid/omp".into();
            }),
            ("digest", |v| v["assets"][0]["sha256"] = "abc".into()),
            ("no size", |v| v["assets"][0]["size"] = 0.into()),
            ("path", |v| v["licenses"][0]["file"] = "../LICENSE".into()),
            ("same file twice", |v| {
                v["licenses"][1]["file"] = "license".into();
            }),
            ("same platform twice", |v| {
                v["assets"][1]["platform"] = v["assets"][0]["platform"].clone();
            }),
            ("no license for omp", |v| {
                v["licenses"].as_array_mut().unwrap().remove(0);
            }),
        ];
        for (name, edit) in edits {
            let mut lock = sample();
            edit(&mut lock);
            assert!(parse(&lock).is_err(), "{name}");
        }
    }
}
