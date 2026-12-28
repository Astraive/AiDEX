//! Looking at a package before a drive is changed: what it says, and what is refused.

mod common;

use std::fs;

use aidex_bundle::{
    KeyPair, Revocation, RevocationList, SignatureState, TrustStore, revocations_path,
};
use aidex_updater::{UpdateAction, UpdateError, UpdateSource, UpdaterConfig};
use common::{Fixture, Spec, host, other_target, raw_archive, sign, write_bundle};

fn config(fixture: &Fixture) -> UpdaterConfig {
    common::config(fixture.trust())
}

fn refusal(config: &UpdaterConfig, source: &UpdateSource) -> &'static str {
    config.inspect(source, host(), None).unwrap_err().reason()
}

#[test]
fn a_signed_package_says_what_it_is_in_every_form_and_nothing_is_written() {
    let fixture = Fixture::new();
    let spec = Spec::new("0.2.0").payload(300 * 1024);
    let archive = fixture.package("newest", &spec);
    let folder = archive.parent().unwrap().to_path_buf();
    let unpacked = fixture.bundle_dir("unpacked", &spec, true);
    let before = (fixture.tree(), fs::read_dir(&folder).unwrap().count());

    let config = config(&fixture);
    let info = config
        .inspect(&UpdateSource::LocalFile(archive.clone()), host(), None)
        .unwrap();
    assert_eq!(info.path, archive);
    assert_eq!(info.candidate.version, "0.2.0");
    assert_eq!(
        info.candidate.signature.key_id(),
        Some(fixture.key.key_id())
    );
    assert!(matches!(
        info.candidate.signature,
        SignatureState::Verified { .. }
    ));
    assert!(info.installed_bytes > 300 * 1024);
    assert!(info.required_free_bytes > info.installed_bytes);
    assert!(!info.desktop);
    // The folder that has the package, and the package before it was packed.
    let found = config
        .inspect(&UpdateSource::Directory(folder.clone()), host(), None)
        .unwrap();
    assert_eq!(found, info);
    let same = config
        .inspect(&UpdateSource::Directory(unpacked.clone()), host(), None)
        .unwrap();
    assert_eq!((same.path, same.candidate), (unpacked, info.candidate));
    assert_eq!(same.files, info.files);
    let after = (fixture.tree(), fs::read_dir(&folder).unwrap().count());
    assert!(after == before);
}

#[test]
fn a_package_that_may_not_be_installed_is_refused_without_a_drive() {
    let fixture = Fixture::new();
    let config = config(&fixture);
    let archive_of = |name: &str| fixture.out.path().join(format!("{name}{}", extension()));
    let pack = |name: &str, dir: &std::path::Path| {
        let archive = archive_of(name);
        raw_archive(dir, "aidex", &archive);
        UpdateSource::LocalFile(archive)
    };

    let unsigned = fixture.bundle_dir("unsigned", &Spec::new("0.1.0"), false);
    assert_eq!(refusal(&config, &pack("a", &unsigned)), "unsigned");
    assert_eq!(
        refusal(&config, &UpdateSource::Directory(unsigned.clone())),
        "unsigned"
    );

    sign(&unsigned, &KeyPair::generate("stranger").unwrap());
    assert_eq!(refusal(&config, &pack("b", &unsigned)), "unknown_key");

    let changed = fixture.bundle_dir("changed", &Spec::new("0.1.0"), true);
    let manifest = fs::read_to_string(changed.join("bundle.json")).unwrap();
    fs::write(
        changed.join("bundle.json"),
        manifest.replace("0.1.0", "0.1.1"),
    )
    .unwrap();
    assert_eq!(
        refusal(&config, &pack("c", &changed)),
        "signature_manifest_mismatch"
    );
    fs::write(changed.join("bundle.sig"), "{").unwrap();
    assert_eq!(
        refusal(&config, &pack("d", &changed)),
        "malformed_signature"
    );

    let foreign = fixture.out.path().join("foreign");
    write_bundle(&foreign, &Spec::new("0.1.0").target(other_target()));
    sign(&foreign, &fixture.key);
    assert_eq!(refusal(&config, &pack("e", &foreign)), "wrong_target");

    let empty = fixture.out.path().join("empty");
    fs::create_dir(&empty).unwrap();
    assert_eq!(
        refusal(&config, &UpdateSource::Directory(empty.clone())),
        "no_package"
    );
    fs::write(archive_of("f"), "not an archive").unwrap();
    assert_eq!(
        refusal(&config, &UpdateSource::LocalFile(archive_of("f"))),
        "invalid_source"
    );
    let missing = UpdateSource::LocalFile(archive_of("missing"));
    assert_eq!(refusal(&config, &missing), "source_not_found");
    assert_eq!(
        refusal(&common::config(TrustStore::empty()), &missing),
        "no_trusted_key"
    );
}

#[test]
fn a_key_that_the_drive_revoked_is_refused_for_that_drive() {
    let fixture = Fixture::new();
    let config = config(&fixture);
    let package = UpdateSource::LocalFile(fixture.package("v1", &Spec::new("0.1.0")));
    let paths = fixture.paths();
    config.inspect(&package, host(), Some(&paths)).unwrap();
    let mut revoked = RevocationList::default();
    revoked.add(Revocation {
        key_id: fixture.key.key_id().into(),
        revoked_at: None,
        reason: None,
    });
    revoked.store(&revocations_path(&paths)).unwrap();
    let error = config.inspect(&package, host(), Some(&paths)).unwrap_err();
    assert_eq!(error.reason(), "revoked_key");
    config.inspect(&package, host(), None).unwrap();
}

#[test]
fn the_installed_version_decides_what_a_package_would_do() {
    let fixture = Fixture::new();
    let config = config(&fixture);
    let inspect = |name: &str, spec: &Spec| {
        let package = UpdateSource::LocalFile(fixture.package(name, spec));
        config.inspect(&package, host(), None).unwrap()
    };
    let v2 = inspect("v2", &Spec::new("0.2.0"));
    assert_eq!(v2.action_over(None).unwrap(), UpdateAction::Install);

    fixture.install("0.2.0");
    let pointer = fixture.pointer().unwrap();
    let current = pointer.get(host());
    assert_eq!(v2.action_over(current).unwrap(), UpdateAction::UpToDate);
    let rebuilt = inspect("rebuilt", &Spec::new("0.2.0").tag("b"));
    assert_eq!(
        rebuilt.action_over(current).unwrap(),
        UpdateAction::UpToDate
    );
    let v3 = inspect("v3", &Spec::new("0.3.0"));
    assert_eq!(v3.action_over(current).unwrap(), UpdateAction::Upgrade);
    let v1 = inspect("v1", &Spec::new("0.1.0"));
    assert!(matches!(
        v1.action_over(current),
        Err(UpdateError::Downgrade { .. })
    ));
}

fn extension() -> &'static str {
    if host().is_windows() {
        ".zip"
    } else {
        ".tar.gz"
    }
}
