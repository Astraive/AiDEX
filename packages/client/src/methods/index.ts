import type { ApprovalsMethods } from "./approvals";
import type { ArtifactsMethods } from "./artifacts";
import type { AttachmentsMethods } from "./attachments";
import type { AuthMethods } from "./auth";
import type { AutomationsMethods } from "./automations";
import type { CheckpointsMethods } from "./checkpoints";
import type { CleanupMethods } from "./cleanup";
import type { ConversationMethods } from "./conversation";
import type { ConversationMetaMethods } from "./conversationMeta";
import type { DaemonMethods } from "./daemon";
import type { EventsMethods } from "./events";
import type { InferenceMethods } from "./inference";
import type { McpMethods } from "./mcp";
import type { MemoryMethods } from "./memory";
import type { ModelsMethods } from "./models";
import type { PluginsMethods } from "./plugins";
import type { PolicyMethods } from "./policy";
import type { RemoteMethods } from "./remote";
import type { RuntimeMethods } from "./runtime";
import type { RuntimeSessionMethods } from "./runtimeSession";
import type { ScmMethods } from "./scm";
import type { SettingsMethods } from "./settings";
import type { SkillsMethods } from "./skills";
import type { SpacesMethods } from "./spaces";
import type { TerminalMethods } from "./terminal";
import type { ThemesMethods } from "./themes";
import type { UpdatesMethods } from "./updates";
import type { UsageMethods } from "./usage";
import type { VaultMethods } from "./vault";
import type { WebMethods } from "./web";
import type { WorkspaceMethods } from "./workspace";
import type { WorktreesMethods } from "./worktrees";

/**
 * Daemon methods the apps use, with their params and results. Each domain has its own file; add an
 * entry there when a screen needs a method (crates/aidexd/src/methods/).
 */
export type RpcMethods = ApprovalsMethods &
  ArtifactsMethods &
  AttachmentsMethods &
  AuthMethods &
  AutomationsMethods &
  CheckpointsMethods &
  CleanupMethods &
  ConversationMethods &
  ConversationMetaMethods &
  DaemonMethods &
  EventsMethods &
  InferenceMethods &
  McpMethods &
  MemoryMethods &
  ModelsMethods &
  PluginsMethods &
  PolicyMethods &
  RemoteMethods &
  RuntimeMethods &
  RuntimeSessionMethods &
  ScmMethods &
  SettingsMethods &
  SkillsMethods &
  SpacesMethods &
  TerminalMethods &
  ThemesMethods &
  UpdatesMethods &
  UsageMethods &
  VaultMethods &
  WebMethods &
  WorkspaceMethods &
  WorktreesMethods;
