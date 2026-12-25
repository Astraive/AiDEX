// Every feature the app has or plans, in the order the shell shows what they add. A feature that has
// nothing to show yet registers `null` and is not in the interface at all.
import type { ComponentType } from "react";
import { register as agent } from "../features/agent/register";
import { register as agentCenter } from "../features/agent-center/register";
import { register as approvals } from "../features/approvals/register";
import { register as artifacts } from "../features/artifacts/register";
import { register as automations } from "../features/automations/register";
import { register as changes } from "../features/changes/register";
import { register as chat } from "../features/chat/register";
import { register as checkpoints } from "../features/checkpoints/register";
import { register as context } from "../features/context/register";
import { register as diffs } from "../features/diffs/register";
import { register as drive } from "../features/drive/register";
import { register as editor } from "../features/editor/register";
import { register as extensions } from "../features/extensions/register";
import { register as files } from "../features/files/register";
import { register as home } from "../features/home/register";
import { register as launch } from "../features/launch/register";
import { register as modelManager } from "../features/model-manager/register";
import { register as notifications } from "../features/notifications/register";
import { register as onboarding } from "../features/onboarding/register";
import { register as palette } from "../features/palette/register";
import { register as plan } from "../features/plan/register";
import { register as remoteSessions } from "../features/remote-sessions/register";
import { register as security } from "../features/security/register";
import { register as sessions } from "../features/sessions/register";
import { register as settings } from "../features/settings/register";
import { register as spaces } from "../features/spaces/register";
import { register as system } from "../features/system/register";
import { register as tasks } from "../features/tasks/register";
import { register as terminal } from "../features/terminal/register";
import { register as themes } from "../features/themes/register";
import { register as usage } from "../features/usage/register";
import { register as workspace } from "../features/workspace/register";
import { register as worktrees } from "../features/worktrees/register";
import type { ShownPageId } from "../lib/places";
import type { Feature, Register, SettingsSection } from "./feature";

/** By feature id, which is also the folder in `src/features`. */
export const registry = {
  // Before the workspace, and the thread itself.
  launch,
  onboarding,
  home,
  chat,
  approvals,
  // The panel beside the thread, tab by tab.
  changes,
  checkpoints,
  diffs,
  files,
  editor,
  terminal,
  plan,
  agent,
  tasks,
  artifacts,
  context,
  // The sidebar from top to bottom.
  spaces,
  workspace,
  worktrees,
  sessions,
  extensions,
  automations,
  usage,
  "remote-sessions": remoteSessions,
  // The settings from top to bottom.
  settings,
  themes,
  drive,
  notifications,
  "agent-center": agentCenter,
  "model-manager": modelManager,
  security,
  // Neither has a place of its own.
  palette,
  system,
} satisfies Record<string, Register>;

export const features: readonly Feature[] = Object.values<Register>(registry).flatMap((register) => register() ?? []);

/** Every page has one; `features.test.ts` checks that. */
export const pages = Object.assign({}, ...features.map((feature) => feature.pages)) as Readonly<
  Record<ShownPageId, ComponentType>
>;
export const sidebarEntries = features.flatMap(({ sidebar }) => sidebar ?? []);
export const sidebarGroups = features.flatMap(({ SidebarGroup }) => SidebarGroup ?? []);
export const panelTabs = features.flatMap(({ panelTabs }) => panelTabs ?? []);
export const commands = features.flatMap(({ commands }) => commands ?? []);
export const settingsSections = features.flatMap(({ settings }) => settings ?? []);

/** The settings navigation: sections under their headings, each heading where it first appears. */
export const settingsGroups: ReadonlyMap<string, readonly SettingsSection[]> = Map.groupBy(
  settingsSections,
  ({ group }) => group,
);
