//! `getopt`-style option parsing, so that an option's value is not mistaken for a
//! command or operand, nor the command for an option's value.

/// Which options of one program take a value.
#[derive(Clone, Copy, Debug)]
pub(super) struct Spec {
    /// Short options in `getopt` notation: `n:` takes a value (attached or the next
    /// word), `i::` only an attached one. Other letters take none.
    pub short: &'static str,
    /// Long options that take a value; their unambiguous prefixes count too. `!name` is
    /// one that takes none although it is such a prefix.
    pub long: &'static [&'static str],
}

impl Spec {
    pub const fn new(short: &'static str, long: &'static [&'static str]) -> Self {
        Self { short, long }
    }

    fn arity(self, letter: char) -> Arity {
        let mut rest = self.short.chars().skip_while(|known| *known != letter);
        rest.next();
        match (rest.next(), rest.next()) {
            (Some(':'), Some(':')) => Arity::Attached,
            (Some(':'), _) => Arity::Required,
            _ => Arity::None,
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Arity {
    None,
    Attached,
    Required,
}

/// The options a command line gives and what follows them.
#[derive(Debug, Default)]
pub(super) struct Options<'a> {
    /// Names without dashes (`n`, `max-args`) and values, in order.
    pub given: Vec<(&'a str, Option<&'a str>)>,
    /// Arguments that are neither options nor their values.
    pub operands: &'a [String],
}

impl<'a> Options<'a> {
    pub fn has(&self, names: &[&str]) -> bool {
        self.given.iter().any(|(name, _)| names.contains(name))
    }

    /// The values given to any option in `names`.
    pub fn values(&self, names: &[&str]) -> impl Iterator<Item = &'a str> {
        self.given
            .iter()
            .filter(move |(name, _)| names.contains(name))
            .filter_map(|(_, value)| *value)
    }
}

/// Parse the options before the first operand; `operands` is everything after them.
pub(super) fn leading<'a>(args: &'a [String], spec: Spec) -> Options<'a> {
    let mut parsed = Options::default();
    let mut index = 0;
    while let Some(arg) = args.get(index) {
        if !arg.starts_with('-') || arg == "-" {
            break;
        }
        index += 1;
        if arg == "--" {
            break;
        }
        if option(arg, args.get(index), spec, &mut parsed.given) {
            index += 1;
        }
    }
    parsed.operands = args.get(index..).unwrap_or_default();
    parsed
}

/// Parse options that may stand between operands, as GNU programs accept them, and
/// collect the operands.
pub(super) fn permuted(args: &[String], spec: Spec) -> (Options<'_>, Vec<&str>) {
    let mut parsed = Options::default();
    let mut operands = Vec::new();
    let mut index = 0;
    while let Some(arg) = args.get(index) {
        index += 1;
        if arg == "--" {
            operands.extend(args[index..].iter().map(String::as_str));
            break;
        }
        if !arg.starts_with('-') || arg == "-" {
            operands.push(arg);
        } else if option(arg, args.get(index), spec, &mut parsed.given) {
            index += 1;
        }
    }
    (parsed, operands)
}

/// Record the options in `arg`; whether the last one takes `next` as its value.
fn option<'a>(
    arg: &'a str,
    next: Option<&'a String>,
    spec: Spec,
    given: &mut Vec<(&'a str, Option<&'a str>)>,
) -> bool {
    let next = next.map(String::as_str);
    if let Some(long) = arg.strip_prefix("--") {
        let (typed, attached) = match long.split_once('=') {
            Some((name, value)) => (name, Some(value)),
            None => (long, None),
        };
        let flag = |name: &&str| name.strip_prefix('!') == Some(typed);
        let known = spec
            .long
            .iter()
            .find(|name| name.starts_with(typed))
            .filter(|_| !spec.long.iter().any(flag));
        let consumes = known.is_some() && attached.is_none();
        let value = if consumes { next } else { attached };
        given.push((known.copied().unwrap_or(typed), value));
        return consumes;
    }
    let letters = &arg[1..];
    for (start, letter) in letters.char_indices() {
        let end = start + letter.len_utf8();
        let (name, attached) = (&letters[start..end], &letters[end..]);
        match spec.arity(letter) {
            Arity::None => given.push((name, None)),
            Arity::Required if attached.is_empty() => {
                given.push((name, next));
                return true;
            }
            Arity::Attached | Arity::Required => {
                given.push((name, (!attached.is_empty()).then_some(attached)));
                return false;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::{Spec, leading};

    #[test]
    fn values_attach_or_follow_and_end_a_cluster() {
        let words = |line: &str| line.split(' ').map(str::to_owned).collect::<Vec<_>>();
        let spec = Spec::new("n:i::", &["max-args"]);
        for (line, operands, given) in [
            ("-vn 1 x", "x", vec![("v", None), ("n", Some("1"))]),
            ("-n1 x", "x", vec![("n", Some("1"))]),
            ("-in x", "x", vec![("i", Some("n"))]),
            ("-i x", "x", vec![("i", None)]),
            ("--max-a 1 x", "x", vec![("max-args", Some("1"))]),
            ("--max-args=1 x", "x", vec![("max-args", Some("1"))]),
            ("--other x", "x", vec![("other", None)]),
            ("-v -- -n", "-n", vec![("v", None)]),
            ("- -n", "- -n", vec![]),
        ] {
            let args = words(line);
            let parsed = leading(&args, spec);
            assert_eq!(parsed.operands, words(operands), "{line}");
            assert_eq!(parsed.given, given, "{line}");
        }
    }
}
