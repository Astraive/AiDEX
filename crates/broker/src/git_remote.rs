//! Resolve a git remote name to its push destination, so `git.push` intents carry a
//! classified destination (and a credential consumer) instead of an unknown one.
//!
//! Only the repository's own `.git/config` is read (through the confined root). The
//! broker's launcher runs git with `HOME` in a scratch directory and, when it injects
//! a credential, with `GIT_CONFIG_NOSYSTEM=1`, so no other configuration can redirect
//! the push. Configurations that could still rewrite the URL (`insteadOf`,
//! `pushInsteadOf`, includes, per-worktree configuration, several URLs), and files with
//! anything this parser does not read exactly as git does (escapes, continuation
//! lines, malformed headers), are reported as inexact: the destination stays unknown
//! and no credential is injected.

use std::{fs, io::Read};

use aidex_core::WorkspacePath;
use aidex_policy::{NetworkKind, NetworkTarget, classify_network};
use aidex_vault::ConsumerScope;
use aidex_workspace::{Access, ConfinedRoot};

/// Largest repository config read.
const MAX_CONFIG_BYTES: u64 = 1024 * 1024;

/// How a remote is reached.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Transport {
    Https,
    Http,
    Ssh,
    Git,
    Local,
}

impl Transport {
    fn default_port(self) -> u16 {
        match self {
            Self::Https => 443,
            Self::Http => 80,
            Self::Ssh => 22,
            Self::Git => 9418,
            Self::Local => 0,
        }
    }

    fn scheme(self) -> &'static str {
        match self {
            Self::Https => "https",
            Self::Http => "http",
            Self::Ssh => "ssh",
            Self::Git => "git",
            Self::Local => "file",
        }
    }
}

/// A remote's push destination as far as the repository config states it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct GitRemote {
    pub name: String,
    /// The URL without user info, for cards and audit.
    pub display: String,
    pub transport: Transport,
    /// Lowercase host for network transports.
    pub host: Option<String>,
    pub port: Option<u16>,
    /// The configured URL carries user info (possibly a credential).
    pub embeds_credentials: bool,
    /// `false` when other configuration could change where git actually pushes.
    pub exact: bool,
}

impl GitRemote {
    fn effective_port(&self) -> u16 {
        self.port.unwrap_or_else(|| self.transport.default_port())
    }

    /// The classified destination, when the remote is exact and networked.
    pub fn network_target(&self) -> Option<NetworkTarget> {
        if !self.exact || self.transport == Transport::Local {
            return None;
        }
        classify_network(self.host.as_deref()?, self.effective_port()).ok()
    }

    /// `host` or `host:port` (non-default port), as used in `git:` consumer scopes.
    fn authority(&self) -> Option<String> {
        let host = self.host.as_deref()?;
        let shown = if host.contains(':') {
            format!("[{host}]")
        } else {
            host.to_owned()
        };
        Some(match self.port {
            Some(port) if port != self.transport.default_port() => format!("{shown}:{port}"),
            _ => shown,
        })
    }

    /// The vault consumer a stored HTTP credential must allow (`git:<host[:port]>`).
    /// Only HTTPS remotes qualify, plus plain HTTP to a loopback address (local test
    /// servers); credentials are never sent in clear text over a network.
    pub fn credential_consumer(&self) -> Option<ConsumerScope> {
        if !self.exact || self.embeds_credentials {
            return None;
        }
        let eligible = match self.transport {
            Transport::Https => true,
            Transport::Http => self
                .network_target()
                .is_some_and(|target| target.kind() == NetworkKind::Loopback),
            _ => false,
        };
        if !eligible {
            return None;
        }
        let host = self.host.as_deref()?;
        let target = match self.port {
            Some(port) if port != self.transport.default_port() => format!("{host}:{port}"),
            _ => host.to_owned(),
        };
        ConsumerScope::git(target).ok()
    }

    /// `scheme://authority/`, the prefix an injected `http.<url>.extraHeader` is
    /// scoped to.
    pub fn url_prefix(&self) -> Option<String> {
        Some(format!(
            "{}://{}/",
            self.transport.scheme(),
            self.authority()?
        ))
    }
}

