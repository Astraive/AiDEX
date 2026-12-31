import { KeyValueList, SettingsSection, SpaceInstructions } from "@aidex/ui/components";
import { PencilIcon } from "@aidex/ui/icons";
import { IconButton, Stack, Text } from "@aidex/ui/primitives";
import type { Space } from "@aidex/client/dto/spaces";
import { useThreads } from "../../app/providers/threads";
import { useProviderCatalog } from "../model-manager/catalog/ProviderCatalog";
import { describeModelKey } from "./describeModelKey";
import { defaultModelKey } from "./spaceDraft";
import { INSTRUCTIONS_UNUSED } from "./spaceText";

const MODES = { chat: "Chat", plan: "Plan", agent: "Agent" };

/** What the threads of the space share, in short. */
export function SpaceOverview({ space, onEdit }: { space: Space; onEdit: () => void }) {
  const { projects } = useThreads();
  const catalog = useProviderCatalog();
  const { defaults, instructions, workspace_ids } = space;
  const modelKey = defaultModelKey(defaults);
  const edit = (what: string) => (
    <IconButton size="sm" label={`Edit ${what}`} icon={<PencilIcon />} onClick={onEdit} />
  );
  return (
    <Stack gap={4}>
      <SettingsSection title="Instructions" titleLevel={2} actions={edit("instructions")}>
        {instructions.trim() ? (
          <>
            <SpaceInstructions text={instructions} />
            <Text variant="label" tone="muted">
              {INSTRUCTIONS_UNUSED}
            </Text>
          </>
        ) : (
          <Text tone="muted">None yet.</Text>
        )}
      </SettingsSection>
      <SettingsSection title="New threads start with" titleLevel={2} actions={edit("defaults")}>
        <KeyValueList
          items={[
            { label: "Mode", value: defaults.mode ? MODES[defaults.mode] : "Chat" },
            { label: "Model", value: modelKey ? describeModelKey(modelKey, catalog) : "App default" },
          ]}
        />
      </SettingsSection>
      <SettingsSection title="Linked projects" titleLevel={2} actions={edit("linked projects")}>
        {workspace_ids.length ? (
          <KeyValueList
            items={workspace_ids.map((id) => {
              const project = projects.items?.find((one) => one.id === id);
              if (!project) return { label: projects.items ? "Removed project" : "Project", value: null };
              return { label: project.name, value: project.availability.state === "available" ? null : "Unavailable" };
            })}
          />
        ) : (
          <Text tone="muted">None yet.</Text>
        )}
      </SettingsSection>
    </Stack>
  );
}
