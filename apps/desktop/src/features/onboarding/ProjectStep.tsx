import { useState, type FormEvent } from "react";
import { Notice } from "@aidex/ui/components";
import { ArrowRightIcon } from "@aidex/ui/icons";
import { Button, SegmentedControl, Stack, TextField } from "@aidex/ui/primitives";
import { call } from "@aidex/client/rpc";
import { toAidexError } from "@aidex/client/errors";
import { usePreferences } from "../../app/providers/preferences";
import { useThreads } from "../../app/providers/threads";

/** A new project on the drive, which travels with it, or a folder of this computer. */
export function ProjectStep() {
  const preferences = usePreferences();
  const { refresh } = useThreads();
  const [source, setSource] = useState<"drive" | "host">("drive");
  const [name, setName] = useState("");
  const [path, setPath] = useState("");
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  const missing = source === "drive" ? !name.trim() : !path.trim();

  const submit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (missing || busy) return;
    setBusy(true);
    setError(undefined);
    try {
      const project =
        source === "drive"
          ? await call("workspace.create_drive", { name: name.trim() })
          : await call("workspace.add", { path: path.trim(), ...(name.trim() ? { name: name.trim() } : {}) });
      // The project exists from here on, whatever happens to selecting it: adding it again is refused.
      refresh();
      await call("workspace.select", { id_or_name: project.id });
      preferences.setWorkspaceId(project.id);
    } catch (caught) {
      setError(toAidexError(caught).message);
    } finally {
      setBusy(false);
    }
  };

  return (
    <form onSubmit={(event) => void submit(event)} noValidate>
      <Stack gap={4}>
        <SegmentedControl
          label="Where the project is"
          value={source}
          onValueChange={setSource}
          options={[
            { value: "drive", label: "New on the drive" },
            { value: "host", label: "Folder on this computer" },
          ]}
        />
        {source === "host" ? (
          <TextField
            label="Folder path"
            value={path}
            spellCheck={false}
            autoComplete="off"
            onChange={(event) => setPath(event.target.value)}
          />
        ) : null}
        <TextField
          label={source === "drive" ? "Project name" : "Project name (optional)"}
          value={name}
          autoComplete="off"
          onChange={(event) => setName(event.target.value)}
        />
        {error ? (
          <Notice tone="danger" role="alert">
            {error}
          </Notice>
        ) : null}
        <Button type="submit" variant="primary" size="lg" align="center" fullWidth disabled={missing || busy} trailing={<ArrowRightIcon />}>
          {busy ? "Adding…" : "Add project"}
        </Button>
      </Stack>
    </form>
  );
}