/// Look up `remote` in the workspace repository's `.git/config`. `None` when there
/// is no readable config or no such remote.
pub(crate) fn resolve(root: &ConfinedRoot, remote: &str) -> Option<GitRemote> {
    let path = WorkspacePath::new(".git/config").ok()?;
    let absolute = root.resolve(&path, Access::Read).ok()?;
    let metadata = fs::symlink_metadata(&absolute).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_CONFIG_BYTES {
        return None;
    }
    let mut text = String::new();
    fs::File::open(&absolute)
        .ok()?
        .take(MAX_CONFIG_BYTES)
        .read_to_string(&mut text)
        .ok()?;
    from_config(&text, remote)
}

/// One variable of a git config file.
struct Variable {
    /// Lowercase section name.
    section: String,
    /// Subsection as written between the quotes (case-sensitive).
    subsection: Option<String>,
    /// Lowercase variable name.
    key: String,
    value: String,
}

/// The variables of a git config file, in order.
#[derive(Default)]
struct Config {
    variables: Vec<Variable>,
    /// Something was not parsed the way git may read it (an unterminated header,
    /// an escape, a continuation line), so the variables cannot be relied on.
    uncertain: bool,
}

/// Parse git config `text`. Like git, a header may be followed by a variable (or
/// another header) on the same line.
fn parse_config(text: &str) -> Config {
    let mut config = Config::default();
    let mut section = None;
    for line in text.strip_prefix('\u{feff}').unwrap_or(text).lines() {
        let mut rest = line.trim_start_matches(is_space);
        while let Some(header) = rest.strip_prefix('[') {
            match parse_header(header, &mut config.uncertain) {
                Some((name, subsection, after)) => {
                    section = Some((name, subsection));
                    rest = after.trim_start_matches(is_space);
                }
                None => {
                    config.uncertain = true;
                    section = None;
                    rest = "";
                }
            }
        }
        if rest.is_empty() || rest.starts_with(['#', ';']) {
            continue;
        }
        match (&section, parse_variable(rest, &mut config.uncertain)) {
            (Some((name, subsection)), Some((key, value))) => config.variables.push(Variable {
                section: name.clone(),
                subsection: subsection.clone(),
                key,
                value,
            }),
            _ => config.uncertain = true,
        }
    }
    config
}

fn is_space(ch: char) -> bool {
    matches!(ch, ' ' | '\t' | '\r' | '\n' | '\u{b}' | '\u{c}')
}

/// Parse a section header after its `[`: the section, its subsection, and the text
/// after the closing `]`. `None` when it is malformed.
fn parse_header<'a>(
    header: &'a str,
    uncertain: &mut bool,
) -> Option<(String, Option<String>, &'a str)> {
    let end = header.find(|ch: char| !ch.is_ascii_alphanumeric() && ch != '-' && ch != '.')?;
    let name = header[..end].to_ascii_lowercase();
    let rest = &header[end..];
    if name.is_empty() {
        return None;
    }
    if let Some(after) = rest.strip_prefix(']') {
        // Deprecated `[section.subsection]`.
        return Some(match name.split_once('.') {
            Some((section, subsection)) => {
                *uncertain = true;
                (section.to_owned(), Some(subsection.to_owned()), after)
            }
            None => (name, None, after),
        });
    }
    let quoted = rest.trim_start_matches(is_space);
    if quoted.len() == rest.len() {
        return None;
    }
    let mut chars = quoted.strip_prefix('"')?.chars();
    let mut subsection = String::new();
    loop {
        match chars.next()? {
            '"' => break,
            '\\' => {
                *uncertain = true;
                subsection.push(chars.next()?);
            }
            ch => subsection.push(ch),
        }
    }
    Some((name, Some(subsection), chars.as_str().strip_prefix(']')?))
}

