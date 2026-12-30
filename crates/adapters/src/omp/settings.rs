//! Reading a project's files for the programs they name.
//!
//! A person trusts the list `trust.rs` makes of them, so a value that decides
//! what runs is read the way OMP reads it, or not at all. JSON is read as a
//! whole. `config.yml` can say one thing in many ways, and AiDEX has no reader
//! for all of them: it takes a plain or quoted value on one line and a list of
//! those, as people and OMP write them, and anything else is [`Unclear`].
use serde::de::IgnoredAny;
use serde_json::Value;
use std::collections::BTreeSet;
/// OMP may find something in the text that AiDEX does not.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Unclear;
const BLANK: [char; 2] = [' ', '\t'];
/// The value of a JSON file, or `None` when OMP cannot read it either.
pub(super) fn json(text: &str) -> Result<Option<Value>, Unclear> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    match serde_json::from_str(text) {
        Ok(value) => Ok(Some(value)),
        // JSON as such, with a number or a character only OMP takes.
        Err(_) if serde_json::from_str::<IgnoredAny>(text).is_ok() => Err(Unclear),
        Err(_) => Ok(None),
    }
}
/// The settings that name a program, besides `extensions`.
pub(super) const PROGRAMS: [&str; 6] = [
    "/shellPath",
    "/python/interpreter",
    "/ida/python",
    "/images/urls/command",
    "/images/urls/options/command/command",
    "/images/urls/options/ftp/commandBinary",
];
/// The setting that names a folder with a program in it.
pub(super) const FOLDERS: [&str; 1] = ["/ida/installDir"];
/// What a JSON value has in the settings of `list`.
pub(super) fn named(settings: &Value, list: &[&str]) -> Vec<String> {
    let named = list.iter().filter_map(|at| settings.pointer(at)?.as_str());
    let named = named.filter(|name| !name.trim().is_empty());
    named.map(str::to_owned).collect()
}
/// Whether an object in `value` takes in the keys of another one, as YAML can.
fn merges(value: &Value) -> bool {
    match value {
        Value::Array(values) => values.iter().any(merges),
        Value::Object(values) => values
            .iter()
            .any(|(key, value)| key == "<<" || merges(value)),
        _ => false,
    }
}
/// The paths in an `extensions` setting.
pub(super) fn entries(extensions: &Value) -> Vec<String> {
    let one = extensions.as_str().into_iter();
    let many = extensions.as_array().into_iter().flatten();
    one.chain(many.filter_map(Value::as_str))
        .map(str::to_owned)
        .collect()
}
/// The `extensions` setting of a `config.yml`.
pub(super) fn yaml_extensions(text: &str) -> Result<Vec<String>, Unclear> {
    if let Some(value) = json(text)? {
        return if merges(&value) {
            Err(Unclear)
        } else {
            Ok(entries(&value["extensions"]))
        };
    }
    // A key can only be hidden behind an escape.
    if !text.contains("extensions") && !text.contains('\\') {
        return Ok(vec![]);
    }
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let text = text.replace("\r\n", "\n");
    // Some of these end a line, or the whole text.
    let odd = |c: char| {
        c.is_control() && c != '\n' && c != '\t'
            || matches!(c, '\u{2028}' | '\u{2029}' | '\u{feff}')
    };
    if text.contains(odd) {
        return Err(Unclear);
    }
    let (mut value, mut below) = (None, vec![]);
    // The key the line belongs to: `None` before the first one, then whether
    // it is the wanted one.
    let mut key = None;
    let mut start = false;
    for line in text.split('\n') {
        let content = line.trim_start_matches(BLANK);
        if content.is_empty() || content.starts_with('#') {
            continue;
        }
        if hides(content, |name| name == "extensions") {
            return Err(Unclear);
        }
        let indent = &line[..line.len() - content.len()];
        let item = content.trim_end() == "-" || content.starts_with("- ");
        if key.is_none() && !start && line.trim_end_matches(BLANK) == "---" {
            start = true;
        } else if indent.contains('\t') || key.is_none() && !indent.is_empty() {
            // Not indented the way YAML asks for, or all of it is.
            return Err(Unclear);
        } else if !indent.is_empty() || key.is_some() && (item || content.starts_with([']', '}'])) {
            if key == Some(true) {
                below.push(line);
            }
        } else {
            let (name, rest) = yaml_key(line).ok_or(Unclear)?;
            key = Some(name == "extensions");
            if name == "<<" || name == "extensions" && value.replace(rest).is_some() {
                return Err(Unclear);
            }
        }
    }
    let Some(value) = value else {
        return Ok(vec![]);
    };
    yaml_list(value, &below).ok_or(Unclear)
}
/// What a `config.yml` has in the settings of `list`. A setting that is called
/// like one of them counts wherever it is.
pub(super) fn yaml_named(text: &str, list: &[&str]) -> Result<Vec<String>, Unclear> {
    let wanted = |name: &str| list.iter().any(|at| at.ends_with(&format!("/{name}")));
    if let Some(value) = json(text)? {
        return if merges(&value) {
            Err(Unclear)
        } else {
            Ok(named(&value, list))
        };
    }
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    // Where what a line says starts, and what it says.
    let lines = text.split(['\n', '\r']).map(|line| {
        let mut content = line.trim_matches(BLANK);
        while let Some(item) = content.strip_prefix('-').filter(|c| c.starts_with(BLANK)) {
            let item = item.trim_start_matches(BLANK);
            // What a dash with nothing but a comment is depends on what is above.
            if item.starts_with('#') {
                break;
            }
            content = item;
        }
        let start = line.trim_end_matches(BLANK).len() - content.len();
        (start, content)
    });
    let (comments, lines): (Vec<_>, Vec<_>) = lines
        .filter(|(_, content)| !content.is_empty())
        .partition(|(_, content)| content.starts_with('#'));
    // Such a line can still be the rest of a text in quotes.
    let quoted = comments.iter().filter(|(_, c)| c.contains(['"', '\'']));
    if quoted
        .chain(&lines)
        .any(|(_, content)| hides(content, wanted))
    {
        return Err(Unclear);
    }
    let mut lines = lines.into_iter().peekable();
    let mut found = vec![];
    while let Some((start, content)) = lines.next() {
        let Some((_, value)) = yaml_key(content).filter(|(name, _)| wanted(name)) else {
            continue;
        };
        let value = skip(value);
        // A group of settings can follow the key, but no more of its value.
        if let Some((next, content)) = lines.peek() {
            let key = yaml_key(content).is_some_and(|(_, value)| alone(value));
            let key = key || ["-", "---", "..."].contains(content);
            if !key || *next > start && !value.is_empty() {
                return Err(Unclear);
            }
        }
        if value.starts_with(['"', '\'']) {
            let (value, rest) = scalar(value, false).ok_or(Unclear)?;
            if !skip(rest).is_empty() {
                return Err(Unclear);
            }
            found.push(value);
        } else if !value.is_empty() && !value.starts_with(path_start) {
            return Err(Unclear);
        } else {
            let mut comment = value.match_indices('#').map(|(at, _)| at);
            let end = comment.find(|at| value[..*at].ends_with(BLANK));
            let value = value[..end.unwrap_or(value.len())].trim_end_matches(BLANK);
            found.push(value.to_owned());
            // A list or map on more than one line ends it earlier.
            if let Some((value, _)) = value.split_once([',', '[', ']', '{', '}']) {
                found.push(value.trim_end_matches(BLANK).to_owned());
            }
        }
    }
    found.retain(|program| !program.is_empty());
    Ok(found)
}
/// Whether a sign of YAML with `rest` after it stands on its own.
fn alone(rest: &str) -> bool {
    rest.is_empty() || rest.starts_with(BLANK)
}
/// Whether a line has a `wanted` key anywhere but at its start, or one that does
/// not show what it is called. A line is as long as a project makes it, so each
/// colon looks back only to the sign before its name.
fn hides(content: &str, wanted: impl Fn(&str) -> bool) -> bool {
    // A key or its value on a line of its own.
    if content.starts_with(':') || content.strip_prefix('?').is_some_and(alone) {
        return true;
    }
    let edge = |c: char| " \t,[]{}\"'".contains(c);
    content.match_indices(':').any(|(at, _)| {
        let key = content[..at].trim_end_matches(BLANK);
        let quote = key.chars().last().filter(|c| "\"'".contains(*c));
        if let Some(quote) = quote {
            let key = &key[..key.len() - 1];
            let start = key.rfind(quote).map_or(0, |at| at + 1);
            let name = &key[start..];
            let plain = name.replace(r"\\", "").replace(r"\/", "");
            return quote == '"' && plain.contains('\\') || start > 1 && wanted(name);
        }
        // Another colon is a part of the name, which can be the whole line.
        if !content[at + 1..].chars().next().is_none_or(edge) {
            return false;
        }
        let start = key.rfind(edge).map_or(0, |at| at + 1);
        let name = &key[start..];
        name.starts_with('*') || start > 0 && wanted(name)
    })
}
/// The key a line starts with, and what follows its colon.
fn yaml_key(line: &str) -> Option<(&str, &str)> {
    let quote = line.chars().next().filter(|c| "\"'".contains(*c));
    let (name, rest) = match quote {
        Some(quote) => line[1..].split_once(quote)?,
        None => {
            let part = |c: char| c.is_ascii_alphanumeric() || "_.-".contains(c);
            line.split_at(line.find(|c| !part(c)).unwrap_or(line.len()))
        }
    };
    if name.is_empty() || name.contains('\\') {
        return None;
    }
    let rest = rest.trim_start_matches(BLANK).strip_prefix(':')?;
    (quote.is_some() || alone(rest)).then_some((name, rest))
}
/// The entries of a list that starts beside its key or on the lines below it.
fn yaml_list(value: &str, below: &[&str]) -> Option<Vec<String>> {
    let whole = [&[value], below].concat().join("\n");
    let whole = skip(&whole);
    if let Some(list) = whole.strip_prefix('[') {
        let mut rest = skip(list);
        let mut items = vec![];
        while !rest.starts_with(']') {
            let (entry, after) = scalar(rest, true)?;
            items.push(entry);
            rest = skip(after);
            match rest.strip_prefix(',') {
                Some(after) => rest = skip(after),
                None if rest.starts_with(']') => {}
                None => return None,
            }
        }
        return skip(&rest[1..]).is_empty().then_some(items);
    }
    if !skip(value).is_empty() {
        let rest = whole.strip_prefix("null").or(whole.strip_prefix('~'))?;
        return skip(rest).is_empty().then(Vec::new);
    }
    let mut indent = None;
    let items = below.iter().map(|line| {
        let content = line.trim_start_matches(BLANK);
        let depth = line.len() - content.len();
        if *indent.get_or_insert(depth) != depth {
            return None;
        }
        let item = content.strip_prefix('-')?;
        item.starts_with(BLANK).then_some(())?;
        let (entry, rest) = scalar(skip(item), false)?;
        skip(rest).is_empty().then_some(entry)
    });
    items.collect()
}
/// `text` without the blanks, line ends and comments it starts with.
fn skip(mut text: &str) -> &str {
    loop {
        let rest = text.trim_start_matches([' ', '\t', '\n']);
        if rest.len() == text.len() || !rest.starts_with('#') {
            return rest;
        }
        text = rest
            .split_once('\n')
            .map_or("", |(comment, _)| &rest[comment.len()..]);
    }
}
/// What a path without quotes starts with. Other signs can mean something else
/// in YAML.
fn path_start(c: char) -> bool {
    c.is_alphanumeric() || "_./~\\".contains(c)
}
/// The entry `text` starts with, which is all on one line, and what follows.
fn scalar(text: &str, flow: bool) -> Option<(String, &str)> {
    if let Some(quoted) = text.strip_prefix('\'') {
        let (entry, rest) = quoted.split_once('\'')?;
        return (!entry.contains('\n')).then(|| (entry.to_owned(), rest));
    }
    if text.starts_with('"') {
        let mut chars = text.char_indices().skip(1);
        let end = loop {
            match chars.next()? {
                (at, '"') => break at + 1,
                // JSON and YAML read these alike.
                (_, '\\') => chars
                    .next()
                    .filter(|(_, c)| "\"\\/".contains(*c))
                    .map(drop)?,
                _ => {}
            }
        };
        let entry = serde_json::from_str(&text[..end]).ok()?;
        return Some((entry, &text[end..]));
    }
    let comment = text.match_indices('#').map(|(at, _)| at);
    let end = comment
        .filter(|at| text[..*at].ends_with(BLANK))
        .chain(text.find('\n'))
        .chain(text.find([',', ']']).filter(|_| flow))
        .min()
        .unwrap_or(text.len());
    // The blanks stay with the comment, which is none without them.
    let (entry, rest) = text.split_at(text[..end].trim_end_matches(BLANK).len());
    // The drive of a Windows path has the only colon that is no key's.
    let path = match entry.as_bytes() {
        [drive, b':', b'/' | b'\\', ..] if drive.is_ascii_alphabetic() => &entry[2..],
        _ => entry,
    };
    let part = |c: char| c.is_alphanumeric() || " _./~\\+@()$=^-".contains(c);
    (path.starts_with(path_start) && path.chars().all(part)).then(|| (entry.to_owned(), rest))
}
/// Every text in a JSON value, whole and in words.
pub(super) fn strings(value: &Value, names: &mut BTreeSet<String>) {
    match value {
        Value::String(text) => {
            names.insert(text.clone());
            words(text, names);
        }
        Value::Array(values) => values.iter().for_each(|value| strings(value, names)),
        Value::Object(values) => values.iter().for_each(|(name, value)| {
            names.insert(name.clone());
            strings(value, names);
        }),
        _ => {}
    }
}
/// What runs JavaScript. The name of the program follows, and does not need the
/// ending of its file.
const RUNNERS: [&str; 9] = [
    "node",
    "nodejs",
    "bun",
    "deno",
    "tsx",
    "ts-node",
    "nodemon",
    "fork",
    "process.execPath",
];
/// What in `text` can be a path: its words, what is in quotes on one line, and
/// what follows the key or dash a line of settings starts with. What JavaScript
/// is loaded by starts with `./`.
pub(super) fn words(text: &str, names: &mut BTreeSet<String>) {
    let quotes = ['"', '\'', '`'];
    let end = |c: char| c.is_whitespace() || quotes.contains(&c) || "()[]{}<>,;|&=!".contains(c);
    // A folder in a variable is one word with what follows it.
    let text = text.replace("${", "$").replace("}/", "/");
    let mut rest = text.split(end).filter(|word| !word.is_empty());
    while let Some(word) = rest.next() {
        let program = word.rsplit(['/', '\\']).next().unwrap_or_default();
        if RUNNERS.contains(&program.trim_end_matches(".exe")) {
            // After a subcommand and flags with a value.
            let next = rest.clone().filter(|word| !word.starts_with('-')).take(3);
            names.extend(next.map(|word| format!("./{word}")));
        }
    }
    for line in text.lines() {
        let setting = line.split(" #").next().unwrap_or_default();
        let setting = setting.trim_start().trim_start_matches("- ");
        let value = setting.split_once(": ").map_or(setting, |(_, value)| value);
        let words = line.split(end).chain(line.split(quotes)).chain([value]);
        names.extend(
            words
                .map(|word| word.trim().trim_end_matches(':'))
                .filter(|word| !word.is_empty())
                .map(str::to_owned),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_plain_list_of_extensions_is_read_as_yaml_does() {
        for (text, expected) in [
            ("", &[][..]),
            ("theme: dark", &[]),
            ("extensions:", &[]),
            ("extensions: null # none yet", &[]),
            ("extensions: []", &[]),
            ("theme: dark\nextensions:\n  []\n", &[]),
            (
                r#"extensions: [a.ts, 'b c', "d#e", "C:\\f\/g",]"#,
                &["a.ts", "b c", "d#e", r"C:\f/g"],
            ),
            ("---\n# mine\nextensions: [ a, # one\n  b\n]\n", &["a", "b"]),
            (
                "\u{feff}extensions:\r\n- a b/ü.md # one\r\n\r\n- ~/c\r\nmore: 1\r\n",
                &["a b/ü.md", "~/c"],
            ),
            (
                "'extensions' :\n    - C:\\tools\\a.ts\n    # two\n    - \"C:/b\"\nx:\n  - y",
                &["C:\\tools\\a.ts", "C:/b"],
            ),
            (
                "bash:\n  extensions: [no]\n  allow: \"^ls\\\\s\"\nextensions: [yes]",
                &["yes"],
            ),
            (r#"{"a": 1, "extensions": ["b\/c", 2]}"#, &["b/c"]),
        ] {
            let expected = expected.iter().map(|name| (*name).to_owned());
            assert_eq!(yaml_extensions(text), Ok(expected.collect()), "{text}");
        }
    }
    #[test]
    fn what_yaml_can_say_in_another_way_is_not_guessed() {
        for text in [
            "extensions: \"a\\x62\"",
            "extensions: [\"a\\x62\"]",
            "extensions: ['it''s']",
            "extensions: [a, [b]]",
            "extensions: [a, b: c]",
            "extensions: [a b\n  c]",
            "extensions: &all [a]",
            "extensions: *all",
            "extensions: !!seq [a]",
            "extensions: [a] b",
            "extensions: [a",
            "extensions:\n  - a\n   b",
            "extensions:\n  - a\n - b",
            "extensions:\n  - >-\n    a",
            "extensions:\n  - - a",
            "extensions:\n  -\n    a",
            "extensions:\n\t- a",
            "extensions:\n  a: b",
            "extensions: [a]\nextensions: [b]",
            "extensions: [a]\n---\nb: c",
            "  extensions: [a]",
            "{extensions: [a]}",
            "? extensions\n: [a]",
            "\"\\x65xtensions\": [a]",
            "all: &all\n  extensions: [a]\n<<: *all",
            "{\"<<\": {\"extensions\": [\"a\"]}}",
            "a: &a\n  extensions: [b]\n\"<<\" : *a",
            "a: {b: c\n}extensions: [d]",
            "a: b\rextensions: [c]",
            "a: b\u{2028}extensions: [c]",
            "%YAML 1.2\n---\nextensions: [a]",
        ] {
            assert_eq!(yaml_extensions(text), Err(Unclear), "{text}");
        }
    }
    #[test]
    fn a_program_in_the_settings_is_read_as_yaml_does() {
        let settings = "\u{feff}# shellPath: /bin/zsh\r
theme: {dark: titanium} # don't change\r
shellPath: my tools/sh # ours\r
python:\r
    # The project's own.\r
    interpreter: \"bin/python3.11\"\r
bash:\r
    patterns:\r
    - 'git commit: *'\r
    - image python:3.11 &\r
images:\r
    urls:\r
        command: tools/up {file}\r
        options: []\r
ida:\r
    python:\r
extensions:\r
    - a\r
";
        let expected = [
            "my tools/sh",
            "bin/python3.11",
            "tools/up {file}",
            "tools/up",
        ];
        for text in [settings, &settings.replace('\r', "")] {
            assert_eq!(yaml_named(text, &PROGRAMS).unwrap(), expected);
        }
        for (text, expected) in [
            ("shellPath: 'a b'", &["a b"][..]),
            (r#"shellPath: "C:\\a\/b""#, &[r"C:\a/b"]),
            ("a: |\n  a program:\n   shellPath: b", &["b"]),
            ("{\n\"shellPath\":a b, c: d,\ne: f}", &["a b, c: d,", "a b"]),
            (r#"{"python":{"interpreter":"a\u002fb"}}"#, &["a/b"]),
            ("theme: dark", &[]),
        ] {
            assert_eq!(yaml_named(text, &PROGRAMS).unwrap(), expected, "{text}");
        }
    }
    #[test]
    fn a_program_in_other_yaml_is_not_guessed() {
        for text in [
            "shellPath: \"bin\\x2fsh\"",
            "shellPath: 'it''s'",
            "shellPath: a\n  b",
            "shellPath: \"a\n  b\"",
            "shellPath:\n  a b",
            "shellPath:\n  - a",
            "shellPath: >-\n  a\n  b",
            "shellPath: |-\n  a",
            "shellPath: !!str a b",
            "shellPath: &a b c",
            "shellPath: ? 'b, c'",
            "a: &a b c\nshellPath: *a",
            "a: &a shellPath\n*a : b c",
            "a: &a shellPath\nb: {*a : b c}",
            "&a shellPath: b c",
            "!!str shellPath: b c",
            "? shellPath\n: b c",
            "a: {? shellPath\n: b c}",
            "a: {shellPath: b c}",
            "a: {'shellPath':b c}",
            "a: {b: \"c\"shellPath: d e}",
            "a: {b: \"c\n#\", shellPath: b c}",
            "\"shell\\x50ath\": b c",
            "python:\n  \"interp\\x72eter\": b c",
            "python: {interpreter: b c}",
            "{\n  shellPath: b\nc}",
            "{\n  shellPath: b\n}",
            "{\n  shellPath: b\n'c' :\"d\"}",
            "python:\n  interpreter: a\n    -  \n",
            "shellPath: a\n - # b",
            "a: b\r? shellPath\r: b c",
            "{\"python\": {\"<<\": {\"interpreter\": \"a\"}}}",
        ] {
            assert_eq!(yaml_named(text, &PROGRAMS), Err(Unclear), "{text}");
        }
    }
    /// A line that took time for each pair of its signs would take minutes.
    #[test]
    fn a_long_line_is_read_in_one_go() {
        const LONG: usize = 1 << 20;
        let started = std::time::Instant::now();
        for part in [
            "a:", ":", "a: ", ": ", "'a':", "\"a':", "\" :", "\\:", "[:", "- ",
        ] {
            for before in ["", "a: b", "\"", "'"] {
                let line = before.to_owned() + &part.repeat(LONG / part.len());
                for text in [line.clone(), line + "\nshellPath: a"] {
                    let _ = yaml_named(&text, &PROGRAMS);
                    let _ = yaml_extensions(&(text + "\nextensions: []"));
                }
            }
        }
        assert!(started.elapsed().as_secs() < 120);
    }
    #[test]
    fn json_only_omp_can_read_is_not_taken_for_none() {
        assert_eq!(json("\u{feff}[1]"), Ok(Some(serde_json::json!([1]))));
        assert_eq!(json("{\"a\": 1,}"), Ok(None));
        let deep = "[".repeat(200) + &"]".repeat(200);
        for text in ["\"\\ud800\"", "1e999", &deep] {
            assert_eq!(json(text), Err(Unclear), "{text}");
        }
    }
    #[test]
    fn a_line_of_settings_names_what_follows_its_key() {
        let mut names = BTreeSet::new();
        words("shellPath: ./my tools/sh # mine\n", &mut names);
        words("run(`${dir}/../a.sh`, x)", &mut names);
        for name in ["./my tools/sh", "./my", "$dir/../a.sh"] {
            assert!(names.contains(name), "{name} in {names:?}");
        }
    }
}
