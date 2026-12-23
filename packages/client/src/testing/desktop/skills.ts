import type { SkillScope, SkillSummary } from "../../dto/skills";
import type { SkillsMethods } from "../../methods/skills";
import { find, type Handlers } from "../handlers";
import type { DesktopState } from "./state";

const skill = (
  scope: SkillScope,
  name: string,
  display_name: string,
  description: string,
  extra: Partial<SkillSummary> = {},
): SkillSummary => ({
  id: `${scope}:${name}`,
  name,
  display_name,
  description,
  scope,
  enabled: true,
  user_invocable: true,
  model_invocable: true,
  version: "1.0.0",
  location: `skills/${name}/SKILL.md`,
  size_bytes: 2480,
  ...extra,
});

export function skillsHandlers(state: DesktopState): Handlers<SkillsMethods> {
  let skills: SkillSummary[] = state.empty
    ? []
    : [
        skill(
          "drive",
          "code-review",
          "Code review",
          "Review a diff for bugs, regressions and missing tests",
        ),
        skill(
          "drive",
          "release-notes",
          "Release notes",
          "Write release notes from merged pull requests",
        ),
        skill("plugin", "design-tokens", "Design tokens", "Turn design tokens into theme files", {
          plugin: "design-kit",
        }),
        skill("project", "db-migrations", "Database migrations", "House rules for schema changes", {
          enabled: false,
        }),
        skill("drive", "broken", "broken", "", {
          enabled: false,
          error: "SKILL.md has no front matter",
        }),
      ];
  const byId = (id: string) => find(skills, (candidate) => candidate.id === id, "skill");
  const save = (saved: SkillSummary) => {
    skills = [...skills.filter(({ id }) => id !== saved.id), saved];
    return saved;
  };

  return {
    "skill.list": () => ({ skills, issues: [], workspace_id: null, truncated: false }),
    "skill.show": ({ id }) => ({
      ...byId(id),
      body: "1. Read the diff.\n2. Look for regressions.\n3. List findings, most severe first.",
      front_matter: [{ key: "name", value: byId(id).name }],
    }),
    "skill.set_enabled": ({ id, enabled }) => save({ ...byId(id), enabled }),
    "skill.save": ({ name, description }) => save(skill("drive", name, name, description)),
    "skill.delete": ({ name }) => {
      const deleted = byId(`drive:${name}`);
      skills = skills.filter((candidate) => candidate !== deleted);
      return { deleted };
    },
  };
}
