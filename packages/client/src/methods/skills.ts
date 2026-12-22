import type {
  SkillDeleted,
  SkillDetail,
  SkillDraft,
  SkillList,
  SkillListParams,
  SkillSetEnabledParams,
  SkillShowParams,
  SkillSummary,
} from "../dto/skills";

/** Skills from the drive, plugins, and projects. */
export type SkillsMethods = {
  "skill.list": { params: SkillListParams | undefined; result: SkillList };
  "skill.show": { params: SkillShowParams; result: SkillDetail };
  "skill.set_enabled": { params: SkillSetEnabledParams; result: SkillSummary };
  "skill.save": { params: SkillDraft; result: SkillSummary };
  "skill.delete": { params: { name: string }; result: SkillDeleted };
};
