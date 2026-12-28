import type { ReactNode } from "react";
import { ToastProvider as UiToastProvider, useToastManager, type ToastManager } from "@aidex/ui/components";

/**
 * App-wide notifications, each with at most one action such as Undo. Toasts stay five seconds, pause
 * while hovered, focused or in the background, and F6 reaches them.
 */
export function ToastProvider({ children }: { children: ReactNode }) {
  return <UiToastProvider>{children}</UiToastProvider>;
}

export function useToast(): ToastManager["notify"] {
  return useToastManager().notify;
}
