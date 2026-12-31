//! Resolve a git remote name to its push destination, so a `git.push` plan binds
//! where it uploads to, and policy and approvals see a destination instead of a name.
//!
//! Only the repository's own `.git/config` is read (through the confined root); no
//! process runs while planning. The broker and harness launchers run git with `HOME`
//! in a scratch directory, and the broker adds `GIT_CONFIG_NOSYSTEM=1` when it injects
//! a credential, so no other configuration can redirect the push. Configurations that
//! could still change where the push goes (`insteadOf`, `pushInsteadOf`, includes,
//! per-worktree configuration, several URLs, proxies and other `http.*` settings), and
//! files with anything this parser does not read exactly as git does (escapes, control
//! characters, continuation lines, malformed headers), are reported as inexact: the
//! destination counts as unknown and no credential is injected. Before pushing, git
//! itself is asked for the destination (see `confirm_destination`).

use std::{
    fs,
    io::{ErrorKind, Read},
    net::Ipv6Addr,
};

use aidex_core::WorkspacePath;
use aidex_policy::{NetworkTarget, classify_network};
use aidex_workspace::{Access, ConfinedRoot};
use serde::Serialize;

use crate::fs::sha256_hex;

/// Largest repository config read.
const MAX_CONFIG_BYTES: u64 = 1024 * 1024;

/// How a git remote is reached.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GitTransport {
    Https,
    Http,
    Ssh,
    Git,
    Local,
}

impl GitTransport {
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
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct GitRemote {
    pub name: String,
    /// The URL without credentials (an ssh user name is kept), for cards and audit.
    pub display: String,
    pub transport: GitTransport,
    /// Lowercase host for network transports.
    pub host: Option<String>,
    pub port: Option<u16>,
    /// The configured URL carries user info (possibly a credential).
    pub embeds_credentials: bool,
    /// `false` when other configuration could change where git actually pushes.
    pub exact: bool,
}

impl GitRemote {
    /// The push destination that git config `text` gives `remote`. `None` when it
    /// configures no such remote or its URL is not supported.
    pub fn from_config(text: &str, remote: &str) -> Option<Self> {
        from_config(text, remote)
    }

    fn effective_port(&self) -> u16 {
        self.port.unwrap_or_else(|| self.transport.default_port())
    }

    /// The classified destination, when the remote is exact and networked.
    pub fn network_target(&self) -> Option<NetworkTarget> {
        if !self.exact || self.transport == GitTransport::Local {
            return None;
        }
        classify_network(self.host.as_deref()?, self.effective_port()).ok()
    }

    /// The port when it is not the transport's default.
    pub fn explicit_port(&self) -> Option<u16> {
        self.port
            .filter(|port| *port != self.transport.default_port())
    }

    /// `scheme://host[:port]/`, the prefix every URL on this remote's host starts with.
    pub fn url_prefix(&self) -> Option<String> {
        let host = self.host.as_deref()?;
        let host = if host.contains(':') {
            format!("[{host}]")
        } else {
            host.to_owned()
        };
        let port = self
            .explicit_port()
            .map(|port| format!(":{port}"))
            .unwrap_or_default();
        Some(format!("{}://{host}{port}/", self.transport.scheme()))
    }
}

/// Where a planned push uploads to. Part of the plan's facts, so the fingerprint an
/// approval binds covers it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PushDestination {
    /// The remote name the call gave.
    pub remote: String,
    /// What the repository configures for it; `None` when the destination is unknown
    /// (no such remote, an unreadable configuration, or an unsupported URL).
    pub resolved: Option<GitRemote>,
    /// SHA-256 of `.git/config` when the destination is unknown or inexact, so that
    /// any change to the configuration still changes the plan.
    pub config_sha256: Option<String>,
    /// Configuration that this plan cannot bind may decide the destination: an include,
    /// per-worktree configuration, `.git/commondir`, a remote without a URL in
    /// `.git/config` (git then reads `.git/remotes`), or a `.git/config` that is missing
    /// (a linked worktree) or not understood. The push then runs only if git itself
    /// resolves exactly [`resolved`](Self::resolved).
    pub external: bool,
}

