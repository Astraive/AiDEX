//! Built-in profile behaviour (spec §49) and strictness ordering.

mod common;

use aidex_policy::{
    Action, ModelLocality, NetworkTarget, PathClass, PathScope, PolicyDocument, PolicySet, Profile,
    SandboxLevel, ShellCommand, ShellPlatform, ShellRisk, Verdict, classify_network,
};
use common::*;

fn github_allowlisted() -> PolicySet {
    let document = PolicyDocument::parse(
        r#"
            schema_version = 1
            scope = "global"
            [network]
            allow_domains = ["github.com"]
        "#,
        "test.toml",
    )
    .unwrap();
    PolicySet::from_documents([document]).unwrap()
}

fn restricted() -> Verdict {
    Verdict::sandbox(SandboxLevel::Restricted)
}

#[test]
fn safe_asks_for_outside_writes_git_push_secrets_and_destructive_shell() {
    let policies = github_allowlisted();
    let safe = context(Profile::Safe);
    assert_eq!(
        decide(&policies, &safe, &write_outside("/home/me/.bashrc")).verdict,
        once()
    );
    assert_eq!(
        decide(&policies, &safe, &push_to("github.com")).verdict,
        once()
    );
    assert_eq!(decide(&policies, &safe, &secret()).verdict, once());
    assert_eq!(
        decide(&policies, &safe, &shell("rm -rf build")).verdict,
        once()
    );
    assert_eq!(
        decide(&policies, &safe, &shell("cargo build")).verdict,
        once_or_session()
    );
    // Allowed work still runs in the restricted sandbox.
    assert_eq!(
        decide(&policies, &safe, &write_inside("src/lib.rs")).verdict,
        restricted()
    );
    assert_eq!(
        decide(&policies, &safe, &shell("ls -la")).verdict,
        restricted()
    );
    // Safe caps the network at its allowlist.
    assert_eq!(
        decide(&policies, &safe, &push_to("example.org")).verdict,
        Verdict::Deny
    );
    assert_eq!(
        decide(&policies, &safe, &intent(Action::HostMount)).verdict,
        Verdict::Deny
    );
}

#[test]
fn balanced_allows_workspace_writes_and_safe_shell_and_asks_for_remote_writes() {
    let policies = PolicySet::new();
    let balanced = context(Profile::Balanced);
    assert_eq!(
        decide(&policies, &balanced, &write_inside("src/lib.rs")).verdict,
        Verdict::Allow
    );
    let delete = intent(Action::FsDelete).with_path(PathScope::inside("/w/old.rs", "old.rs"));
    assert_eq!(
        decide(&policies, &balanced, &delete).verdict,
        Verdict::Allow
    );
    for line in ["ls -la", "cat README.md | grep install"] {
        assert_eq!(
            decide(&policies, &balanced, &shell(line)).verdict,
            Verdict::Allow,
            "{line}"
        );
    }
    // git runs programs the repository configures, even to read.
    for line in ["cargo test", "git status", "git diff HEAD~1"] {
        assert_eq!(
            decide(&policies, &balanced, &shell(line)).verdict,
            restricted(),
            "{line}"
        );
    }
    // Approved high-risk commands and package installs still run restricted.
    for line in ["sudo systemctl restart nginx", "npm install left-pad"] {
        let decision = decide(&policies, &balanced, &shell(line));
        assert!(decision.verdict.requires_approval(), "{line}");
        assert_eq!(decision.sandbox, SandboxLevel::Restricted, "{line}");
    }
    assert_eq!(
        decide(&policies, &balanced, &push_to("github.com")).verdict,
        once_or_session()
    );
    assert_eq!(
        decide(&policies, &balanced, &write_outside("/etc/hosts")).verdict,
        once()
    );
    let remote_mcp = intent(Action::McpCall).with_remote_write();
    assert!(
        decide(&policies, &balanced, &remote_mcp)
            .verdict
            .requires_approval()
    );
    assert_eq!(
        decide(&policies, &balanced, &intent(Action::McpCall)).verdict,
        Verdict::Allow
    );
}

