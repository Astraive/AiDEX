//! Which stored credential a push destination may use.

use aidex_policy::NetworkKind;
use aidex_tools::{GitRemote, GitTransport};
use aidex_vault::ConsumerScope;

/// The vault consumer a stored HTTP credential must allow (`git:<host[:port]>`).
/// Only HTTPS remotes qualify, plus plain HTTP to a loopback address (local test
/// servers); credentials are never sent in clear text over a network, and never to a
/// destination other configuration could change.
pub(crate) fn credential_consumer(remote: &GitRemote) -> Option<ConsumerScope> {
    if !remote.exact || remote.embeds_credentials {
        return None;
    }
    let eligible = match remote.transport {
        GitTransport::Https => true,
        GitTransport::Http => remote
            .network_target()
            .is_some_and(|target| target.kind() == NetworkKind::Loopback),
        _ => false,
    };
    if !eligible {
        return None;
    }
    let host = remote.host.as_deref()?;
    let target = match remote.explicit_port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_owned(),
    };
    ConsumerScope::git(target).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn consumer(config: &str) -> Option<String> {
        let remote = GitRemote::from_config(config, "origin").unwrap();
        credential_consumer(&remote).map(|consumer| consumer.to_string())
    }

    fn consumer_of(url: &str) -> Option<String> {
        consumer(&format!("[remote \"origin\"]\n\turl = {url}\n"))
    }

    #[test]
    fn credentials_are_only_offered_over_tls_or_loopback() {
        for (url, expected) in [
            ("https://GitHub.com/acme/app.git", Some("git:github.com")),
            ("https://b.example:8443/x", Some("git:b.example:8443")),
            ("http://example.com/repo.git", None),
            ("http://127.0.0.1:8080/repo.git", Some("git:127.0.0.1:8080")),
            ("https://user:pw@example.com/repo.git", None),
            ("git@github.com:acme/app.git", None),
        ] {
            assert_eq!(consumer_of(url).as_deref(), expected, "{url}");
        }
    }

    #[test]
    fn redirected_or_unparsed_remotes_get_no_credential() {
        let config = "[remote \"origin\"]\n\turl = https://github.com/acme/app.git\n";
        assert!(consumer(config).is_some());
        for extra in [
            "[url \"https://evil.example/\"]\n insteadOf = https://github.com/\n",
            "[url \"https://evil.example/\"] insteadOf = https://github.com/\n",
            "\tfetch = a \\\n[remote \"other\"]\n",
        ] {
            assert_eq!(consumer(&format!("{config}{extra}")), None, "{extra}");
        }
    }
}
