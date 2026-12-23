//! `protocol/commands/` and the router name the same methods.
use super::register_all;
use crate::{lifecycle::ShutdownSignal, router::Router, services::Services};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::Arc,
};

/// The methods a command table documents: every backticked name in the first
/// cell of a row under a `| Method |` header.
fn documented(markdown: &str) -> Vec<String> {
    let mut methods = Vec::new();
    let mut in_table = false;
    for line in markdown.lines() {
        let Some(row) = line.strip_prefix('|') else {
            in_table = false;
            continue;
        };
        let first = row.split('|').next().unwrap_or_default().trim();
        if first == "Method" {
            in_table = true;
        } else if in_table && !first.starts_with("---") {
            methods.extend(first.split('`').skip(1).step_by(2).map(str::to_owned));
        }
    }
    methods
}

#[test]
fn every_registered_method_is_documented_once_and_nothing_else_is() {
    let root = crate::services::testing::temp_drive();
    let services = Arc::new(Services::open(root.path(), ShutdownSignal::new()).unwrap());
    let mut router = Router::new();
    register_all(&mut router, &services).unwrap();
    let registered: BTreeSet<String> = router.methods().map(str::to_owned).collect();

    let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../protocol/commands");
    let mut places: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for entry in std::fs::read_dir(docs).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|extension| extension == "md") {
            let file = path.file_name().unwrap().to_string_lossy().into_owned();
            for method in documented(&std::fs::read_to_string(&path).unwrap()) {
                places.entry(method).or_default().push(file.clone());
            }
        }
    }
    let known: BTreeSet<String> = places.keys().cloned().collect();
    let undocumented: Vec<_> = registered.difference(&known).collect();
    assert!(undocumented.is_empty(), "undocumented: {undocumented:#?}");
    let unregistered: Vec<_> = known.difference(&registered).collect();
    assert!(unregistered.is_empty(), "not registered: {unregistered:#?}");
    let repeated: Vec<_> = places.iter().filter(|(_, files)| files.len() > 1).collect();
    assert!(repeated.is_empty(), "documented twice: {repeated:#?}");
}

#[test]
fn only_the_first_cell_of_a_command_table_names_methods() {
    let markdown = "\
| Method | Params | Result |
| --- | --- | --- |
| `a.one` (stream) | `{x: \"a\\|b\"}` | `not.this` |
| `a.two`, `a.three` | none | - |

| Field | Meaning |
| --- | --- |
| `not.that` | text with `not.those` |
";
    assert_eq!(documented(markdown), ["a.one", "a.two", "a.three"]);
}