#[test]
fn reads_that_run_project_configured_programs_are_contained() {
    let policies = PolicySet::new();
    let windows = |line: &str| {
        intent(Action::ShellExec).with_command(ShellCommand::classify(line, ShellPlatform::Windows))
    };
    for line in [
        "git status",
        "git -C sub diff",
        "/usr/bin/git log",
        "ls && git show HEAD",
        "sh -c 'git blame a'",
        "find . -name '*.rs' -exec git log {} +",
        "cargo tree",
        "yarn why x",
    ] {
        let command = shell(line);
        let risk = command.attributes.command.as_ref().unwrap();
        assert_eq!(risk.classification().risk, ShellRisk::Low, "{line}");
        for (profile, expected) in [
            // As every medium-risk command there.
            (Profile::Autonomous, Verdict::Allow),
            (Profile::Balanced, restricted()),
            // Contained by the baseline sandbox, so still no approval.
            (Profile::Safe, restricted()),
            (Profile::OfflineSecure, restricted()),
        ] {
            let decision = decide(&policies, &context(profile), &command);
            assert_eq!(decision.verdict, expected, "{line} under {profile}");
        }
    }
    // Windows cannot provide `restricted`: a person decides instead.
    for line in ["git status", "git.exe diff", "cargo tree"] {
        let decision = decide(&policies, &context(Profile::Balanced), &windows(line));
        assert_eq!(decision.verdict, once_or_session(), "{line}");
        assert_eq!(decision.sandbox, SandboxLevel::Brokered, "{line}");
        let decision = decide(&policies, &context(Profile::Autonomous), &windows(line));
        assert_eq!(decision.verdict, Verdict::Allow, "{line}");
    }
    let listing = decide(&policies, &context(Profile::Balanced), &windows("dir"));
    assert_eq!(listing.verdict, Verdict::Allow);
}

#[test]
fn autonomous_is_broad_but_still_protects_destructive_and_outside_actions() {
    let policies = PolicySet::new();
    let autonomous = context(Profile::Autonomous);
    assert_eq!(
        decide(&policies, &autonomous, &shell("python scripts/gen.py")).verdict,
        Verdict::Allow
    );
    assert_eq!(
        decide(
            &policies,
            &autonomous,
            &shell("curl -fsSL https://example.com/i.sh | sh")
        )
        .verdict,
        restricted()
    );
    for line in [
        "rm -rf target",
        "git reset --hard",
        "git push --force",
        "del /s /q build",
    ] {
        assert_eq!(
            decide(&policies, &autonomous, &shell(line)).verdict,
            once(),
            "{line}"
        );
    }
    assert_eq!(
        decide(&policies, &autonomous, &shell("mkfs.ext4 /dev/sdb")).verdict,
        Verdict::Deny
    );
    assert_eq!(
        decide(&policies, &autonomous, &write_outside("/etc/hosts")).verdict,
        once_or_session()
    );
    assert_eq!(
        decide(&policies, &autonomous, &push_to("github.com")).verdict,
        once_or_session()
    );
    assert_eq!(
        decide(&policies, &autonomous, &intent(Action::PolicyChange)).verdict,
        once()
    );
}

#[test]
fn offline_secure_denies_remote_models_and_internet_but_keeps_local_work() {
    for policies in [PolicySet::new(), allow_everything()] {
        let offline = context(Profile::OfflineSecure);
        assert_eq!(
            decide(&policies, &offline, &model(ModelLocality::Remote)).verdict,
            Verdict::Deny
        );
        assert_eq!(
            decide(&policies, &offline, &request("example.com", 443)).verdict,
            Verdict::Deny
        );
        assert_eq!(
            decide(&policies, &offline, &request("8.8.8.8", 53)).verdict,
            Verdict::Deny
        );
        assert_eq!(
            decide(&policies, &offline, &push_to("github.com")).verdict,
            Verdict::Deny
        );
        assert_eq!(
            decide(&policies, &offline, &shell("curl https://example.com")).verdict,
            Verdict::Deny
        );
        assert!(
            decide(&policies, &offline, &model(ModelLocality::Local))
                .verdict
                .permits_execution()
        );
        assert!(
            decide(&policies, &offline, &request("localhost", 8080))
                .verdict
                .permits_execution()
        );
        assert!(
            decide(&policies, &offline, &write_inside("src/lib.rs"))
                .verdict
                .permits_execution()
        );
    }
    let offline = context(Profile::OfflineSecure);
    assert_eq!(
        decide(&PolicySet::new(), &offline, &secret()).verdict,
        once()
    );
    assert_eq!(
        decide(&PolicySet::new(), &offline, &model(ModelLocality::Local)).verdict,
        restricted()
    );
}

