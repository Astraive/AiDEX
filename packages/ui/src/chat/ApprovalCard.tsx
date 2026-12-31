"use client";

import { cn } from "cn";
import { useCallback, useEffect, useId, useLayoutEffect, useRef, useState, type KeyboardEvent, type SyntheticEvent } from "react";
import { Button } from "#components/ui/button";
import { AlertTriangleIcon, CheckIcon, HistoryIcon, LoaderIcon, ShieldIcon, XCircleIcon } from "../icons";
import { isBehindLayer } from "../primitives/openLayers";
import { builtInColors } from "../themes/builtInColors";
import { formatDateTime, toDate } from "../utils/format";
import { isWriting } from "../utils/writing";
import { approvalBlock, pressCounts, pressStart, sameContent, SCOPE, type ApprovalScope, type ApprovalStatus } from "./approval";
import { ApprovalFiles, type ApprovalFile } from "./ApprovalFiles";
import { ExactText, RequestBody, shownName, shownText } from "./ApprovalText";
import { formatCountdown } from "./format";
import { ToolTrace } from "./ToolTrace";

export type { ApprovalFile } from "./ApprovalFiles";

export type ApprovalSection = {
  /** What it is, e.g. "Command", "Folder" or "Address". */
  title: string;
  /** Exactly as it would be used. */
  text: string;
  /** Text for people, such as a commit message, where a wide space is only a space and gets no code. */
  prose?: boolean;
};

/**
 * Text only, and no `className` or `style`: what a request says must not change how the card looks. The card
 * wraps all of it and writes characters that cannot be seen as codes, so callers pass it as it came.
 */
export type ApprovalCardProps = {
  /** Identifies the request. Another id starts the card over, including the pause before it can be pressed. */
  requestId: string;
  /** What would happen, e.g. "Run a command". */
  action: string;
  /** Who asks, e.g. "OMP". */
  requester?: string;
  /** What it can do, in plain words, e.g. "It runs on this computer and can change files." */
  effect: string;
  /** Tells requests for the same action apart where several are listed, e.g. a run. Part of the names of the buttons. */
  context?: string;
  /** The project it would happen in. */
  workspace?: { name: string; path?: string };
  scope: ApprovalScope;
  /** When the request stops being valid. */
  expiresAt?: Date | string | number;
  /** What the decision depends on: the command, its input, where a push goes. */
  sections?: readonly ApprovalSection[];
  /**
   * The files it would change. Nobody can approve before every change is on the page, also when the files
   * change while the card is open.
   */
  files?: readonly ApprovalFile[];
  /** Short facts, e.g. "Network" and "Can reach the internet". */
  details?: readonly { label: string; value: string }[];
  /** What makes the request riskier than it reads. They stay right above the buttons, however long the request is. */
  warnings?: readonly string[];
  /** The whole request as it was sent, behind "Raw request". Open it when the rest leaves something out. */
  raw?: { text: string; open?: boolean };
  /** False when a part of the request is missing here. It can then be denied, not approved. */
  complete?: boolean;
  /**
   * Set while a part of the request is still to come, with the reason in plain words. It can then be denied,
   * not approved. `onRetry` offers to ask for the rest again.
   */
  missing?: { reason: string; onRetry?: () => void; retrying?: boolean };
  status?: ApprovalStatus;
  /** Why nobody can answer any more, e.g. "The agent stopped, so this request is no longer valid." */
  unavailable?: string;
  /** An answer is on its way. */
  busy?: boolean;
  /** Why the last answer was not accepted. */
  error?: string;
  /**
   * Moves the focus to Deny when the card appears, unless the reader is in the middle of a text, in an open
   * dialog or in a menu. Default true.
   */
  autoFocus?: boolean;
  onApprove: () => void;
  onDeny: () => void;
};