impl PushDestination {
    /// The destination is known and no other configuration can change it.
    pub fn is_exact(&self) -> bool {
        self.resolved.as_ref().is_some_and(|remote| remote.exact)
    }
}

/// Which of a remote's URLs a call uses.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Direction {
    Fetch,
    Push,
}

/// The push destination of `remote` as the workspace repository configures it now.
pub(crate) fn push_destination(root: &ConfinedRoot, remote: &str) -> PushDestination {
    destination(root, remote, Direction::Push)
}

/// The remotes `.git/config` names, in its order.
pub(crate) fn remote_names(root: &ConfinedRoot) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for variable in own_config(root).variables {
        if let ("remote", Some(name)) = (variable.section.as_str(), variable.subsection)
            && !names.contains(&name)
        {
            names.push(name);
        }
    }
    names
}

/// The hooks directory `.git/config` sets.
pub(crate) fn hooks_path(root: &ConfinedRoot) -> Option<String> {
    own_config(root)
        .variables
        .into_iter()
        .rfind(|variable| variable.section == "core" && variable.key == "hookspath")
        .map(|variable| variable.value)
}

fn own_config(root: &ConfinedRoot) -> Config {
    read_config(root).map_or_else(Config::default, |bytes| {
        parse_config(&String::from_utf8_lossy(&bytes))
    })
}

/// Where a push to or a fetch from `remote` goes, as the workspace repository configures
/// it now.
pub(crate) fn destination(
    root: &ConfinedRoot,
    remote: &str,
    direction: Direction,
) -> PushDestination {
    let bytes = read_config(root);
    let config = bytes
        .as_deref()
        .map(|bytes| parse_config(&String::from_utf8_lossy(bytes)));
    // Git reads the configuration of the directory this file names instead.
    let redirected = has_common_dir(root);
    let external = redirected
        || config.as_ref().is_none_or(|config| {
            config.uncertain
                || config.variables.iter().any(includes)
                || config.values(remote, "url").is_empty()
        });
    let resolved = config
        .filter(|_| !redirected)
        .and_then(|config| resolve(&config, remote, direction));
    let exact = resolved.as_ref().is_some_and(|remote| remote.exact);
    PushDestination {
        remote: remote.to_owned(),
        resolved,
        config_sha256: bytes.filter(|_| !exact).map(|bytes| sha256_hex(&bytes)),
        external,
    }
}

/// Whether `.git/commondir` exists (or that cannot be ruled out).
fn has_common_dir(root: &ConfinedRoot) -> bool {
    !fs::symlink_metadata(root.root().join(".git/commondir"))
        .is_err_and(|error| error.kind() == ErrorKind::NotFound)
}

/// The workspace repository's `.git/config`, or `None` when it cannot be read.
fn read_config(root: &ConfinedRoot) -> Option<Vec<u8>> {
    let path = WorkspacePath::new(".git/config").ok()?;
    let absolute = root.resolve(&path, Access::Read).ok()?;
    let metadata = fs::symlink_metadata(&absolute).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_CONFIG_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(&absolute)
        .ok()?
        .take(MAX_CONFIG_BYTES)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(bytes)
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
    /// Something was not parsed the way git may read it (an unterminated header, an
    /// escape, a continuation line, a control character: git ends a value at a NUL), so
    /// the variables cannot be relied on.
    uncertain: bool,
}

impl Config {
    /// The values of `remote.<remote>.<key>`.
    fn values(&self, remote: &str, key: &str) -> Vec<&str> {
        self.variables
            .iter()
            .filter(|variable| {
                variable.section == "remote"
                    && variable.subsection.as_deref() == Some(remote)
                    && variable.key == key
            })
            .map(|variable| variable.value.as_str())
            .collect()
    }
}