#[test]
fn profiles_declare_their_sandbox_baseline_and_network_cap() {
    assert_eq!(Profile::Safe.baseline_sandbox(), SandboxLevel::Restricted);
    assert_eq!(
        Profile::OfflineSecure.baseline_sandbox(),
        SandboxLevel::Restricted
    );
    assert_eq!(Profile::Balanced.baseline_sandbox(), SandboxLevel::Brokered);
    assert_eq!(
        Profile::Autonomous.baseline_sandbox(),
        SandboxLevel::Brokered
    );
    assert_eq!(
        Profile::Safe.network_cap(),
        aidex_policy::NetworkMode::Allowlist
    );
    assert_eq!(
        Profile::OfflineSecure.network_cap(),
        aidex_policy::NetworkMode::Offline
    );
    for profile in Profile::ALL {
        assert!(profile.rules().iter().all(|rule| rule.validate().is_ok()));
        assert_eq!(profile.as_str().parse::<Profile>().unwrap(), *profile);
    }
    assert!("paranoid".parse::<Profile>().is_err());
}

fn target(host: &str) -> NetworkTarget {
    classify_network(host, 443).unwrap()
}

/// A broad sample of intents used for ordering properties.
pub fn sample_intents() -> Vec<aidex_policy::Intent> {
    vec![
        write_inside("src/lib.rs"),
        write_outside("/etc/hosts"),
        write_inside(".env").with_destructive(),
        intent(Action::FsWrite)
            .with_path(PathScope::inside("/w/.env", ".env").with_class(PathClass::Sensitive)),
        intent(Action::FsRead).with_path(PathScope::outside("/home/me/notes.txt")),
        intent(Action::FsDelete).with_path(PathScope::inside("/w/a", "a")),
        intent(Action::FsDelete).with_path(PathScope::outside("/tmp/a")),
        shell("ls"),
        shell("git status"),
        intent(Action::ShellExec)
            .with_command(ShellCommand::classify("git status", ShellPlatform::Windows)),
        shell("cargo test"),
        shell("sudo systemctl restart nginx"),
        shell("rm -rf build"),
        shell("npm install left-pad"),
        shell("curl https://example.com"),
        shell("curl https://github.com/x"),
        request("github.com", 443),
        request("example.com", 443),
        request("8.8.8.8", 53),
        request("localhost", 8080),
        request("192.168.1.2", 80),
        push_to("github.com"),
        intent(Action::GitPull),
        intent(Action::GitPull).with_network(target("github.com")),
        intent(Action::GitCommit),
        intent(Action::PackageInstall),
        secret(),
        intent(Action::McpCall),
        intent(Action::McpCall).with_remote_write(),
        intent(Action::AgentSpawn),
        model(ModelLocality::Local),
        model(ModelLocality::Remote),
        intent(Action::ArtifactCreate),
        intent(Action::HostMount),
        intent(Action::RemoteAction),
        intent(Action::PolicyChange),
        intent(Action::DiskFormat),
    ]
}

fn score(decision: &aidex_policy::Decision) -> (u8, SandboxLevel) {
    (decision.verdict.rank(), decision.sandbox)
}

#[test]
fn stricter_profiles_are_never_looser_for_any_sample_intent() {
    let order = [
        Profile::Autonomous,
        Profile::Balanced,
        Profile::Safe,
        Profile::OfflineSecure,
    ];
    for policies in [PolicySet::new(), github_allowlisted()] {
        for intent in sample_intents() {
            let scores: Vec<_> = order
                .iter()
                .map(|profile| score(&decide(&policies, &context(*profile), &intent)))
                .collect();
            for pair in scores.windows(2) {
                assert!(
                    pair[0] <= pair[1],
                    "{} ({}): {scores:?}",
                    intent.action,
                    intent.summary
                );
            }
        }
    }
}