/** Milliseconds until `at`, updated every second; null without an end. */
function useTimeLeft(at: number | undefined): number | null {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (at === undefined) return;
    setNow(Date.now());
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, [at]);
  return at === undefined ? null : at - now;
}

const HOUR = 60 * 60 * 1000;

function Expiry({ at, left }: { at: number; left: number }) {
  if (left <= 0) return <>Expired</>;
  return <>{left > HOUR ? `Expires ${formatDateTime(new Date(at))}` : `Expires in ${formatCountdown(left)}`}</>;
}

/** A number that goes up when `value` says something else. The same content in a new object keeps it. */
function useVersion(value: unknown): number {
  const [known, setKnown] = useState({ value, version: 0 });
  if (sameContent(known.value, value)) return known.version;
  const next = { value, version: known.version + 1 };
  setKnown(next);
  return next.version;
}

/**
 * Tells whether a press on a button counts, given when it started. The pause starts when the button can be
 * used and has been on screen for a frame, so a slow or hidden window does not use it up. It starts over with
 * another `version` of what the button is about, and after every press.
 */
function usePause(usable: boolean, version: number): (startedAt: number) => boolean {
  const since = useRef<number>(undefined);
  // Before the next event, so no press falls between the new content and its pause.
  useLayoutEffect(() => {
    since.current = undefined;
    if (!usable) return;
    let frame = requestAnimationFrame(() => {
      frame = requestAnimationFrame(() => {
        since.current = performance.now();
      });
    });
    return () => cancelAnimationFrame(frame);
  }, [usable, version]);
  return (startedAt) => {
    if (!pressCounts(startedAt, since.current)) return false;
    since.current = performance.now();
    return true;
  };
}

/**
 * A request that needs a person's decision: what would happen, where, how far the approval reaches and
 * until when, with the command and the changes in full and the warnings above the buttons. Deny comes first and takes the focus. Presses that
 * start in the first 300 ms are ignored, so a key meant for something else decides nothing, and Approve waits
 * again when the request says something new. The card always has the colors AiDEX ships, whatever theme is on.
 */
export function ApprovalCard(props: ApprovalCardProps) {
  return <Request key={props.requestId} {...props} />;
}

