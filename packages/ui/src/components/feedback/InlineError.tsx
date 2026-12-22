import type { ComponentPropsWithRef, ReactNode } from "react";
import { RefreshIcon } from "../../icons/interface";
import { Button } from "../../primitives/Button";
import { cx } from "../../utils/cx";
import { Notice } from "./Notice";

export type InlineErrorProps = Omit<ComponentPropsWithRef<"div">, "role"> & {
  /** What went wrong, in plain words. */
  children: ReactNode;
  /** Adds a retry button. */
  onRetry?: () => void;
  retryLabel?: string;
  /** The retry is running: its button stays focusable and cannot start another. */
  retrying?: boolean;
};

/** An error beside the thing it belongs to, such as above a list that could not be refreshed. */
export function InlineError({ children, onRetry, retryLabel = "Try again", retrying = false, className, ...props }: InlineErrorProps) {
  return (
    <div role="alert" className={cx("flex min-w-0 flex-wrap items-center gap-(--aidex-space-3)", className)} {...props}>
      <Notice tone="danger" className="w-auto flex-[1_1_12rem]">
        {children}
      </Notice>
      {onRetry ? (
        <Button size="sm" icon={<RefreshIcon />} onClick={onRetry} disabled={retrying} focusableWhenDisabled>
          {retryLabel}
        </Button>
      ) : null}
    </div>
  );
}