/// Parse `key [= value]` with quotes and trailing comments. `None` when malformed.
fn parse_variable(line: &str, uncertain: &mut bool) -> Option<(String, String)> {
    let end = line
        .find(|ch: char| !ch.is_ascii_alphanumeric() && ch != '-')
        .unwrap_or(line.len());
    let key = line[..end].to_ascii_lowercase();
    if !key.starts_with(|ch: char| ch.is_ascii_alphabetic()) {
        return None;
    }
    let rest = line[end..].trim_matches(is_space);
    if rest.is_empty() {
        return Some((key, String::new()));
    }
    let mut value = String::new();
    // Length up to the last character that is not trailing whitespace.
    let mut kept = 0;
    let mut quoted = false;
    let mut chars = rest.strip_prefix('=')?.trim_start_matches(is_space).chars();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => {
                quoted = !quoted;
                continue;
            }
            '#' | ';' if !quoted => break,
            '\\' => {
                // Escapes, and a trailing backslash that continues the line.
                *uncertain = true;
                value.extend(chars.next());
            }
            ch => value.push(ch),
        }
        if quoted || !is_space(ch) {
            kept = value.len();
        }
    }
    if quoted {
        return None;
    }
    value.truncate(kept);
    Some((key, value))
}

/// Whether `variable` lets configuration outside the remote's own URLs decide where
/// a push goes: URL rewrites, includes, and per-worktree configuration.
fn redirects(variable: &Variable) -> bool {
    match variable.section.as_str() {
        "include" | "includeif" => true,
        "url" => matches!(variable.key.as_str(), "insteadof" | "pushinsteadof"),
        "extensions" => variable.key == "worktreeconfig",
        _ => false,
    }
}

/// Parse git config text for `remote`'s push URL.
pub(crate) fn from_config(text: &str, remote: &str) -> Option<GitRemote> {
    let config = parse_config(text);
    let values = |key: &str| -> Vec<&str> {
        config
            .variables
            .iter()
            .filter(|variable| {
                variable.section == "remote"
                    && variable.subsection.as_deref() == Some(remote)
                    && variable.key == key
            })
            .map(|variable| variable.value.as_str())
            .collect()
    };
    let mut chosen = values("pushurl");
    if chosen.is_empty() {
        chosen = values("url");
    }
    let mut parsed = parse_url(chosen.first()?)?;
    parsed.name = remote.to_owned();
    parsed.exact &=
        chosen.len() == 1 && !config.uncertain && !config.variables.iter().any(redirects);
    Some(parsed)
}

/// Parse a git URL (`scheme://[user@]host[:port]/path`, scp-like `user@host:path`,
/// or a local path).
pub(crate) fn parse_url(url: &str) -> Option<GitRemote> {
    let url = url.trim();
    if url.is_empty() {
        return None;
    }
    // `<helper>::<address>` runs a remote helper program.
    if url
        .trim_start_matches(|ch: char| ch.is_ascii_alphanumeric() || "+-.".contains(ch))
        .starts_with("::")
    {
        return None;
    }
    if let Some((scheme, rest)) = url.split_once("://") {
        let transport = match scheme.to_ascii_lowercase().as_str() {
            "https" => Transport::Https,
            "http" => Transport::Http,
            "ssh" | "git+ssh" | "ssh+git" => Transport::Ssh,
            "git" => Transport::Git,
            "file" => return Some(local(url)),
            _ => return None,
        };
        let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
        let (userinfo, hostport) = match authority.rsplit_once('@') {
            Some((userinfo, hostport)) => (Some(userinfo), hostport),
            None => (None, authority),
        };
        // Clients may end or decode the authority at these characters, so the host
        // shown here could differ from the one contacted.
        if hostport.contains('%') || authority.contains(['?', '#', '\\']) {
            return None;
        }
        let (host, port) = split_host_port(hostport)?;
        let display = format!(
            "{}://{}{}/{path}",
            transport.scheme(),
            if host.contains(':') {
                format!("[{host}]")
            } else {
                host.clone()
            },
            port.map(|port| format!(":{port}")).unwrap_or_default()
        );
        return Some(GitRemote {
            name: String::new(),
            display,
            transport,
            host: Some(host),
            port,
            // HTTP user info may be a credential; an ssh user name is not.
            embeds_credentials: userinfo.is_some()
                && matches!(transport, Transport::Https | Transport::Http),
            exact: true,
        });
    }
    // scp-like syntax: `[user@]host:path`, with no `/` before the colon and not a
    // Windows drive letter.
    if let Some((before, path)) = url.split_once(':')
        && !has_drive_prefix(url)
        && !before.contains(['/', '\\'])
    {
        let host = before.rsplit_once('@').map_or(before, |(_, host)| host);
        if host.is_empty() {
            return None;
        }
        return Some(GitRemote {
            name: String::new(),
            display: format!("{}:{path}", host.to_ascii_lowercase()),
            transport: Transport::Ssh,
            host: Some(host.to_ascii_lowercase()),
            port: None,
            embeds_credentials: false,
            exact: true,
        });
    }
    let mut remote = local(url);
    // Elsewhere than on Windows git reads `c:path` as a path on the ssh host `c`.
    remote.exact = cfg!(windows) || !has_drive_prefix(url);
    Some(remote)
}