function Request({
  action,
  requester,
  effect,
  context,
  workspace,
  scope,
  expiresAt,
  sections = [],
  files = [],
  details = [],
  warnings = [],
  raw,
  complete = true,
  missing,
  status = "pending",
  unavailable,
  busy = false,
  error,
  autoFocus = true,
  onApprove,
  onDeny,
}: ApprovalCardProps) {
  const titleId = useId();
  const effectId = useId();
  const blockId = useId();
  const warningId = useId();
  const denyRef = useRef<HTMLButtonElement>(null);
  const filesVersion = useVersion(files);
  const [shownVersion, setShownVersion] = useState<number>();
  const changesShown = files.length === 0 || shownVersion === filesVersion;
  const markShown = useCallback(() => setShownVersion(filesVersion), [filesVersion]);
  const version = useVersion({ action, requester, effect, context, workspace, scope, sections, files, details, warnings, raw: raw?.text });

  const end = toDate(expiresAt)?.getTime();
  const left = useTimeLeft(status === "pending" ? end : undefined);
  const expired = status === "expired" || (left !== null && left <= 0);
  const block = approvalBlock({ expired, complete, missing: missing !== undefined, changesShown });
  const open = status === "pending" && unavailable === undefined;

  const canDeny = open && !busy;
  const canApprove = canDeny && block === null;
  // Denying is safe whatever the request says by now.
  const denyCounts = usePause(canDeny, 0);
  const approveCounts = usePause(canApprove, version);

  // A click comes when the mouse or the space bar is let go. What counts is when it went down.
  const pressedAt = useRef<number>(undefined);
  const startPress = (event: SyntheticEvent) => {
    pressedAt.current = pressStart(event.timeStamp, performance.now());
  };
  /** When the press behind a click started. A click without one, as from a screen reader, starts as it comes. */
  const takePress = (event: SyntheticEvent): number => {
    const startedAt = pressedAt.current ?? pressStart(event.timeStamp, performance.now());
    pressedAt.current = undefined;
    return startedAt;
  };

  const focusFirst = useRef(autoFocus && open);
  useLayoutEffect(() => {
    const deny = denyRef.current;
    if (focusFirst.current && deny && !isWriting() && !isBehindLayer(deny)) deny.focus({ preventScroll: true });
    focusFirst.current = false;
  }, []);

  // Getting the rest takes "Try again" away, and the focus with it.
  const retried = useRef(false);
  useEffect(() => {
    if (missing?.onRetry) return;
    if (retried.current && document.activeElement === document.body) denyRef.current?.focus({ preventScroll: true });
    retried.current = false;
  }, [missing?.onRetry]);

  const startKeyPress = (event: KeyboardEvent) => {
    if (event.key !== "Enter" && event.key !== " ") return;
    // A key that is held down, perhaps since before the card appeared, is not a decision.
    if (event.repeat) event.preventDefault();
    else startPress(event);
  };

  const title = shownText(action);
  const origin = context === undefined ? null : shownName(context);
  const subject = origin === null ? title : `${title} (${origin})`;
  const facts = [
    ...(workspace
      ? [
          { label: "Project", value: shownName(workspace.name) },
          ...(workspace.path ? [{ label: "Folder", value: shownName(workspace.path) }] : []),
        ]
      : []),
    ...(origin === null ? [] : [{ label: "Asked in", value: origin }]),
    { label: "Applies to", value: SCOPE[scope].reach },
    ...details.map(({ label, value }) => ({ label: shownText(label), value: shownText(value) })),
  ];

  const request = (
    <>
      <dl className="grid min-w-0 grid-cols-[auto_minmax(0,1fr)] gap-x-4 gap-y-1 text-sm">
        {facts.map((fact, index) => (
          <div key={index} className="contents">
            <dt className="text-muted-foreground">{fact.label}</dt>
            <dd className="wrap-anywhere whitespace-break-spaces text-foreground">{fact.value}</dd>
          </div>
        ))}
      </dl>
      {sections.map((section, index) => (
        <ExactText
          key={index}
          title={shownText(section.title)}
          text={section.prose ? shownText(section.text) : shownName(section.text)}
        />
      ))}
      <ApprovalFiles key={filesVersion} files={files} onAllShown={markShown} />
      {raw !== undefined ? (
        <ToolTrace label="Raw request" defaultExpanded={raw.open}>
          <ExactText title="As it was sent" text={shownText(raw.text)} />
        </ToolTrace>
      ) : null}
    </>
  );

  const warned =
    warnings.length > 0 ? (
      <div id={warningId} className="flex min-w-0 flex-col gap-2 text-warning">
        {warnings.map((warning, index) => (
          <p key={index} className="flex min-w-0 items-start gap-2">
            <AlertTriangleIcon size={16} className="mt-0.5 shrink-0" />
            <span className="min-w-0 wrap-anywhere">
              <span className="sr-only">Warning: </span>
              {shownText(warning)}
            </span>
          </p>
        ))}
      </div>
    ) : null;

  if (status !== "pending") {
    const approved = status === "approved";
    return (
      <div {...builtInColors} className="rounded-md bg-background">
        <ToolTrace
          icon={approved ? <CheckIcon /> : status === "denied" ? <XCircleIcon /> : <HistoryIcon />}
          // On as many lines as it needs, like in the open card.
          label={<span className="wrap-anywhere whitespace-break-spaces">{title}</span>}
          trailing={
            <span className={approved ? "font-medium text-success" : "font-medium text-muted-foreground"}>
              {approved ? SCOPE[scope].approved : status === "denied" ? "Denied" : "Expired"}
            </span>
          }
        >
          <div className="flex min-w-0 flex-col gap-3">
            {request}
            {warned}
          </div>
        </ToolTrace>
      </div>
    );
  }

  const blockText =
    block === "expired"
      ? "This request expired. Ask again if you still want it."
      : block === "incomplete"
        ? "This request is too large to show completely. Deny it, or ask for a smaller action."
        : block === "missing"
          ? shownText(missing!.reason)
          : null;
  const waiting = block === "missing" && !missing!.onRetry;

  return (
    <div
      role="group"
      aria-labelledby={titleId}
      aria-describedby={effectId}
      data-slot="approval-card"
      {...builtInColors}
      className="flex w-full min-w-0 flex-col gap-3 rounded-xl border border-warning/40 bg-card p-4 text-sm text-foreground"
    >
      <div className="flex min-w-0 items-start gap-2.5">
        <ShieldIcon size={20} className="shrink-0 text-warning" />
        <div className="min-w-0 flex-1">
          <h3 id={titleId} className="font-semibold wrap-anywhere whitespace-break-spaces">
            <span className="sr-only">Approval needed: </span>
            {title}
            {origin === null ? null : <span className="sr-only"> ({origin})</span>}
          </h3>
          <p id={effectId} className="mt-0.5 wrap-anywhere text-muted-foreground">
            {requester ? `${shownText(requester)} asks for this. ` : null}
            {shownText(effect)}
          </p>
        </div>
        {end !== undefined && left !== null ? (
          <p className={cn("shrink-0 text-xs font-medium tabular-nums", left < 60_000 ? "text-warning" : "text-muted-foreground")}>
            <Expiry at={end} left={left} />
          </p>
        ) : null}
      </div>
      <RequestBody>{request}</RequestBody>
      {warned}
      {error !== undefined ? (
        <p role="alert" className="wrap-anywhere text-destructive">
          {shownText(error)}
        </p>
      ) : null}
      {unavailable !== undefined ? (
        <p role="status" className="wrap-anywhere text-muted-foreground">
          {shownText(unavailable)}
        </p>
      ) : (
        <div
          className="flex flex-wrap items-center justify-end gap-2"
          onPointerDownCapture={startPress}
          onKeyDownCapture={startKeyPress}
        >
          {blockText ? (
            <p
              id={blockId}
              role={block === "missing" ? "status" : undefined}
              className={cn("mr-auto min-w-0 flex-1 basis-60 wrap-anywhere", waiting ? "text-muted-foreground" : "text-warning")}
            >
              {blockText}
            </p>
          ) : null}
          {block === "missing" && missing!.onRetry ? (
            <Button
              variant="ghost"
              disabled={missing!.retrying}
              focusableWhenDisabled
              className="aria-disabled:opacity-50"
              onClick={() => {
                retried.current = true;
                missing!.onRetry!();
              }}
            >
              {missing!.retrying ? <LoaderIcon className="animate-spin motion-reduce:animate-none" /> : null}
              Try again
            </Button>
          ) : null}
          <Button
            ref={denyRef}
            variant="outline"
            aria-label={`Deny: ${subject}`}
            disabled={!canDeny}
            focusableWhenDisabled
            className="aria-disabled:opacity-50"
            onClick={(event) => denyCounts(takePress(event)) && onDeny()}
          >
            Deny
          </Button>
          <Button
            aria-label={`${SCOPE[scope].approve}: ${subject}`}
            aria-describedby={[blockText && blockId, warned && warningId].filter(Boolean).join(" ") || undefined}
            disabled={!canApprove}
            focusableWhenDisabled
            className="aria-disabled:opacity-50"
            onClick={(event) => canApprove && approveCounts(takePress(event)) && onApprove()}
          >
            {busy ? <LoaderIcon className="animate-spin motion-reduce:animate-none" /> : null}
            {SCOPE[scope].approve}
          </Button>
        </div>
      )}
    </div>
  );
}
