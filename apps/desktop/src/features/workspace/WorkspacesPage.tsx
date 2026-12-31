import { useRef, useState } from "react";
import { AlertDialog, List, ListRow, Notice, PageHeader } from "@aidex/ui/components";
import { PageFrame } from "@aidex/ui/desktop";
import { Button, SearchField, Stack, Text } from "@aidex/ui/primitives";
import { call } from "@aidex/client/rpc";
import { toAidexError } from "@aidex/client/errors";
import type { Workspace } from "@aidex/client/dto/workspace";
import { readEmpty } from "../../hooks/emptyRead";
import { useRpc } from "../../hooks/useRpc";
import { firstControl, useRemovalFocus } from "../../hooks/useRemovalFocus";
import { useNavigation } from "../../app/providers/navigation";
import { usePreferences } from "../../app/providers/preferences";

export function WorkspacesPage() {
  const workspaces = useRpc("workspace.list");
  const { navigate } = useNavigation();
  const { setWorkspaceId } = usePreferences();
  const [query, setQuery] = useState("");
  const [error, setError] = useState<string>();
  // The remove confirmation; a failed remove is reported inside it.
  const [removing, setRemoving] = useState<Workspace>();
  const [removeBusy, setRemoveBusy] = useState(false);
  const [removeError, setRemoveError] = useState<string>();
  const items = (workspaces.data?.workspaces ?? []).filter((workspace) =>
    `${workspace.name} ${workspace.path}`
      .toLowerCase()
      .includes(query.toLowerCase()),
  );
  // After a remove, focus moves to the row that took its place, else to the page title.
  const titleRef = useRef<HTMLHeadingElement>(null);
  const listRef = useRef<HTMLUListElement>(null);
  const removalFocus = useRemovalFocus(
    items.map((workspace) => workspace.id),
    (index) => firstControl(listRef.current?.children[index]),
    () => titleRef.current,
  );
  const remove = async (workspace: Workspace) => {
    setRemoveBusy(true);
    setRemoveError(undefined);
    try {
      await call("workspace.remove", { id: workspace.id, delete_data: false });
      removalFocus.removed(workspace.id);
      setRemoving(undefined);
      workspaces.refetch();
    } catch (caught) {
      setRemoveError(toAidexError(caught).message);
    } finally {
      setRemoveBusy(false);
    }
  };
  const closeRemove = () => {
    if (removeBusy) return;
    setRemoving(undefined);
    setRemoveError(undefined);
  };
  return (
    <PageFrame width="default">
      <Stack gap={5}>
        <PageHeader
          titleRef={titleRef}
          title="Projects"
          description="Project folders on the drive and on this computer."
          actions={
            <Button
              variant="primary"
              onClick={() => navigate({ page: "workspace-create" })}
            >
              Add project
            </Button>
          }
        />
        <SearchField
          label="Search projects"
          placeholder="Search projects…"
          value={query}
          onChange={(event) => setQuery(event.target.value)}
        />
        {(error || workspaces.error) && (
          <Notice tone="danger">{error ?? workspaces.error?.message}</Notice>
        )}
        <List ref={listRef}>
          {items.map((workspace) => (
            <ListRow
              key={workspace.id}
              title={workspace.name}
              subtitle={workspace.path}
              meta={[workspace.kind.type, workspace.availability.state]}
              onSelect={() => {
                setWorkspaceId(workspace.id);
                void call("workspace.select", { id_or_name: workspace.id })
                  .then(() => navigate({ page: "workspace", id: workspace.id }))
                  .catch((caught) => setError(toAidexError(caught).message));
              }}
              trailing={
                <Button
                  variant="ghost"
                  aria-haspopup="dialog"
                  onClick={() => {
                    setRemoveError(undefined);
                    setRemoving(workspace);
                  }}
                >
                  Remove
                </Button>
              }
            />
          ))}
        </List>
        {readEmpty(workspaces, () => items) && (
          <Text tone="muted">
            {query ? "No projects match this search." : "No projects yet. Add one to start an agent task."}
          </Text>
        )}
      </Stack>
      <AlertDialog
        open={removing !== undefined}
        title={removing ? `Remove ${removing.name} from AiDEX?` : "Remove this project?"}
        description="AiDEX forgets this project. Its files are kept."
        confirmLabel="Remove"
        busy={removeBusy}
        error={removeError}
        onConfirm={() => removing && void remove(removing)}
        onClose={closeRemove}
        returnFocus={removalFocus.returnFocus}
      />
    </PageFrame>
  );
}
