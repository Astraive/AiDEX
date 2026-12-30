// Full `SessionConfig` values for `conversation.create` and `agent.configuration.set`. The daemon
// replaces the whole configuration, so every write carries every field.
import type { AppPreferences } from "@aidex/client/dto/preferences";
import type {
  ConversationMode,
  PermissionMode,
  SessionConfig,
} from "@aidex/client/dto/sessions";
import type { RuntimeConfig, RuntimeDriverInfo } from "@aidex/client/dto/runtime";
import type { ModelTarget } from "../model-manager/catalog/modelKeys";
import { draftOf, settingsOf, type SessionSettings } from "./sessionSettings";

/** The model fields a conversation is bound to today. */
export function sessionTargetOf(
  session: Pick<SessionConfig, "provider_id" | "model_id" | "runtime_id">,
): ModelTarget {
  return {
    provider_id: session.provider_id,
    model_id: session.model_id,
    runtime_id: session.runtime_id ?? null,
  };
}

/** The permission modes the external runtime `runtimeId` runs with. Unknown until its driver was read. */
export function runtimePermissions(
  runtimeId: string | null,
  runtimes: readonly RuntimeConfig[],
  drivers: readonly RuntimeDriverInfo[],
): readonly PermissionMode[] | undefined {
  const driver = runtimes.find((runtime) => runtime.id === runtimeId)?.driver;
  return drivers.find((info) => info.driver === driver)?.permission_modes;
}

/**
 * The permission mode of a conversation that is on the external runtime with these `offered` modes, or
 * moves to it: the one that is `wanted`, else the one that asks most of those the runtime has.
 */
export function runtimePermission(
  wanted: PermissionMode,
  offered: readonly PermissionMode[] | undefined,
): PermissionMode {
  // Asking less is never the answer to a list that has not loaded.
  if (!offered) return wanted;
  // A runtime gets Auto as Supervised (crates/harness/src/runtimes.rs).
  if (offered.includes(wanted === "auto" ? "supervised" : wanted)) return wanted;
  return (["supervised", "auto_accept_edits"] as const).find((mode) => offered.includes(mode)) ?? "full_access";
}

export type SessionConfigInput = {
  /** The existing conversation; its own values win over the new-chat defaults. */
  session: SessionConfig | undefined;
  defaults: AppPreferences;
  /** Title for a new conversation. */
  title: string;
  mode: ConversationMode;
  workspaceId: string;
  isRegisteredWorkspace: (id: string) => boolean;
  target: ModelTarget;
  permission: PermissionMode;
  /**
   * New instructions, fallback, or limits (the conversation settings dialog). A field left out keeps
   * the conversation's value; `fallback_model: null` removes its fallback.
   */
  overrides?: Partial<SessionSettings>;
};

/** Builds and checks a complete configuration; throws an `Error` with user-facing text when it cannot run. */
export function buildSessionConfig(input: SessionConfigInput): SessionConfig {
  const { session, defaults, mode, workspaceId, target } = input;
  if (mode !== "chat" && !workspaceId)
    throw new Error("Choose a project before starting Plan or Agent mode.");
  if (workspaceId && !input.isRegisteredWorkspace(workspaceId))
    throw new Error("Choose a registered project or No project context.");
  // A conversation keeps its own values, including an explicit null fallback; `??` would let the
  // global preference leak into it on every edit.
  const kept: SessionSettings = session
    ? {
        instructions: session.instructions ?? defaults.instructions,
        fallback_model: session.fallback_model ?? null,
        max_steps: session.max_steps ?? defaults.max_steps,
        max_tokens: session.max_tokens ?? defaults.max_tokens,
      }
    : {
        instructions: defaults.instructions,
        fallback_model: defaults.fallback_model,
        max_steps: defaults.max_steps,
        max_tokens: defaults.max_tokens,
      };
  const { overrides } = input;
  // Checked like the daemon's `SessionConfig::validate`, so a bad value is refused with field wording.
  const settings = overrides
    ? settingsOf(
        draftOf({
          instructions: overrides.instructions ?? kept.instructions,
          fallback_model:
            overrides.fallback_model !== undefined ? overrides.fallback_model : kept.fallback_model,
          max_steps: overrides.max_steps ?? kept.max_steps,
          max_tokens: overrides.max_tokens ?? kept.max_tokens,
        }),
      )
    : kept;
  return {
    title: session ? session.title : input.title,
    workspace_id: workspaceId || null,
    mode,
    provider_id: target.provider_id,
    model_id: target.model_id,
    runtime_id: target.runtime_id,
    permission_mode: input.permission,
    ...settings,
  };
}

/**
 * A settings-only write (Conversation settings): the stored conversation with new instructions,
 * fallback, or limits. Mode, project, permission, and model come from `session` itself, never from page
 * state, so a page that has not synced them yet cannot rewrite them. A project removed from the
 * registry since is sent as stored, and the daemon refuses it rather than dropping it silently.
 */
export function settingsConfiguration(
  session: SessionConfig,
  defaults: AppPreferences,
  settings: Partial<SessionSettings>,
): SessionConfig {
  return buildSessionConfig({
    session,
    defaults,
    title: session.title,
    mode: session.mode,
    workspaceId: session.workspace_id ?? "",
    isRegisteredWorkspace: (id) => id === session.workspace_id,
    target: sessionTargetOf(session),
    permission: session.permission_mode,
    overrides: settings,
  });
}

/** Whether two configurations differ in what a run uses: model, runtime, mode, project, or permissions. */
export function configurationChanged(previous: SessionConfig, next: SessionConfig): boolean {
  return (
    previous.provider_id !== next.provider_id ||
    previous.model_id !== next.model_id ||
    (previous.runtime_id ?? null) !== (next.runtime_id ?? null) ||
    previous.mode !== next.mode ||
    previous.workspace_id !== next.workspace_id ||
    previous.permission_mode !== next.permission_mode
  );
}