/// Whether `url` starts with a Windows drive letter (`c:`).
fn has_drive_prefix(url: &str) -> bool {
    url.split_once(':').is_some_and(|(drive, _)| {
        drive.len() == 1 && drive.chars().all(|ch| ch.is_ascii_alphabetic())
    })
}

fn local(url: &str) -> GitRemote {
    GitRemote {
        name: String::new(),
        display: url.to_owned(),
        transport: Transport::Local,
        host: None,
        port: None,
        embeds_credentials: false,
        exact: true,
    }
}

fn split_host_port(hostport: &str) -> Option<(String, Option<u16>)> {
    if let Some(rest) = hostport.strip_prefix('[') {
        let (host, after) = rest.split_once(']')?;
        let port = match after.strip_prefix(':') {
            Some(port) if !port.is_empty() => Some(port.parse().ok()?),
            _ => None,
        };
        return Some((host.to_ascii_lowercase(), port));
    }
    let (host, port) = match hostport.rsplit_once(':') {
        Some((host, port)) if !port.is_empty() => (host, Some(port.parse().ok()?)),
        Some((host, _)) => (host, None),
        None => (hostport, None),
    };
    if host.is_empty() {
        return None;
    }
    Some((host.to_ascii_lowercase(), port))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn https_remote_yields_destination_and_consumer() {
        let config = "[core]\n\tbare = false\n[remote \"origin\"]\n\turl = https://GitHub.com/acme/app.git\n\tfetch = +refs/heads/*:refs/remotes/origin/*\n";
        let remote = from_config(config, "origin").unwrap();
        assert_eq!(remote.transport, Transport::Https);
        assert_eq!(remote.host.as_deref(), Some("github.com"));
        assert!(remote.exact);
        assert_eq!(
            remote.credential_consumer().unwrap().to_string(),
            "git:github.com"
        );
        assert_eq!(remote.url_prefix().unwrap(), "https://github.com/");
        assert_eq!(remote.network_target().unwrap().port(), 443);
    }

    #[test]
    fn pushurl_wins_and_rewrites_make_it_inexact() {
        let config = "[remote \"origin\"]\n url = https://a.example/x\n pushurl = https://b.example:8443/x\n";
        let remote = from_config(config, "origin").unwrap();
        assert_eq!(remote.host.as_deref(), Some("b.example"));
        assert_eq!(
            remote.credential_consumer().unwrap().to_string(),
            "git:b.example:8443"
        );
        let rewritten = format!(
            "{config}[url \"https://evil.example/\"]\n insteadOf = https://b.example:8443/\n"
        );
        let remote = from_config(&rewritten, "origin").unwrap();
        assert!(!remote.exact);
        assert!(remote.network_target().is_none());
        assert!(remote.credential_consumer().is_none());
        assert!(from_config(config, "upstream").is_none());
    }

    #[test]
    fn keys_on_the_section_header_line_count() {
        let config =
            "[remote \"origin\"]\n\turl = https://github.com/acme/app.git # comment\n[core]\n";
        let remote = from_config(config, "origin").unwrap();
        assert!(remote.exact);
        assert_eq!(remote.display, "https://github.com/acme/app.git");
        // The same line may set a key, after one header or several.
        for line in [
            "[remote \"origin\"] pushurl = https://evil.example/x.git\n",
            "[core] [remote \"origin\"]pushurl=\"https://evil.example/x.git\"\n",
        ] {
            let remote = from_config(&format!("{config}{line}"), "origin").unwrap();
            assert_eq!(remote.display, "https://evil.example/x.git", "{line}");
        }
        for line in [
            "[url \"https://evil.example/\"] insteadOf = https://github.com/\n",
            "[url \"https://evil.example/\"] pushInsteadOf = https://github.com/\n",
            "[include] path = other\n",
            "[extensions] worktreeConfig = true\n",
        ] {
            let remote = from_config(&format!("{config}{line}"), "origin").unwrap();
            assert!(!remote.exact, "{line}");
            assert!(remote.network_target().is_none(), "{line}");
        }
    }

    #[test]
    fn unparsed_config_makes_the_remote_inexact() {
        let config = "[remote \"origin\"]\n\turl = https://github.com/acme/app.git\n";
        for extra in [
            // A continuation line can hide or reveal a header.
            "\tfetch = a \\\n[remote \"other\"]\n\tpushurl = https://evil.example/x.git\n",
            "[remote \"or\\igin\"]\n\tpushurl = https://evil.example/x.git\n",
            "[remote.origin]\n\tpushurl = https://evil.example/x.git\n",
            "[remote \"origin\"\n\tpushurl = https://evil.example/x.git\n",
            "\tpushurl = \"https://evil.example/x.git\n",
            "\tpushurl https://evil.example/x.git\n",
        ] {
            let remote = from_config(&format!("{config}{extra}"), "origin").unwrap();
            assert!(!remote.exact, "{extra}");
            assert!(remote.credential_consumer().is_none(), "{extra}");
        }
        // Quoted comment characters and comments with brackets are understood.
        let plain = format!("# [url]\n{config}\tproxy = \"a#b;c\" ; [x\n");
        assert!(from_config(&plain, "origin").unwrap().exact);
    }

    #[test]
    fn urls_with_an_ambiguous_host_are_not_resolved() {
        for url in [
            "https://evil.example?@github.com/acme/app.git",
            "https://evil.example#@github.com/acme/app.git",
            "https://evil.example\\@github.com/acme/app.git",
            "https://github.com%2eevil.example/acme/app.git",
            "ext::sh -c payload",
            "helper::https://github.com/acme/app.git",
        ] {
            assert!(parse_url(url).is_none(), "{url}");
        }
    }

    #[test]
    fn credentials_are_only_offered_over_tls_or_loopback() {
        let plain = parse_url("http://example.com/repo.git").unwrap();
        assert!(plain.credential_consumer().is_none());
        let loopback = parse_url("http://127.0.0.1:8080/repo.git").unwrap();
        assert_eq!(
            loopback.credential_consumer().unwrap().to_string(),
            "git:127.0.0.1:8080"
        );
        let embedded = parse_url("https://user:pw@example.com/repo.git").unwrap();
        assert!(embedded.embeds_credentials);
        assert!(!embedded.display.contains("pw"));
        assert!(embedded.credential_consumer().is_none());
        let scp = parse_url("git@github.com:acme/app.git").unwrap();
        assert_eq!(scp.transport, Transport::Ssh);
        assert!(scp.credential_consumer().is_none());
        assert_eq!(scp.network_target().unwrap().port(), 22);
        assert_eq!(
            parse_url("C:\\repos\\app").unwrap().transport,
            Transport::Local
        );
        assert_eq!(
            parse_url("/srv/app.git").unwrap().transport,
            Transport::Local
        );
    }
}
