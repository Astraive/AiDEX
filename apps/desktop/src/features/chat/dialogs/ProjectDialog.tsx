import { Dialog, Notice } from "@aidex/ui/components";
import { Button, Select, Stack, Text } from "@aidex/ui/primitives";
import { useNavigation } from "../../../app/providers/navigation";
import type { ThreadChanges } from "../thread/useThreadChanges";
import type { ThreadSetup } from "../thread/useThreadSetup";

type Props = { open: boolean; onClose: () => void; setup: ThreadSetup; changes: ThreadChanges; isDisabled: boolean };

/** The project whose files a thread knows and works on. */
export function ProjectDialog({ open, onClose, setup, changes, isDisabled }: Props) {
  const { navigate } = useNavigation();
  const { projects = [], projectsError, workspaceId } = setup;
  return (
    <Dialog open={open} title="Project context" onClose={onClose}>
      <Stack gap={4} align="stretch">
        {changes.error || projectsError ? (
          <Notice tone="danger" role="alert">
            {changes.error ?? `Projects could not be read: ${projectsError}`}
          </Notice>
        ) : null}
        <Select
          label="Project"
          disabled={isDisabled}
          value={workspaceId}
          options={[
            { value: "", label: "No project context" },
            ...projects.map(({ id, name, availability }) => ({
              value: id,
              label: name,
              disabled: availability.state !== "available",
            })),
          ]}
          onChange={(event) => void changes.chooseProject(event.target.value)}
        />
        <Text tone="muted">A chat does not need a project. Choose one to let it use the project&apos;s files.</Text>
        <Stack direction="row">
          <Button variant="ghost" onClick={() => navigate({ page: "workspace-create" })}>
            Add a workspace
          </Button>
        </Stack>
      </Stack>
    </Dialog>
  );
}
