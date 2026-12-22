import type { PluginDetail, PluginSummary } from "../../dto/plugins";
import type { PluginsMethods } from "../../methods/plugins";
import { find, type Handlers } from "../handlers";
import { isoAgo, type DesktopState } from "./state";

const TREE = "3f9a".repeat(16);

const plugin = (
  name: string,
  version: string,
  description: string,
  trusted: boolean,
): PluginSummary => ({
  name,
  version,
  description,
  integrity: "intact",
  tree_sha256: TREE,
  installed_sha256: TREE,
  trusted_sha256: trusted ? TREE : null,
  trusted,
  enabled: trusted,
  installed_at: isoAgo(60 * 24 * 3),
  source: `C:\\Downloads\\${name}.zip`,
  location: `plugins/${name}`,
  skill_count: 1,
  mcp_server_count: 1,
});

const detail = (summary: PluginSummary): PluginDetail => ({
  ...summary,
  manifest_file: "aidex-plugin.json",
  manifest: {
    name: summary.name,
    version: summary.version,
    description: summary.description ?? "",
    author: { name: "Example Labs" },
    license: "MIT",
    permissions: { network: ["api.design.example"], secrets: ["design-token"], shell: false },
  },
  contents: {
    skills: [
      {
        dir: "design-tokens",
        path: "skills/design-tokens/SKILL.md",
        name: "design-tokens",
        description: "Turn design tokens into theme files",
      },
    ],
    skills_truncated: false,
    mcp_servers: [
      {
        name: "design",
        transport: "http",
        args: [],
        url: "https://mcp.design.example/mcp",
        env_keys: [],
        header_keys: ["Authorization"],
      },
    ],
    ignored_fields: [],
    unsupported_components: ["hooks"],
    file_count: 14,
    total_bytes: 48_210,
    readme: `# ${summary.name}\n\n${summary.description}`,
    readme_truncated: false,
  },
});

export function pluginsHandlers(state: DesktopState): Handlers<PluginsMethods> {
  let plugins: PluginSummary[] = state.empty
    ? []
    : [
        plugin("design-kit", "1.4.0", "Design tokens and component review", true),
        plugin("db-tools", "0.3.1", "Schema review and migration helpers", false),
      ];
  const byName = (name: string) =>
    find(plugins, (candidate) => candidate.name === name, `plugin \`${name}\``);
  const change = (name: string, changes: Partial<PluginSummary>) => {
    const changed = { ...byName(name), ...changes };
    plugins = plugins.map((candidate) => (candidate.name === name ? changed : candidate));
    return changed;
  };

  return {
    "plugin.list": () => ({ plugins, unregistered: [] }),
    "plugin.show": ({ name }) => detail(byName(name)),
    "plugin.trust": ({ name, tree_sha256, enable = false }) =>
      change(name, { trusted: true, trusted_sha256: tree_sha256, enabled: enable }),
    "plugin.set_enabled": ({ name, enabled }) => change(name, { enabled }),
    "plugin.uninstall": ({ name }) => {
      const { enabled } = byName(name);
      plugins = plugins.filter((candidate) => candidate.name !== name);
      return { name, removed_files: true, was_enabled: enabled };
    },
  };
}
