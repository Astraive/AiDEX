import { useEffect, useRef, useState, type FormEvent } from "react";
import { Notice, PageHeader } from "@aidex/ui/components";
import { PageFrame } from "@aidex/ui/desktop";
import { Button, Stack } from "@aidex/ui/primitives";
import { ErrorKind, toAidexError } from "@aidex/client/errors";
import { call } from "@aidex/client/rpc";
import { useNavigation } from "../../app/providers/navigation";
import { useThreads } from "../../app/providers/threads";
import { useToast } from "../../app/providers/toast";
import { threadTitle } from "../../lib/threads";
import { CoreStatusNotice } from "../system/CoreStatusNotice";
import { LockedNotice } from "../system/LockedNotice";
import { moveThread } from "./moveThread";
import { changesBetween, EMPTY_DRAFT, problemsOf, type SpaceDraft } from "./spaceDraft";
import { SpaceIdentityFields, SpaceInstructionsField } from "./SpaceFields";
import { refusalOf, SPACE_PURPOSE, spaceProblem } from "./spaceText";

/** A new space, and with `route.id` the thread that moves into it. */
export function CreateSpacePage() {
  const { route, navigate, replace, back, canGoBack } = useNavigation();
  const { threads, spaces, refresh } = useThreads();
  const locked = spaces.error?.is(ErrorKind.vaultLocked) ?? false;
  const notify = useToast();
  const [draft, setDraft] = useState<SpaceDraft>(EMPTY_DRAFT);
  const [tried, setTried] = useState(false);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<{ message: string; field?: "name" }>();
  const thread = threads.items?.find(({ id }) => id === route.id);
  const problems = problemsOf(draft);
  // Whoever left while the space is being created stays where they are, and reads there what came of it.
  const here = useRef(false);
  useEffect(() => {
    here.current = true;
    return () => {
      here.current = false;
    };
  }, []);

  const change = (next: Partial<SpaceDraft>) => {
    setDraft((before) => ({ ...before, ...next }));
    setFailure(undefined);
  };
  const create = async (event: FormEvent) => {
    event.preventDefault();
    setTried(true);
    if (busy || Object.keys(problems).length) return;
    setBusy(true);
    setFailure(undefined);
    try {
      const space = await call("space.create", { ...changesBetween(EMPTY_DRAFT, draft), name: draft.name.trim() });
      // The space is there now, so a thread that cannot move is only worth a word.
      if (route.id) await moveThread({ id: route.id }, space.id).catch(({ message }: Error) => notify(message, "danger"));
      refresh();
      if (here.current) replace({ page: "space", id: space.id });
      else notify(`Created: ${space.name}`);
    } catch (caught) {
      const error = toAidexError(caught);
      if (!here.current) notify(`${draft.name.trim()} was not created: ${spaceProblem(error)}`, "danger");
      setFailure({
        message: spaceProblem(error),
        ...(refusalOf(error) === "name_taken" && { field: "name" as const }),
      });
      setBusy(false);
    }
  };

  return (
    <PageFrame width="narrow">
      <Stack gap={5}>
        <PageHeader title="New space" description={SPACE_PURPOSE} />
        <CoreStatusNotice requires="daemon" />
        {locked ? (
          <LockedNotice>Unlock the drive to create a space.</LockedNotice>
        ) : (
          <form onSubmit={(event) => void create(event)} noValidate aria-label="New space">
            <Stack gap={5}>
              {route.id ? (
                <Notice>{thread ? `“${threadTitle(thread)}”` : "The thread you chose"} moves into it.</Notice>
              ) : null}
              <SpaceIdentityFields
                draft={draft}
                onChange={change}
                error={failure?.field === "name" ? failure.message : tried ? problems.name : undefined}
              />
              <SpaceInstructionsField draft={draft} onChange={change} error={problems.instructions} />
              {failure && !failure.field ? (
                <Notice tone="danger" role="alert">
                  {failure.message}
                </Notice>
              ) : null}
              <Stack direction="row" gap={2} justify="end">
                <Button variant="ghost" disabled={busy} onClick={() => (canGoBack ? back() : navigate({ page: "spaces" }))}>
                  Cancel
                </Button>
                <Button type="submit" variant="primary" disabled={busy} focusableWhenDisabled>
                  {busy ? "Creating…" : "Create space"}
                </Button>
              </Stack>
            </Stack>
          </form>
        )}
      </Stack>
    </PageFrame>
  );
}
