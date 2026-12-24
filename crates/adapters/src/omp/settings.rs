//! Reading a project's files for the programs they name.
//!
//! A person trusts the list `trust.rs` makes of them, so a value that decides
//! what runs is read the way OMP reads it, or not at all. JSON is read as a
//! whole. `config.yml` can say one thing in many ways, and AiDEX has no reader
//! for all of them: it takes a list of plain or quoted entries, as people and
//! OMP write it, and anything else is [`Unclear`].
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
        // This key takes in the ones of another value.
        return if value.get("<<").is_some() {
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
            if name == "extensions" && value.replace(rest).is_some() {
                return Err(Unclear);
            }
        }
    }
    let Some(value) = value else {
        return Ok(vec![]);
    };
    yaml_list(value, &below).ok_or(Unclear)
}
/// The key a line starts with, and what follows its colon.
fn yaml_key(line: &str) -> Option<(&str, &str)> {
    let (name, rest) = match line.chars().next()? {
        quote @ ('"' | '\'') => line[1..].split_once(quote)?,
        _ => {
            let part = |c: char| c.is_ascii_alphanumeric() || "_.-".contains(c);
            line.split_at(line.find(|c| !part(c)).unwrap_or(line.len()))
        }
    };
    if name.is_empty() || name.contains('\\') {
        return None;
    }
    let rest = rest.trim_start_matches(BLANK).strip_prefix(':')?;
    (rest.is_empty() || rest.starts_with(BLANK)).then_some((name, rest))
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
/// The entry `text` starts with, which is all on one line, and what follows.
fn scalar(text: &str, flow: bool) -> Option<(String, &str)> {
    if let Some(quote) = text.chars().next().filter(|c| "\"'".contains(*c)) {
        let (entry, rest) = text[1..].split_once(quote)?;
        let escape = quote == '"' && entry.contains('\\');
        return (!escape && !entry.contains('\n')).then(|| (entry.to_owned(), rest));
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
    let first = |c: char| c.is_alphanumeric() || "_./~\\".contains(c);
    let part = |c: char| c.is_alphanumeric() || " _./~\\+@()$=^-".contains(c);
    (path.starts_with(first) && path.chars().all(part)).then(|| (entry.to_owned(), rest))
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
/// What in `text` can be a path: its words, what is in quotes on one line, and
/// what follows the key or dash a line of settings starts with.
pub(super) fn words(text: &str, names: &mut BTreeSet<String>) {
    let quotes = ['"', '\'', '`'];
    for line in text.lines() {
        // A folder in a variable is one word with what follows it.
        let line = line.replace("${", "$").replace("}/", "/");
        let end =
            |c: char| c.is_whitespace() || quotes.contains(&c) || "()[]{}<>,;|&=!".contains(c);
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
                "extensions: [a.ts, 'b c', \"d#e\",]",
                &["a.ts", "b c", "d#e"],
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
            "a: b\rextensions: [c]",
            "a: b\u{2028}extensions: [c]",
            "%YAML 1.2\n---\nextensions: [a]",
        ] {
            assert_eq!(yaml_extensions(text), Err(Unclear), "{text}");
        }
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
