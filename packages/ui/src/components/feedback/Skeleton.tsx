import type { ComponentPropsWithRef } from "react";
import { cx } from "../../utils/cx";
import { Skeleton as SkeletonBlock } from "../ui/skeleton";

export type SkeletonProps = Omit<ComponentPropsWithRef<"div">, "children"> & {
  /** Number of placeholder rows. */
  lines?: number;
};

/**
 * Placeholder rows while content loads. It is decorative, so whatever shows it says "Loading" to
 * screen readers, as `AsyncView` does.
 */
export function Skeleton({ lines = 3, className, ...props }: SkeletonProps) {
  const count = Number.isFinite(lines) ? Math.max(1, Math.floor(lines)) : 1;
  return (
    <div aria-hidden="true" className={cx("flex min-w-0 flex-col gap-(--aidex-space-3)", className)} {...props}>
      {Array.from({ length: count }, (_, index) => (
        <SkeletonBlock
          key={index}
          // A shorter last row reads as text rather than as a box.
          className={cx("h-(--aidex-row-sm) w-full motion-reduce:animate-none", count > 1 && index === count - 1 && "w-3/5")}
        />
      ))}
    </div>
  );
}
