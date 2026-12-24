import { useEffect, useState } from "react";
import type { SessionSummary } from "@aidex/client/dto/sessions";
import { call } from "@aidex/client/rpc";
import { useAidexStatus } from "../../hooks/useAidexStatus";
import { isWorking } from "../../lib/threads";

const NONE: ReadonlyMap<string, number> = new Map();

/** The first run a thread has under way is the one the user started; the others are its children. */
async function readRunStarts(working: ReadonlySet<string>): Promise<ReadonlyMap<string, number>> {
  const { runs } = await call("execution.status");
  const active = runs.filter((run) => working.has(run.session_id) && isWorking({ ...run, locked: false }));
  const starts = new Map<string, number>();
  for (const run of await Promise.all(active.map(({ id }) => call("run.get", { id })))) {
    starts.set(run.session_id, Math.min(run.created_at, starts.get(run.session_id) ?? Infinity));
  }
  return starts;
}

/**
 * When the run of each working thread began, by thread id. A list of threads does not say, so it is
 * asked once for each change of what works; `version` changes when a run started. A failed read only
 * leaves the time out.
 */
export function useRunStarts(threads: readonly SessionSummary[] | undefined, version: number): ReadonlyMap<string, number> {
  const { connectionKey } = useAidexStatus();
  const [starts, setStarts] = useState(NONE);
  const working = (threads ?? [])
    .filter(isWorking)
    .map(({ id }) => id)
    .sort()
    .join("\n");
  useEffect(() => {
    if (!working) {
      setStarts(NONE);
      return;
    }
    let current = true;
    readRunStarts(new Set(working.split("\n"))).then(
      (read) => current && setStarts(read),
      () => undefined,
    );
    return () => {
      current = false;
    };
  }, [working, version, connectionKey]);
  return starts;
}
