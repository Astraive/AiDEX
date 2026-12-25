"use client";

import {
  createContext,
  useContext,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import {
  createToaster,
  Toast,
  ToastAction,
  ToastClose,
  ToastContent,
  ToastRegion as BaseToastRegion,
  ToastTitle,
} from "#components/ui/toast";
import { CheckCircleIcon, InfoIcon, XCircleIcon, XIcon } from "../../icons";

export type ToastTone = "info" | "success" | "danger";

export type ToastMessage = { id: string; message: string; tone?: ToastTone };

export type ToastRegionProps = {
  toasts: readonly ToastMessage[];
  onDismiss: (id: string) => void;
  dismissLabel?: string;
};

export type ToastProviderProps = {
  children?: ReactNode;
  /** Milliseconds a toast stays (default 5000); hovering, focusing or leaving the window pauses it. */
  timeout?: number;
  /** Toasts shown at once (default 3); one more closes the oldest for good. */
  limit?: number;
  dismissLabel?: string;
};

/** One thing to do about a toast while it shows, e.g. Undo. Pressing it closes the toast. */
export type ToastActionOption = { label: string; onAction: () => void };

export type ToastManager = {
  /** Shows a toast and returns its id. `danger` toasts are announced assertively. */
  notify: (message: string, tone?: ToastTone, action?: ToastActionOption) => string;
  dismiss: (id: string) => void;
};

const DEFAULT_TIMEOUT_MS = 5000;
const DEFAULT_LIMIT = 3;
const DEFAULT_DISMISS_LABEL = "Dismiss notification";

const TONES = {
  info: { type: "info", priority: "polite", icon: InfoIcon, color: "text-accent-text" },
  success: { type: "success", priority: "polite", icon: CheckCircleIcon, color: "text-(--aidex-color-success)" },
  danger: { type: "error", priority: "assertive", icon: XCircleIcon, color: "text-destructive" },
} as const;

const toneOf = (type: string | undefined) =>
  type === "error" ? TONES.danger : type === "success" ? TONES.success : TONES.info;

type Manager = ReturnType<typeof createToaster<string>>;

/**
 * Under the header bar at the end of the window, and growing down from there: what is pressed under time
 * pressure (Stop, Send, Approve, an installer's Continue) is at the bottom, and no toast may cover it.
 */
const REGION = "top-[calc(var(--aidex-topbar-height)+var(--aidex-space-3))] bottom-auto";
/** The vendored toast hangs from the bottom edge: this turns its stacking and its ways in and out around. */
const FROM_THE_TOP = [
  "top-0 bottom-auto origin-top rounded-xl",
  "[--offset-y:calc(var(--toast-offset,0px)+var(--toast-index)*var(--gap)+var(--toast-swipe-y,0px))]",
  "data-starting-style:[transform:translateX(calc(100%+2rem))_translateY(var(--offset-y))]",
  "[&[data-ending-style]:not([data-swipe-direction])]:[transform:translateX(calc(100%+2rem))_translateY(var(--offset-y))]",
].join(" ");

/** The rendered stack, newest nearest the corner and every message in full. F6 moves focus to it. */
function ToastList({ manager, limit, dismissLabel }: { manager: Manager; limit: number; dismissLabel: string }) {
  return (
    <BaseToastRegion toaster={manager} side="top" maxVisible={limit} expanded className={REGION}>
      {({ type }) => {
        const { icon: Icon, color } = toneOf(type);
        return (
          <Toast className={FROM_THE_TOP}>
            <ToastContent className="py-(--aidex-space-2) pr-(--aidex-space-2) pl-(--aidex-space-4)">
              <Icon className={`size-4 shrink-0 ${color}`} aria-hidden="true" />
              <ToastTitle className="min-w-0 flex-1 font-normal wrap-anywhere" />
              <ToastAction />
              <ToastClose aria-label={dismissLabel}>
                <XIcon aria-hidden="true" />
              </ToastClose>
            </ToastContent>
          </Toast>
        );
      }}
    </BaseToastRegion>
  );
}

const ToastManagerContext = createContext<ToastManager | null>(null);

/**
 * App-wide notifications: each stays `timeout` ms, pausing while hovered, focused or while the window is
 * in the background; `danger` ones are announced assertively; F6 jumps to them; Escape or a swipe right
 * or up dismisses one. Toasts sit above dialogs. Read `useToastManager()`.
 */
export function ToastProvider({
  children,
  timeout = DEFAULT_TIMEOUT_MS,
  limit = DEFAULT_LIMIT,
  dismissLabel = DEFAULT_DISMISS_LABEL,
}: ToastProviderProps) {
  const [manager] = useState(() => createToaster<string>());
  const api = useMemo<ToastManager>(
    () => ({
      notify: (message, tone = "info", action) => {
        const { type, priority } = TONES[tone];
        const id = manager(message, { type, priority, duration: timeout, action });
        // UI SDK would hold back the ones over the limit and show them later, after newer ones.
        for (const old of manager.toasts().slice(limit)) manager.dismiss(old.id);
        return id;
      },
      dismiss: (id) => manager.dismiss(id),
    }),
    [manager, timeout, limit],
  );
  return (
    <ToastManagerContext.Provider value={api}>
      {children}
      <ToastList manager={manager} limit={limit} dismissLabel={dismissLabel} />
    </ToastManagerContext.Provider>
  );
}

/** Shows and dismisses toasts; it must be called inside `ToastProvider`. */
export function useToastManager(): ToastManager {
  const api = useContext(ToastManagerContext);
  if (!api) throw new Error("useToastManager must be used inside ToastProvider");
  return api;
}

/**
 * Renders a list of toasts the owner keeps (adding, timing and removing them), e.g. the installer's.
 * It looks and behaves like `ToastProvider`'s toasts, but leaves the timing to the owner: closing
 * one (its button, Escape or a swipe) calls `onDismiss`.
 */
export function ToastRegion({ toasts, onDismiss, dismissLabel = DEFAULT_DISMISS_LABEL }: ToastRegionProps) {
  const [manager] = useState(() => createToaster<string>());
  const shown = useRef(new Set<string>());
  const onDismissRef = useRef(onDismiss);
  useLayoutEffect(() => {
    onDismissRef.current = onDismiss;
  });

  useEffect(() => {
    const ids = new Set(toasts.map((toast) => toast.id));
    for (const id of Array.from(shown.current)) {
      if (ids.has(id)) continue;
      shown.current.delete(id);
      manager.dismiss(id);
    }
    for (const { id, message, tone = "info" } of toasts) {
      if (shown.current.has(id)) continue;
      shown.current.add(id);
      const { type, priority } = TONES[tone];
      manager(message, {
        id,
        type,
        priority,
        duration: Infinity,
        onDismiss: () => {
          // Closed here rather than by the owner dropping it: tell the owner.
          if (shown.current.delete(id)) onDismissRef.current(id);
        },
      });
    }
  }, [toasts, manager]);

  return <ToastList manager={manager} limit={Math.max(DEFAULT_LIMIT, toasts.length)} dismissLabel={dismissLabel} />;
}
