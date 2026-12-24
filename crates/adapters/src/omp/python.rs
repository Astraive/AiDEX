//! What a Python program loads by the name of a module instead of by a path.
//!
//! This looks for the words of an import wherever they are, also in a command
//! line or a text. One too many costs nothing, since a name only counts when
//! the project has such a module. What a program finds out while it runs, such
//! as a folder it adds to Python's search path, is not seen.
use std::collections::BTreeSet;
/// A module, and what is taken from it.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Import {
    /// How many dots it starts with. One is the program's own folder and each
    /// other one the folder above. Without one, Python looks for the module.
    pub dots: usize,
    /// The packages it is in, from the outside, and itself.
    pub module: Vec<String>,
    /// Each can be a module too. `*` is all there is.
    pub names: Vec<String>,
}
const IMPORT: &str = "import";
const BLANK: [char; 2] = [' ', '\t'];
/// What Python runs when it starts a package by its name.
const MAIN: &str = "__main__";
fn part(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}
impl Import {
    fn of(module: &str, names: Vec<String>) -> Option<Self> {
        let name = module.trim_start_matches('.');
        let known = !module.is_empty() && module.chars().all(|c| part(c) || c == '.');
        let parts = name.split('.').filter(|part| !part.is_empty());
        known.then(|| Self {
            dots: module.len() - name.len(),
            module: parts.map(str::to_owned).collect(),
            names,
        })
    }
}
/// What starts Python, without the version.
const RUNNERS: [&str; 5] = ["python", "pythonw", "pypy", "py", "uv"];
/// Whether `text` has the name of a program that starts Python in it.
pub(super) fn runs(text: &str) -> bool {
    let mut words = text.split(|c: char| !part(c) && c != '.');
    words.any(|word| {
        let word = word.trim_end_matches(".exe");
        RUNNERS.contains(&word.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.'))
    })
}
/// Everything `text` imports by a name that is in it.
pub(super) fn imports(text: &str) -> BTreeSet<Import> {
    // A line that goes on in the next one.
    let text = text.replace("\\\r\n", " ").replace("\\\n", " ");
    let mut found = BTreeSet::new();
    let words: Vec<_> = text
        .match_indices(IMPORT)
        .map(|(at, _)| at)
        .filter(|at| !text[..*at].ends_with(part) && !text[at + IMPORT.len()..].starts_with(part))
        .collect();
    let mut start = 0;
    for (number, at) in words.iter().enumerate() {
        let end = words.get(number + 1).copied().unwrap_or(text.len());
        let (before, after) = (&text[start..*at], &text[at + IMPORT.len()..end]);
        start = at + IMPORT.len();
        let names = names(after);
        match from(before) {
            Some(module) => found.extend(Import::of(module, names)),
            None => found.extend(names.iter().filter_map(|name| Import::of(name, vec![]))),
        }
    }
    for (call, names) in [
        ("import_module(", &[][..]),
        ("__import__(", &[]),
        ("run_module(", &[MAIN]),
    ] {
        for rest in text.split(call).skip(1) {
            let rest = rest.trim_start();
            if let Some(quote) = rest.chars().next().filter(|c| "\"'".contains(*c))
                && let Some((module, _)) = rest[1..].split_once(quote)
            {
                let names = names.iter().map(|name| (*name).to_owned());
                found.extend(Import::of(module, names.collect()));
            }
        }
    }
    // `python -m module`, also with other flags before the letter.
    let end = |c: char| c.is_whitespace() || "\"'`,;[](){}".contains(c);
    let mut words = text.split(end).filter(|word| !word.is_empty());
    while let Some(word) = words.next() {
        let flags = word.strip_prefix('-').filter(|rest| !rest.starts_with('-'));
        if let Some((_, module)) = flags.and_then(|flags| flags.split_once('m')) {
            let module = Some(module).filter(|module| !module.is_empty());
            let module = module.or_else(|| words.clone().next()).unwrap_or_default();
            found.extend(Import::of(module, vec![MAIN.to_owned()]));
        }
    }
    found
}
/// The module in a `from module` that `text` ends with.
fn from(text: &str) -> Option<&str> {
    let text = text.trim_end_matches(BLANK);
    let module = text.trim_end_matches(|c| part(c) || c == '.').len();
    let (before, module) = text.split_at(module);
    let before = before.trim_end_matches(BLANK);
    match before.strip_suffix("from") {
        Some(rest) if !module.is_empty() && !rest.ends_with(part) => Some(module),
        // Without a blank before the dot.
        _ => module.strip_prefix("from").filter(|m| m.starts_with('.')),
    }
}
/// The names that follow an `import`: on its line, or between brackets.
fn names(text: &str) -> Vec<String> {
    let text = text.trim_start_matches(BLANK);
    let text = match text.strip_prefix('(') {
        Some(list) => list.split(')').next(),
        None => text.split(['\n', '\r', ';']).next(),
    };
    let lines = text.unwrap_or_default().lines();
    let lines = lines.map(|line| line.split('#').next().unwrap_or_default());
    let names = lines.flat_map(|line| line.split(',')).map(|name| {
        let name = name.trim_start();
        let end = name.find(|c| !part(c) && c != '.' && c != '*');
        name[..end.unwrap_or(name.len())].to_owned()
    });
    names.filter(|name| !name.is_empty()).collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Each import as `module` or `module: names`, with its dots.
    fn found(text: &str) -> Vec<String> {
        let imports = imports(text).into_iter();
        let mut found: Vec<_> = imports
            .map(|import| {
                let module = ".".repeat(import.dots) + &import.module.join(".");
                if import.names.is_empty() {
                    module
                } else {
                    format!("{module}: {}", import.names.join(" "))
                }
            })
            .collect();
        found.sort();
        found
    }
    #[test]
    fn imports_are_found_however_they_are_written() {
        for (text, expected) in [
            ("", &[][..]),
            ("import helpers", &["helpers"]),
            (
                "import a.b as c, d;import e # import f",
                &["a.b", "d", "e", "f"],
            ),
            ("from helpers import run", &["helpers: run"]),
            ("from .tools import x as y, z", &[".tools: x z"]),
            (
                "from . import (\n  a,  # one, two\n  b as c,\n)\nd = 1",
                &[".: a b"],
            ),
            ("from ..pkg.git import *", &["..pkg.git: *"]),
            ("from.a import b\nfrom .import c", &[".: c", ".a: b"]),
            ("from a \\\n    import b, \\\r\n    c", &["a: b c"]),
            (
                "try: import a\nexcept ImportError: import_a = important",
                &["a"],
            ),
            ("\u{feff}import größe\r\nimport b", &["b", "größe"]),
            (
                "importlib.import_module(\"tools.\" + name)\nimportlib.import_module( '.git', __package__)",
                &[".git", "tools"],
            ),
            (
                "__import__('a'); runpy.run_module(\"b.c\")",
                &["a", "b.c: __main__"],
            ),
        ] {
            assert_eq!(found(text), expected, "{text}");
        }
    }
    #[test]
    fn what_starts_python_is_known_by_its_name() {
        for text in [
            "#!/usr/bin/env python3.13\n",
            "[\"C:\\\\Python\\\\python.exe\"]",
            "py -3 -m a",
            "uv run -m a",
            ".venv/bin/pypy3",
        ] {
            assert!(runs(text), "{text}");
        }
        for text in ["", "node a.py", "copy happy.py", "pythonic uvx"] {
            assert!(!runs(text), "{text}");
        }
    }
    #[test]
    fn a_command_line_names_modules_too() {
        for (text, expected) in [
            (
                "python3 -m server.main --port 1",
                &["server.main: __main__"][..],
            ),
            ("python3\n-um\nserver", &["server: __main__"]),
            ("spawn(\"python3\", [\"-mserver\"])", &["server: __main__"]),
            ("python3 -c 'from a.b import main; main()'", &["a.b: main"]),
            ("python3 - <<EOF\nimport a\nEOF", &["a"]),
            ("python3 -m", &[]),
            ("python3 --mode x", &[]),
        ] {
            assert_eq!(found(text), expected, "{text}");
            assert!(runs(text), "{text}");
        }
    }
}
