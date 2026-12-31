import { useEffect, useRef, useState } from "react";
import { toAidexError } from "@aidex/client/errors";
import { call, subscribe } from "@aidex/client/rpc";
import { cursorUnusable, reconnectDelay, streamStep } from "../../hooks/sessionEvents";
import { useAidexStatus } from "../../hooks/useAidexStatus";

/** What changes a list of threads, projects or spaces: their own changes, and runs that start, wait or end. */
const KINDS = ["conversation", "task", "run.interrupted", "approval", "workspace", "space"];
/** Events arrive in bursts (a run that starts is several); one read covers a burst. */
const REFRESH_DELAY_MS = 150;
/** A stream that stayed up this long resets the reconnect backoff. */
const STABLE_STREAM_MS = 10_000;

/**
 * Follows changes to any thread, project or space of the drive, also those made in another window or by the
 * CLI. `onChange` gets the event types of a burst; it is empty when changes may have been missed (the
 * first connection, and history that expired while the stream was down). Returns whether the stream
 * is up; while it is not, the caller has to poll. An older Core that does not know a kind refuses the
 * subscription, so it is polled for good.
 */
export function useThreadUpdates(onChange: (types: ReadonlySet<string>) => void): boolean {
  const { connectionKey, daemonRunning } = useAidexStatus();
  const [live, setLive] = useState(false);
  const onChangeRef = useRef(onChange);
  onChangeRef.current = onChange;

  useEffect(() => {
    if (!daemonRunning) return;
    let cancelled = false;
    let cursor: number | undefined;
    let failures = 0;
    let retry: ReturnType<typeof setTimeout> | undefined;
    let burst: ReturnType<typeof setTimeout> | undefined;
    let types = new Set<string>();
    let release: (() => Promise<void>) | undefined;

    const changed = (type?: string) => {
      if (type) types.add(type);
      burst ??= setTimeout(() => {
        burst = undefined;
        const seen = types;
        types = new Set();
        onChangeRef.current(seen);
      }, REFRESH_DELAY_MS);
    };
    const reconnect = () => {
      if (cancelled || retry) return;
      release = undefined;
      setLive(false);
      retry = setTimeout(() => {
        retry = undefined;
        void connect();
      }, reconnectDelay(failures));
      failures += 1;
    };
    const connect = async () => {
      let ended = false;
      let openedAt = 0;
      try {
        if (cursor === undefined) {
          cursor = (await call("events.latest")).latest_cursor;
          changed();
        }
        if (cancelled) return;
        const subscription = await subscribe(
          "events.subscribe",
          { after: cursor, filter: { kinds: KINDS } },
          {
            onData: (data, method) => {
              if (cancelled || cursor === undefined) return;
              const step = streamStep(method, data, cursor, () => true);
              if (step.kind === "event" || step.kind === "watermark") cursor = step.cursor;
              if (step.kind === "event") changed(step.envelope.event.type);
              if (step.kind === "error" && step.expired) cursor = undefined;
            },
            onEnd: () => {
              ended = true;
              if (openedAt && Date.now() - openedAt >= STABLE_STREAM_MS) failures = 0;
              reconnect();
            },
          },
        );
        if (cancelled) {
          await subscription.unsubscribe();
          return;
        }
        if (ended) return;
        openedAt = Date.now();
        release = subscription.unsubscribe;
        setLive(true);
      } catch (caught) {
        if (cursorUnusable(toAidexError(caught).data)) cursor = undefined;
        reconnect();
      }
    };

    void connect();
    return () => {
      cancelled = true;
      clearTimeout(retry);
      clearTimeout(burst);
      setLive(false);
      void release?.().catch(() => undefined);
    };
  }, [daemonRunning, connectionKey]);

  return live && daemonRunning;
}
