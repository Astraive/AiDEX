import type { HTMLAttributes } from "react";
import { cx } from "../utils/cx";
import styles from "./ResizeSeparator.module.css";
import type { WidthLimits } from "./shellLayout";

export type ResizeSeparatorProps = Omit<HTMLAttributes<HTMLDivElement>, "children" | "role"> & {
  label: string;
  /** The id of the region it resizes. */
  controls: string;
  value: number;
  limits: WidthLimits;
  active: boolean;
};

/**
 * A vertical separator over the left border of its container: a 12px hit area with a 2px line on hover,
 * focus or drag. `useResizeSeparator` gives it its behaviour.
 */
export function ResizeSeparator({ label, controls, value, limits, active, ...props }: ResizeSeparatorProps) {
  return (
    <div
      role="separator"
      aria-orientation="vertical"
      aria-label={label}
      aria-controls={controls}
      aria-valuenow={value}
      aria-valuemin={limits.min}
      aria-valuemax={limits.max}
      tabIndex={0}
      className={cx(styles.separator, active && styles.active)}
      {...props}
    />
  );
}
