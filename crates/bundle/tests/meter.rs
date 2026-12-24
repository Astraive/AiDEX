//! Long work reports its bytes and stops when it is told to, wherever it is.

mod common;

use std::{fs, path::Path};

use aidex_bundle::{
    BundleError, FileRole, InstallLock, InstallSource, Meter, VerifyScope, layout, sha256_file,
    sha256_file_metered, steps, verify_bundle, verify_bundle_metered,
};
use aidex_drive::DrivePaths;

/// Run `work` once to count its blocks, then stop it at every one of them.
fn stops_everywhere(work: &mut dyn FnMut(Meter<'_>) -> Result<(), BundleError>) {
    let mut blocks = 0;
    work(&mut |_| {
        blocks += 1;
        true
    })
    .unwrap();
    assert!(blocks > 1);
    for last in 0..blocks {
        let mut seen = 0;
        let error = work(&mut |_| {
            seen += 1;
            seen <= last
        })
        .unwrap_err();
        assert!(matches!(error, BundleError::Cancelled), "{last}: {error}");
        assert_eq!(seen, last + 1, "it stops at once");
    }
}

#[test]
fn staging_and_verifying_count_every_byte_and_stop_at_every_block() {
    let (source, dir) = common::bundle(common::host(), "0.1.0", "a");
    common::add_file(
        &dir,
        "runtime/large",
        FileRole::Agent,
        &vec![1_u8; 700 * 1024],
    );
    let total = verify_bundle(&dir, VerifyScope::All)
        .unwrap()
        .manifest
        .total_bytes();
    let from = InstallSource::Directory(dir.clone());

    let staging = source.path().join("staging");
    let mut copied = 0;
    fs::create_dir(&staging).unwrap();
    let staged = steps::stage(&from, &staging, &mut |bytes| {
        copied += bytes;
        true
    })
    .unwrap();
    assert_eq!(copied, total);
    let mut hashed = 0;
    verify_bundle_metered(&staged, VerifyScope::All, &mut |bytes| {
        hashed += bytes;
        true
    })
    .unwrap();
    assert_eq!(hashed, total);

    stops_everywhere(&mut |meter| {
        fs::remove_dir_all(&staging).unwrap();
        fs::create_dir(&staging).unwrap();
        steps::stage(&from, &staging, meter).map(drop)
    });
    stops_everywhere(&mut |meter| verify_bundle_metered(&dir, VerifyScope::All, meter).map(drop));
    let large = dir.join("runtime/large");
    assert_eq!(
        sha256_file_metered(&large, &mut |_| true).unwrap(),
        sha256_file(&large).unwrap()
    );
    stops_everywhere(&mut |meter| sha256_file_metered(&large, meter).map(drop));
}

#[test]
fn comparing_with_an_installed_copy_can_be_stopped() {
    let drive = common::temp_drive();
    let (_source, dir) = common::bundle(common::host(), "0.1.0", "a");
    common::install(&InstallSource::Directory(dir.clone()), drive.path()).unwrap();
    let bundle = verify_bundle(&dir, VerifyScope::All).unwrap();
    let versions = drive.path().join("app/versions");
    stops_everywhere(&mut |meter| {
        steps::plan_commit(&versions, &bundle, meter).map(|plan| assert!(plan.is_reuse()))
    });
}

#[test]
fn an_install_waits_for_nobody_and_says_who_is_busy() {
    let drive = common::temp_drive();
    let (_source, dir) = common::bundle(common::host(), "0.1.0", "a");
    let from = InstallSource::Directory(dir);
    let paths = DrivePaths::open(drive.path()).unwrap();
    let other = InstallLock::acquire(&paths, "update upd_test").unwrap();
    let error = common::install(&from, drive.path()).unwrap_err();
    assert!(
        matches!(&error, BundleError::Busy { holder } if holder.starts_with("update upd_test by")),
        "{error}"
    );
    assert_eq!(common::staging_leftovers(drive.path()), 0);
    assert!(!Path::new(&layout::pointer_path(&paths)).exists());
    drop(other);
    common::install(&from, drive.path()).unwrap();
}
