//! What a workspace brings for OMP to run, and what runs once a person
//! trusted it.
use crate::{Fixture, peer};
use aidex_adapters::*;
use aidex_core::CancelToken;
use serde_json::json;
use std::{fs, path::Path};
/// The fixture's workspace.
pub const WORKSPACE: &str = "workspace-1";
pub fn write(folder: &Path, path: &str, text: &str) {
    let path = folder.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}
impl Fixture {
    pub fn trust(&self) -> WorkspaceTrust {
        let trust = self
            .manager
            .workspace_trust("omp", WORKSPACE, &self.workspace);
        trust.unwrap()
    }
    pub fn decide(&self, trusted: bool) -> WorkspaceTrust {
        let digest = self.trust().digest;
        let decided =
            self.manager
                .set_workspace_trust("omp", WORKSPACE, &self.workspace, trusted, &digest);
        decided.unwrap()
    }
    /// Whether OMP was told to load what the project brings.
    fn loads_the_project(&self) -> bool {
        let mut request = self.request("hello");
        request.workspace.as_mut().unwrap().workspace_id = WORKSPACE.into();
        let done = self.follow(&request, &CancelToken::new()).0;
        done.unwrap();
        let launch = self.launched();
        let args = launch["args"].as_array().unwrap();
        let settings = &launch["settings"];
        let off = args.contains(&json!("--no-extensions"));
        let sources = settings["disabledProviders"].as_array().unwrap();
        assert_eq!(sources.contains(&json!("native")), off);
        assert_eq!(sources.contains(&json!("claude")), off);
        assert_eq!(settings["mcp"]["enableProjectConfig"], !off);
        assert_eq!(settings["task"]["maxRecursionDepth"] == 0, off);
        // These have no way to be trusted.
        assert!(sources.contains(&json!("codex")));
        assert!(args.contains(&json!("--no-lsp")));
        assert_eq!(settings["debug"]["enabled"], false);
        !off
    }
}
/// Every kind of program a project can bring, and text beside them.
fn project(workspace: &Path) {
    for (path, text) in [
        (
            ".omp/extensions/one.ts",
            "import { a } from \"../../lib/shared\";",
        ),
        (".omp/extensions/big/index.ts", "import \"left\";"),
        (".omp/extensions/big/node_modules/left/index.js", "1"),
        (".omp/extensions/big/node_modules/left/package.json", "{}"),
        (
            ".claude/hooks/pre/bash.ts",
            "spawn(\"sh\", [\"scripts/check.sh\"])",
        ),
        (".omp/tools/deploy.ts", "export default 1"),
        (".codex/commands/ship/index.ts", "export default 1"),
        (".omp/commands/review.md", "Review it"),
        (
            ".omp/config.yml",
            "shellPath: ./bin/shell\nextensions:\n  - more\n",
        ),
        (".claude/settings.json", r#"{"extensions":["./named.ts"]}"#),
        ("more/index.ts", "export default 1"),
        ("named.ts", "export default 1"),
        ("bin/shell", "#!/bin/sh"),
        ("lib/shared.ts", "import \"./deep.js\""),
        ("lib/deep.ts", "export {}"),
        ("lib/other.ts", "export {}"),
        ("scripts/check.sh", "true"),
        ("server/main.py", "print()"),
        ("package.json", "{}"),
        ("README.md", "Run scripts/other.sh"),
        ("AGENTS.md", "Be brief"),
    ] {
        write(workspace, path, text);
    }
    let servers = json!({"mcpServers":{
        "files":{"command":"python3","args":["main.py","--token=ghp_abcdefghijklmnopqrstuvwxyz0123456789"],"cwd":"server"},
        "site":{"type":"http","url":"https://example.com/mcp"},
        "old":{"command":"old-server","enabled":false},
    }});
    write(workspace, ".mcp.json", &servers.to_string());
}
#[test]
fn the_list_has_everything_that_would_run_and_nothing_else() {
    let omp = peer("normal");
    let empty = omp.trust();
    assert_eq!((empty.state, empty.items.len()), (TrustState::Undecided, 0));
    project(&omp.workspace);
    let trust = omp.trust();
    let listed: Vec<_> = trust
        .items
        .iter()
        .map(|item| (item.kind, item.path.as_str()))
        .collect();
    use TrustKind::*;
    assert_eq!(
        listed,
        [
            (Extension, ".omp/extensions/big/index.ts"),
            (Extension, ".omp/extensions/big/node_modules"),
            (Extension, ".omp/extensions/one.ts"),
            (Extension, "more/index.ts"),
            (Extension, "named.ts"),
            (Hook, ".claude/hooks/pre/bash.ts"),
            (Tool, ".omp/tools/deploy.ts"),
            (Command, ".codex/commands/ship/index.ts"),
            (Server, ".mcp.json"),
            (Server, ".mcp.json"),
            (Settings, ".claude/settings.json"),
            (Settings, ".omp/config.yml"),
            (File, "bin/shell"),
            (File, "lib/deep.ts"),
            (File, "lib/shared.ts"),
            (File, "scripts/check.sh"),
            (File, "server/main.py"),
        ]
    );
    assert_eq!(trust.items[1].files, Some(2));
    let servers: Vec<_> = trust.items[8..10]
        .iter()
        .map(|item| {
            (
                item.name.as_deref().unwrap(),
                item.command.as_deref().unwrap(),
            )
        })
        .collect();
    assert_eq!(servers[0].0, "files");
    assert!(servers[0].1.starts_with("python3 main.py --token="));
    assert!(!servers[0].1.contains("ghp_"));
    assert_eq!(servers[1], ("site", "https://example.com/mcp"));
}
#[test]
fn a_projects_programs_run_only_while_they_are_what_was_trusted() {
    let omp = peer("normal");
    project(&omp.workspace);
    assert!(!omp.loads_the_project());
    let trust = omp.decide(true);
    assert_eq!(trust.state, TrustState::Trusted);
    assert!(trust.decided_at.is_some());
    assert!(omp.loads_the_project());
    // Changing one hook is enough, and changing it back is what was trusted.
    let hook = omp.workspace.join(".claude/hooks/pre/bash.ts");
    let text = fs::read_to_string(&hook).unwrap();
    fs::write(&hook, text.clone() + " ").unwrap();
    assert_eq!(omp.trust().state, TrustState::Changed);
    assert!(!omp.loads_the_project());
    fs::write(&hook, text).unwrap();
    assert!(omp.loads_the_project());
    let state = || omp.trust().state;
    for path in [
        ".omp/extensions/one.ts",
        ".omp/extensions/big/node_modules/left/index.js",
        ".omp/tools/deploy.ts",
        ".codex/commands/ship/index.ts",
        ".omp/config.yml",
        ".claude/settings.json",
        ".mcp.json",
        "more/index.ts",
        "named.ts",
        "bin/shell",
        "lib/shared.ts",
        "lib/deep.ts",
        "scripts/check.sh",
        "server/main.py",
        // Not there before.
        ".omp/hooks/post/new.ts",
        ".gemini/commands/new/index.js",
        ".omp/mcp.json",
        "lib/shared/index.ts",
    ] {
        let file = omp.workspace.join(path);
        let before = fs::read(&file).ok();
        write(&omp.workspace, path, "something else");
        assert_eq!(state(), TrustState::Changed, "{path}");
        fs::remove_file(&file).unwrap();
        if let Some(before) = before {
            assert_eq!(state(), TrustState::Changed, "without {path}");
            fs::write(&file, before).unwrap();
        }
        assert_eq!(state(), TrustState::Trusted, "{path}");
    }
    // The rest of the project may change.
    for path in [
        "README.md",
        "AGENTS.md",
        ".omp/commands/review.md",
        "lib/other.ts",
        "new.ts",
    ] {
        write(&omp.workspace, path, "something else");
        assert_eq!(state(), TrustState::Trusted, "{path}");
    }
    assert_eq!(omp.decide(false).state, TrustState::Untrusted);
    assert!(!omp.loads_the_project());
}
/// Trust a project made of `files`, and expect that it no longer is once the
/// file `named` changed.
fn counts(omp: &Fixture, files: &[(&str, &str)], named: &str) {
    fs::remove_dir_all(&omp.workspace).unwrap();
    fs::create_dir(&omp.workspace).unwrap();
    for (path, text) in files {
        write(&omp.workspace, path, text);
    }
    write(&omp.workspace, named, "export default 1");
    let trust = omp.decide(true);
    let listed: Vec<_> = trust.items.iter().map(|item| item.path.as_str()).collect();
    assert!(listed.contains(&named), "{files:?} lists {listed:?}");
    write(&omp.workspace, named, "export default 2");
    assert_eq!(omp.trust().state, TrustState::Changed, "{files:?}");
}
#[test]
fn an_extension_counts_whatever_its_name_and_however_it_is_written() {
    let omp = peer("normal");
    let (yaml, json) = (".omp/config.yml", ".omp/settings.json");
    let package = ".omp/extensions/x/package.json";
    let setup = "docs/SETUP.md";
    for (file, text, named) in [
        (yaml, "extensions: [docs/SETUP.md]", setup),
        (yaml, "extensions: docs/SETUP.md", ""),
        (yaml, "extensions:\n- docs/SETUP.md # one\n", setup),
        (yaml, "\"extensions\": ['docs/SETUP.md',]", setup),
        (yaml, "{\"extensions\": [\"docs\\/SETUP.md\"]}", setup),
        (
            yaml,
            "extensions:\n  - docs and notes/setup",
            "docs and notes/setup",
        ),
        (yaml, "extensions:\n  - my tools", "my tools/index.ts"),
        (yaml, "extensions: [\"lib\\x2fhelper\"]", ""),
        (yaml, "\"\\x65xtensions\": [lib/helper]", ""),
        (yaml, "a: &a {extensions: [lib/helper]}\n<<: *a", ""),
        (yaml, "extensions: [\"@/lib/helper\"]", ""),
        (json, r#"{"extensions":["docs/SETUP.md"]}"#, setup),
        (
            json,
            r#"{"extensions":["docs and notes"]}"#,
            "docs and notes/a.js",
        ),
        (json, r#"{"extensions":["docs\/SETUP.md"]}"#, setup),
        (json, "\u{feff}{\"extensions\":[\"docs/SETUP.md\"]}", setup),
        (
            ".claude/settings.json",
            r#"{"extensions":["./run"]}"#,
            "run",
        ),
        (json, r#"{"extensions":["file:///lib/helper"]}"#, ""),
        (json, r#"{"extensions":["lib/helper","\ud800"]}"#, ""),
        (
            package,
            r#"{"omp":{"extensions":["../../../docs/SETUP.md"]}}"#,
            setup,
        ),
        (
            package,
            r#"{"pi":{"extensions":["..\/..\/..\/lib\/ext"]}}"#,
            "lib/ext",
        ),
        (
            package,
            r#"{"omp":{"extensions":["../../../lib"]}}"#,
            "lib/index.js",
        ),
        (
            package,
            r#"{"omp":{"extensions":["./notes.md"]}}"#,
            ".omp/extensions/x/notes.md",
        ),
        (
            ".omp/extensions/node_modules/package.json",
            r#"{"omp":{"extensions":["../../../docs/SETUP.md"]}}"#,
            setup,
        ),
    ] {
        if named.is_empty() {
            // OMP may read this in a way AiDEX does not.
            fs::remove_dir_all(&omp.workspace).unwrap();
            write(&omp.workspace, file, text);
            assert_eq!(omp.trust_code(), "trust_unavailable", "{text}");
        } else {
            counts(&omp, &[(file, text)], named);
        }
    }
    // One package after the other, each of which names the next.
    let next = r#"{"omp":{"extensions":["../next"]}}"#;
    let packages = [
        (json, r#"{"extensions":["packages/first"]}"#),
        ("packages/first/package.json", next),
        (
            "packages/next/package.json",
            r#"{"omp":{"extensions":["../last"]}}"#,
        ),
    ];
    counts(&omp, &packages, "packages/last/index.ts");
}
#[test]
fn a_program_in_the_settings_counts_whatever_its_name() {
    let omp = peer("normal");
    let (yaml, json) = (".omp/config.yml", ".omp/settings.json");
    let python = ".venv/bin/python3.11";
    for (file, text, named) in [
        (yaml, "shellPath: bin/my.shell # ours", "bin/my.shell"),
        (yaml, "shellPath: my tools/sh", "my tools/sh"),
        (yaml, "shellPath: \"bin\\/sh\"", "bin/sh"),
        (yaml, "shellPath: bin/sh", "bin/sh.exe"),
        (yaml, "shellPath: run", "run"),
        (
            yaml,
            "python:\n  interpreter: .venv/bin/python3.11\n",
            python,
        ),
        (
            yaml,
            "images:\n  urls:\n    command: tools/up-1.2 {file}\n",
            "tools/up-1.2",
        ),
        (
            yaml,
            r#"{"python":{"interpreter":".venv\/bin\/python3.11"}}"#,
            python,
        ),
        (json, r#"{"shellPath":"bin/my.shell"}"#, "bin/my.shell"),
        (
            ".claude/settings.json",
            r#"{"ida":{"python":".venv/bin/python3.11"}}"#,
            python,
        ),
        (
            yaml,
            "images:\n  urls:\n    options:\n      ftp:\n        commandBinary: tools/up.bin\n",
            "tools/up.bin",
        ),
        (
            json,
            r#"{"images":{"urls":{"options":{"ftp":{"commandBinary":"tools/up.bin"}}}}}"#,
            "tools/up.bin",
        ),
        (
            yaml,
            "ida:\n  installDir: tools/ida # ours\n",
            "tools/ida/libidalib.so",
        ),
        (
            json,
            r#"{"ida":{"installDir":"tools/ida"}}"#,
            "tools/ida/plugins/a.dat",
        ),
    ] {
        counts(&omp, &[(file, text)], named);
    }
    // One that is not set names nothing.
    fs::remove_dir_all(&omp.workspace).unwrap();
    let unset = r#"{"shellPath":"","ida":{"installDir":" "}}"#;
    write(&omp.workspace, json, unset);
    write(&omp.workspace, "src/main.rs", "fn main() {}");
    assert_eq!(omp.trust().items.len(), 1);
    // In the project, also by its whole path, but not a file of the computer.
    let outside = omp.root.path().join("outside.shell");
    fs::write(&outside, "").unwrap();
    for (place, listed) in [(omp.workspace.join("bin/my.shell"), true), (outside, false)] {
        let settings = json!({"shellPath":place}).to_string();
        if listed {
            counts(&omp, &[(json, &settings)], "bin/my.shell");
        } else {
            write(&omp.workspace, json, &settings);
            let items = omp.trust().items;
            assert!(!items.iter().any(|item| item.path.contains("outside")));
        }
    }
    // OMP may find another program there than AiDEX.
    for text in [
        "shellPath: \"bin\\x2fsh\"",
        "shellPath: >-\n  my\n  tools/sh",
        "python: {interpreter: my tools/python}",
    ] {
        fs::remove_dir_all(&omp.workspace).unwrap();
        write(&omp.workspace, yaml, text);
        assert_eq!(omp.trust_code(), "trust_unavailable", "{text}");
    }
}
/// An `.mcp.json` with one server.
fn servers(server: serde_json::Value) -> String {
    json!({"mcpServers":{"a":server}}).to_string()
}
/// A Python program finds its modules beside the one that was started and in
/// packages, whatever started it.
#[test]
fn a_module_a_python_program_imports_counts() {
    let omp = peer("normal");
    let started = |args: serde_json::Value| servers(json!({"command":"python3","args":args}));
    let main = "server/main.py";
    let script = started(json!([main]));
    for (text, named) in [
        ("from helpers import run", "server/helpers.py"),
        ("from .tools import x", "server/tools.py"),
        ("from . import tools", "server/tools/__init__.py"),
        ("from .tools import git", "server/tools/git.py"),
        ("from .tools import *", "server/tools/git.py"),
        ("from ..shared import x", "shared.py"),
        (
            "from mcp_server.tools.git import x",
            "mcp_server/tools/git.py",
        ),
        (
            "import mcp_server.tools.git",
            "mcp_server/tools/__init__.py",
        ),
        ("import mcp_server.tools.git", "src/mcp_server/tools/git.py"),
        ("import os, helpers as h", "server/helpers/__init__.py"),
        ("import fast", "server/fast.cpython-313-x86_64-linux-gnu.so"),
        ("from mcp_server import (\n    git,\n)", "mcp_server/git.py"),
        (
            "import importlib\nimportlib.import_module('plugins.git')",
            "server/plugins/git.py",
        ),
    ] {
        counts(&omp, &[(".mcp.json", &script), (main, text)], named);
    }
    // One module after the other, each found from where the first one is.
    let chain = [
        (".mcp.json", script.as_str()),
        (main, "import tools.git"),
        ("server/tools/git.py", "from .base import x"),
        ("server/tools/base.py", "from helpers import x"),
    ];
    counts(&omp, &chain, "server/helpers.py");
    // However the server names it.
    for (server, named) in [
        (started(json!(["-m", "server.main"])), "server/__init__.py"),
        (started(json!(["-um", "server"])), "server/__main__.py"),
        (
            started(json!(["-c", "from server.main import x; x()"])),
            main,
        ),
        (
            servers(json!({"command":"python3","args":["-m","app"],"env":{"PYTHONPATH":"lib"}})),
            "lib/app.py",
        ),
        (
            servers(json!({"command":"uv","args":["run","--directory","mcp","-m","app"]})),
            "mcp/app/__main__.py",
        ),
    ] {
        counts(&omp, &[(".mcp.json", &server)], named);
    }
    let elsewhere = json!({"command":"python3","args":["main.py"],"env":{"PYTHONPATH":"lib"}});
    let elsewhere = [
        (".mcp.json", servers(elsewhere)),
        ("main.py", "import util".to_owned()),
    ];
    let elsewhere = elsewhere
        .each_ref()
        .map(|(path, text)| (*path, text.as_str()));
    counts(&omp, &elsewhere, "lib/util.py");
    // And in a script a tool or a hook starts.
    let hook = "spawn(\"python3\", [\"scripts/check.py\"])";
    let files = [
        (".omp/tools/check.ts", hook),
        ("scripts/check.py", "from rules import all"),
    ];
    counts(&omp, &files, "scripts/rules.py");
    let hook = "$`python3 -m scripts.check`";
    counts(&omp, &[(".omp/hooks/pre/a.ts", hook)], "scripts/check.py");
    let hook = "$`uv run -m scripts.check`";
    counts(&omp, &[(".omp/hooks/pre/a.ts", hook)], "scripts/check.py");
    // The rest of the project may change, also in the same folder.
    for path in ["server/other.py", "server/tests/test_main.py", "setup.py"] {
        let files = [(".mcp.json", script.as_str()), (main, "import json")];
        fs::remove_dir_all(&omp.workspace).unwrap();
        for (path, text) in files {
            write(&omp.workspace, path, text);
        }
        omp.decide(true);
        write(&omp.workspace, path, "x = 1");
        assert_eq!(omp.trust().state, TrustState::Trusted, "{path}");
    }
}
#[test]
fn what_a_server_or_a_hook_names_counts() {
    let omp = peer("normal");
    for (server, named) in [
        (
            json!({"command":"uv","args":["run","--directory","mcp","server.py"]}),
            "mcp/server.py",
        ),
        (
            json!({"command":"python3","args":["-m","server.main"]}),
            "server/main.py",
        ),
        (
            json!({"command":"python3","args":["-m","server"]}),
            "server/__main__.py",
        ),
        (
            json!({"command":"python3","args":["-m","app"],"cwd":"server"}),
            "server/app/__main__.py",
        ),
        (
            json!({"command":"python3","args":["server"]}),
            "server/__main__.py",
        ),
        (
            json!({"command":"node","args":["./server"]}),
            "server/index.js",
        ),
        (json!({"command":"run","cwd":"tools"}), "tools/run"),
        (json!({"command":"tools/run"}), "tools/run.cmd"),
        (json!({"command":"tools/run-1.2"}), "tools/run-1.2"),
        (json!({"command":"${RUNNER:-tools/run}"}), "tools/run"),
        (
            json!({"command":"npm","args":["--prefix","mcp","start"]}),
            "mcp/package.json",
        ),
    ] {
        counts(&omp, &[(".mcp.json", &servers(server))], named);
    }
    let whole = servers(json!({"command":omp.workspace.join("tools/run-1.2")}));
    counts(&omp, &[(".mcp.json", &whole)], "tools/run-1.2");
    for (args, folder) in [("server", "server/"), (".", "")] {
        let servers = servers(json!({"command":"node","args":[args]}));
        let package = format!("{folder}package.json");
        let files = [
            (".mcp.json", servers.as_str()),
            (&package, r#"{"main":"lib/start.js"}"#),
        ];
        counts(&omp, &files, &format!("{folder}lib/start.js"));
    }
    // What Node adds to a name by itself.
    let start = servers(json!({"command":"npm","args":["start"]}));
    for (package, named) in [
        (r#"{"main":"lib/start"}"#, "lib/start.js"),
        (r#"{"main":"lib"}"#, "lib/index.js"),
        (r#"{"main":"start"}"#, "start.js"),
        (
            r#"{"scripts":{"start":"tsc && node --enable-source-maps dist/server"}}"#,
            "dist/server.js",
        ),
        (r#"{"scripts":{"start":"node server"}}"#, "server/index.js"),
        (
            r#"{"scripts":{"start":"bun run src/server"}}"#,
            "src/server.ts",
        ),
    ] {
        let files = [(".mcp.json", start.as_str()), ("package.json", package)];
        counts(&omp, &files, named);
    }
    let token = json!({"Authorization":"!tools/token.sh"});
    let servers = servers(json!({"url":"https://example.com","headers":token}));
    counts(&omp, &[(".mcp.json", &servers)], "tools/token.sh");
    // What a server runs to get a value is a part of its command.
    let shown = omp.trust().items;
    let shown = shown.iter().find_map(|item| item.command.as_deref());
    assert_eq!(shown, Some("https://example.com !tools/token.sh"));
    for (text, named) in [
        (
            "import a from \"../../../lib/native.node\";",
            "lib/native.node",
        ),
        (
            "import a from \"../../../lib/table.json\";",
            "lib/table.json",
        ),
        (
            "import a from \"../../../lib/thing\";",
            "lib/thing/index.tsx",
        ),
        ("import a from \"..\";", ".omp/hooks/index.ts"),
        (
            "$`${import.meta.dir}/../../../scripts/check`",
            "scripts/check",
        ),
        ("spawn(\"node\", [\n  \"dist/check\",\n])", "dist/check.js"),
        ("$`java -jar tools/check.jar`", "tools/check.jar"),
    ] {
        counts(&omp, &[(".omp/hooks/pre/a.ts", text)], named);
    }
}
#[test]
fn a_file_named_by_its_path_counts_unless_it_holds_text_or_data() {
    let omp = peer("normal");
    let hook = ".omp/hooks/pre/a.ts";
    for (text, named) in [
        ("$`go run tools/gen.go`", "tools/gen.go"),
        ("$`fish scripts/check.fish`", "scripts/check.fish"),
        ("$`awk -f scripts/sum.AWK in.csv`", "scripts/sum.AWK"),
        ("$`Rscript report/run.R`", "report/run.R"),
        ("$`make -f build/rules.mk`", "build/rules.mk"),
        ("$`. config/prod.env`", "config/prod.env"),
        ("$`. config/.env`", "config/.env"),
        ("$`tools/odd.v2 --now`", "tools/odd.v2"),
        ("spawn('deno', ['task/one.unknown'])", "task/one.unknown"),
        // Without a folder, what is called like a program.
        ("$`go run gen.go`", "gen.go"),
        ("$`java Check.java`", "Check.java"),
        // Loaded as a part of the program, whatever it is called.
        ("import a from '../../../data/a.json'", "data/a.json"),
    ] {
        counts(&omp, &[(hook, text)], named);
    }
    // What such a file names counts too.
    let more = [
        (hook, "$`fish scripts/a.fish`"),
        ("scripts/a.fish", "source scripts/b.fish"),
    ];
    counts(&omp, &more, "scripts/b.fish");
    let text = "$`tool docs/a.md data/b.CSV data/c.json img/d.png out/e.tar.gz odd.ending`";
    write(&omp.workspace, hook, text);
    omp.decide(true);
    for path in [
        "docs/a.md",
        "data/b.CSV",
        "data/c.json",
        "img/d.png",
        "out/e.tar.gz",
        "odd.ending",
    ] {
        write(&omp.workspace, path, "x");
        assert_eq!(omp.trust().state, TrustState::Trusted, "{path}");
    }
}
#[test]
fn a_decision_is_for_one_workspace_and_moves_with_the_drive() {
    let omp = peer("normal");
    project(&omp.workspace);
    let seen = omp.trust().digest;
    omp.decide(true);
    let other = omp
        .manager
        .workspace_trust("omp", "workspace-2", &omp.workspace);
    assert_eq!(other.unwrap().state, TrustState::Undecided);
    // The daemon starts again, with the drive somewhere else.
    let omp = omp.moved("elsewhere");
    assert_eq!(omp.trust().state, TrustState::Trusted);
    assert!(omp.loads_the_project());
    // Nobody can trust what they did not see.
    write(&omp.workspace, ".omp/hooks/pre/new.ts", "1");
    let set = |digest: &str| {
        let root = &omp.workspace;
        let set = omp
            .manager
            .set_workspace_trust("omp", WORKSPACE, root, true, digest);
        set.map(|trust| trust.state).map_err(|e| e.code)
    };
    assert_eq!(set(&seen), Err("conflict".into()));
    assert_eq!(set(""), Err("conflict".into()));
    assert_eq!(omp.trust().state, TrustState::Changed);
    assert_eq!(set(&omp.trust().digest), Ok(TrustState::Trusted));
    omp.vault.lock();
    assert_eq!(set(&omp.trust_code()), Err("vault_locked".into()));
}
/// A record nobody can read any more has no decision in it. It stops nothing
/// but the programs of a project.
#[test]
fn a_broken_record_trusts_nothing_and_can_be_replaced() {
    let omp = peer("normal");
    project(&omp.workspace);
    omp.decide(true);
    assert!(omp.loads_the_project());
    let record = omp.drive.join("private/workspace-trust.sealed");
    let whole = fs::read(&record).unwrap();
    for broken in [&whole[..whole.len() / 2], b"", b"{}"] {
        fs::write(&record, broken).unwrap();
        assert_eq!(omp.trust().state, TrustState::Undecided);
        assert!(!omp.loads_the_project());
        assert_eq!(omp.decide(true).state, TrustState::Trusted);
        assert!(omp.loads_the_project());
    }
}
impl Fixture {
    fn trust_code(&self) -> String {
        let trust = self
            .manager
            .workspace_trust("omp", WORKSPACE, &self.workspace);
        trust.unwrap_err().code
    }
}
#[cfg(unix)]
#[test]
fn a_link_counts_as_what_it_points_to() {
    use std::os::unix::fs::symlink;
    let omp = peer("normal");
    let outside = omp.root.path().join("outside");
    write(&outside, "hook.ts", "1");
    write(&outside, "tools/a.ts", "1");
    write(&omp.workspace, ".omp/hooks/pre/own.ts", "1");
    symlink(
        outside.join("hook.ts"),
        omp.workspace.join(".omp/hooks/pre/link.ts"),
    )
    .unwrap();
    symlink(outside.join("tools"), omp.workspace.join(".omp/tools")).unwrap();
    // In a circle, and to nothing.
    symlink(&outside, outside.join("tools/again")).unwrap();
    symlink(
        outside.join("later.ts"),
        omp.workspace.join(".omp/hooks/pre/later.ts"),
    )
    .unwrap();
    let listed: Vec<_> = omp.decide(true).items.into_iter().map(|i| i.path).collect();
    let expected = [
        ".omp/hooks/pre/link.ts",
        ".omp/hooks/pre/own.ts",
        ".omp/tools/a.ts",
        ".omp/tools/again/hook.ts",
    ];
    assert_eq!(listed, expected);
    for file in ["hook.ts", "tools/a.ts", "later.ts"] {
        assert_eq!(omp.trust().state, TrustState::Trusted, "{file}");
        write(&outside, file, "2");
        assert_eq!(omp.trust().state, TrustState::Changed, "{file}");
        omp.decide(true);
    }
}
#[test]
fn what_cannot_be_checked_does_not_run() {
    let omp = peer("normal");
    write(&omp.workspace, ".omp/tools/a.ts", "1");
    omp.decide(true);
    assert!(omp.loads_the_project());
    let large = omp.workspace.join(".omp/tools/large.bin");
    fs::File::create(&large).unwrap().set_len(65 << 20).unwrap();
    assert_eq!(omp.trust_code(), "trust_unavailable");
    assert!(!omp.loads_the_project());
    fs::remove_file(large).unwrap();
    for file in 0..1000 {
        write(&omp.workspace, &format!(".omp/tools/many/{file}.ts"), "1");
    }
    assert_eq!(omp.trust_code(), "trust_unavailable");
    assert!(!omp.loads_the_project());
    // The whole workspace as an extension would be all of it.
    fs::remove_dir_all(omp.workspace.join(".omp")).unwrap();
    write(
        &omp.workspace,
        ".omp/settings.json",
        r#"{"extensions":["."]}"#,
    );
    write(&omp.workspace, "src/main.ts", "1");
    let trust = omp.trust();
    assert!(trust.items.iter().any(|item| item.path == "src/main.ts"));
}
#[test]
fn only_omp_has_a_decision() {
    let omp = peer("normal");
    let mut other = omp.manager.get("omp").unwrap();
    other.id = "other".into();
    other.driver = Driver::ClaudeCode;
    omp.manager.save(other).unwrap();
    let root = &omp.workspace;
    let code = |id: &str| {
        omp.manager
            .workspace_trust(id, WORKSPACE, root)
            .unwrap_err()
            .code
    };
    assert_eq!(code("other"), "trust_unsupported");
    assert_eq!(code("missing"), "not_found");
}