/// Parse git config `text`. Like git, a header may be followed by a variable (or
/// another header) on the same line.
fn parse_config(text: &str) -> Config {
    let mut config = Config {
        uncertain: text.contains(|ch: char| {
            ch == char::REPLACEMENT_CHARACTER || (ch.is_control() && !"\t\r\n".contains(ch))
        }),
        ..Config::default()
    };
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
            '\\' => match chars.next() {
                Some(escaped @ ('\\' | '"')) => value.push(escaped),
                // Control characters, and a trailing backslash that continues the line.
                other => {
                    *uncertain = true;
                    value.extend(other);
                }
            },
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

/// Whether `variable` adds configuration from outside `.git/config`.
fn includes(variable: &Variable) -> bool {
    match variable.section.as_str() {
        "include" | "includeif" => true,
        "extensions" => variable.key == "worktreeconfig",
        _ => false,
    }
}

/// `http.*` settings that only tune the transfer. Any other one can send the push (and
/// an injected credential) elsewhere or stop authenticating the server: `proxy`,
/// `sslVerify`, `sslCAInfo`, `curloptResolve`, `extraHeader`, `followRedirects`, ...
const HTTP_TUNING: [&str; 12] = [
    "keepalivecount",
    "keepaliveidle",
    "keepaliveinterval",
    "lowspeedlimit",
    "lowspeedtime",
    "maxrequests",
    "maxretries",
    "maxretrytime",
    "minsessions",
    "postbuffer",
    "retryafter",
    "version",
];

/// Whether `variable` lets something other than the remote's own URLs decide where a push
/// goes: URL rewrites, proxies, server authentication, how the port is passed to ssh, or
/// configuration elsewhere. Any remote's proxy counts: git also looks remotes up by URL.
fn redirects(variable: &Variable) -> bool {
    let key = variable.key.as_str();
    match variable.section.as_str() {
        "url" => matches!(key, "insteadof" | "pushinsteadof"),
        section => is_route(section, key) || includes(variable),
    }
}

/// Whether `<section>.[<subsection>.]<key>` (lowercase) can send a push elsewhere without
/// changing its URL.
fn is_route(section: &str, key: &str) -> bool {
    match section {
        "http" => !HTTP_TUNING.contains(&key),
        "remote" => key.starts_with("proxy"),
        "ssh" => key == "variant",
        _ => false,
    }
}

/// [`is_route`] for a full key as git prints it.
pub(crate) fn reroutes(key: &str) -> bool {
    let section = key.split('.').next().unwrap_or_default();
    let name = key.rsplit('.').next().unwrap_or_default();
    is_route(section, name)
}

/// See [`GitRemote::from_config`].
fn from_config(text: &str, remote: &str) -> Option<GitRemote> {
    resolve(&parse_config(text), remote, Direction::Push)
}

fn resolve(config: &Config, remote: &str, direction: Direction) -> Option<GitRemote> {
    let mut chosen = match direction {
        Direction::Push => config.values(remote, "pushurl"),
        Direction::Fetch => Vec::new(),
    };
    if chosen.is_empty() {
        chosen = config.values(remote, "url");
    }
    let mut parsed = parse_url(chosen.first()?)?;
    parsed.name = remote.to_owned();
    parsed.exact &=
        chosen.len() == 1 && !config.uncertain && !config.variables.iter().any(redirects);
    Some(parsed)
}

/// Whether `url`, as git itself resolved `planned`'s remote, is the planned destination.
pub(crate) fn is_destination(url: &str, planned: &GitRemote) -> bool {
    parse_url(url).is_some_and(|found| {
        found
            == GitRemote {
                name: String::new(),
                exact: found.exact,
                ..planned.clone()
            }
    })
}

/// A URL git resolved, without credentials.
pub(crate) fn display_url(url: &str) -> String {
    parse_url(url).map_or_else(
        || "a URL AiDEX does not support".to_owned(),
        |remote| remote.display,
    )
}

/// Parse a git URL (`scheme://[user@]host[:port]/path`, scp-like `user@host:path`,
/// or a local path).
fn parse_url(url: &str) -> Option<GitRemote> {
    // Git uses the URL as it is, so what surrounding whitespace or a control character
    // (git ends the string at a NUL) makes of it must not be guessed.
    if url.is_empty() || url.trim() != url || url.contains(char::is_control) {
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
            "https" => GitTransport::Https,
            "http" => GitTransport::Http,
            "ssh" | "git+ssh" | "ssh+git" => GitTransport::Ssh,
            "git" => GitTransport::Git,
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
        // An ssh user name decides which account (and home directory) is used.
        let user = match userinfo {
            Some(userinfo) if transport == GitTransport::Ssh => {
                format!("{}@", userinfo.split(':').next().unwrap_or_default())
            }
            _ => String::new(),
        };
        let display = format!(
            "{}://{user}{}{}/{path}",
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
                && matches!(transport, GitTransport::Https | GitTransport::Http),
            exact: true,
        });
    }
    // scp-like syntax: `[user@]host:path`, with no `/` before the colon and not a
    // Windows drive letter.
    if let Some((before, path)) = url.split_once(':')
        && !has_drive_prefix(url)
        && !before.contains(['/', '\\'])
    {
        let (user, host) = before
            .rsplit_once('@')
            .map_or(("", before), |(user, _)| before.split_at(user.len() + 1));
        let scp = |host: String, shown: &str, path: &str| GitRemote {
            name: String::new(),
            display: format!("{user}{shown}:{path}"),
            transport: GitTransport::Ssh,
            host: Some(host),
            port: None,
            embeds_credentials: false,
            exact: true,
        };
        if before.contains('[') {
            // An IPv6 host is bracketed, so its own colons do not end it. Git also reads
            // a user and a port inside the brackets; that form is not supported.
            if !host.starts_with('[') || user.contains('[') {
                return None;
            }
            let (host, path) = url[user.len() + 1..].split_once("]:")?;
            let host = host.parse::<Ipv6Addr>().ok()?.to_string();
            let shown = format!("[{host}]");
            return Some(scp(host, &shown, path));
        }
        if host.is_empty() {
            return None;
        }
        let host = host.to_ascii_lowercase();
        return Some(scp(host.clone(), &host, path));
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
        transport: GitTransport::Local,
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
    fn https_remote_yields_a_destination() {
        let config = "[core]\n\tbare = false\n[remote \"origin\"]\n\turl = https://GitHub.com/acme/app.git\n\tfetch = +refs/heads/*:refs/remotes/origin/*\n";
        let remote = from_config(config, "origin").unwrap();
        assert_eq!(remote.transport, GitTransport::Https);
        assert_eq!(remote.host.as_deref(), Some("github.com"));
        assert!(remote.exact);
        assert_eq!(remote.url_prefix().unwrap(), "https://github.com/");
        assert_eq!(remote.network_target().unwrap().port(), 443);
    }

    #[test]
    fn pushurl_wins_and_rewrites_make_it_inexact() {
        let config = "[remote \"origin\"]\n url = https://a.example/x\n pushurl = https://b.example:8443/x\n";
        let remote = from_config(config, "origin").unwrap();
        assert_eq!(remote.host.as_deref(), Some("b.example"));
        assert_eq!(remote.explicit_port(), Some(8443));
        let rewritten = format!(
            "{config}[url \"https://evil.example/\"]\n insteadOf = https://b.example:8443/\n"
        );
        let remote = from_config(&rewritten, "origin").unwrap();
        assert!(!remote.exact);
        assert!(remote.network_target().is_none());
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
            "[core]\n\tx = a\0b\n",
            "[core]\n\tx = a\u{1b}b\n",
            "[co\0re]\n",
            "[core]\n\tx = a\u{fffd}b\n",
        ] {
            let remote = from_config(&format!("{config}{extra}"), "origin").unwrap();
            assert!(!remote.exact, "{extra}");
        }
        // How git writes a Windows path is understood.
        let share = from_config(
            "[remote \"origin\"]\n\turl = \\\\\\\\srv\\\\app\n",
            "origin",
        );
        let share = share.unwrap();
        assert_eq!(
            (share.display.as_str(), share.exact),
            ("\\\\srv\\app", true)
        );
        // Quoted comment characters and comments with brackets are understood.
        let plain = format!("# [url]\n{config}\ttagOpt = \"a#b;c\" ; [x\n");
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
            "https://127.0.0.1:1\0@github.com/acme/app.git",
            "https://github.com/acme/app.git\r",
            "https://github.com/acme\u{7f}/app.git",
            "/srv/a\0b",
            " https://github.com/acme/app.git",
            "[git@example.com:2222]:acme/app.git",
            "git@[example.com:2222]:acme/app.git",
            "git@[2001:db8::1]2222:acme/app.git",
            "git@[2001:db8::1",
        ] {
            assert!(parse_url(url).is_none(), "{url}");
        }
    }

    #[test]
    fn http_settings_that_reroute_a_push_make_the_remote_inexact() {
        let config = "[remote \"origin\"]\n\turl = https://github.com/acme/app.git\n";
        for extra in [
            "[http]\n\tproxy = http://127.0.0.1:1\n",
            "[http \"https://github.com/\"] proxy = http://127.0.0.1:1\n",
            "[HTTP]\n\tsslVerify = false\n",
            "[http]\n\tsslCAInfo = ca.pem\n",
            "[http]\n\tsslCAPath = ca\n",
            "[http]\n\tcurloptResolve = github.com:443:127.0.0.1\n",
            "[http]\n\textraHeader = Host: evil.example\n",
            "[http]\n\tfollowRedirects = true\n",
            "\tproxy = http://127.0.0.1:1\n",
            // Git also looks up remotes by URL, so any remote's proxy may apply.
            "[remote \"https://github.com/acme/app.git/\"]\n\tproxy = http://127.0.0.1:1\n",
            "[ssh] variant = plink\n",
        ] {
            let remote = from_config(&format!("{config}{extra}"), "origin").unwrap();
            assert!(!remote.exact, "{extra}");
        }
        // Tuning the transfer, and another remote's URL, change nothing.
        for extra in [
            "[http]\n\tpostBuffer = 1048576\n\tversion = HTTP/1.1\n",
            "[remote \"other\"]\n\turl = https://evil.example/app.git\n",
        ] {
            let remote = from_config(&format!("{config}{extra}"), "origin").unwrap();
            assert!(remote.exact, "{extra}");
        }
    }

    #[test]
    fn urls_are_classified_without_their_credentials() {
        let embedded = parse_url("https://user:pw@example.com/repo.git").unwrap();
        assert!(embedded.embeds_credentials);
        assert!(!embedded.display.contains("pw"));
        let scp = parse_url("git@github.com:acme/app.git").unwrap();
        assert_eq!(scp.transport, GitTransport::Ssh);
        assert_eq!(scp.network_target().unwrap().port(), 22);
        // Another account on the same host is another destination.
        assert_eq!(scp.display, "git@github.com:acme/app.git");
        for (url, display) in [
            (
                "git@[2001:DB8::1]:acme/app.git",
                "git@[2001:db8::1]:acme/app.git",
            ),
            ("[2001:db8::1]:acme/app.git", "[2001:db8::1]:acme/app.git"),
        ] {
            let ipv6 = parse_url(url).unwrap();
            assert_eq!(ipv6.transport, GitTransport::Ssh);
            assert_eq!(ipv6.host.as_deref(), Some("2001:db8::1"));
            assert_eq!(ipv6.display, display);
            let target = ipv6.network_target().unwrap();
            assert_eq!((target.host(), target.port()), ("2001:db8::1", 22));
        }
        let ssh = parse_url("ssh://git:pw@github.com/acme/app.git").unwrap();
        assert_eq!(ssh.display, "ssh://git@github.com/acme/app.git");
        assert_eq!(
            parse_url("C:\\repos\\app").unwrap().transport,
            GitTransport::Local
        );
        assert_eq!(
            parse_url("/srv/app.git").unwrap().transport,
            GitTransport::Local
        );
    }
}
