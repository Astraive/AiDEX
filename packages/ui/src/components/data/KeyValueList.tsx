import type { ComponentPropsWithRef, ReactNode } from "react";
import { cx } from "../../utils/cx";

export type KeyValueItem = {
  label: ReactNode;
  value: ReactNode;
};

export type KeyValueListProps = Omit<ComponentPropsWithRef<"dl">, "children"> & {
  items: readonly KeyValueItem[];
};

/** Ruled label/value rows, e.g. detected environment or snapshot details. */
export function KeyValueList({ items, className, ...props }: KeyValueListProps) {
  return (
    <dl className={cx("min-w-0 text-sm", className)} {...props}>
      {items.map((item, index) => (
        // Items are positional and usually static, so the index is a stable key.
        <div
          key={index}
          className="flex min-h-(--aidex-control-lg) flex-wrap items-center justify-between gap-x-(--aidex-space-4) gap-y-(--aidex-space-0-5) border-b border-border px-(--aidex-space-1) py-(--aidex-space-1-5) transition-colors last:border-b-0 hover:bg-foreground/3 [&_:focus-visible]:-outline-offset-2"
        >
          <dt className="max-w-full wrap-break-word">{item.label}</dt>
          <dd className="ml-auto inline-flex min-w-0 items-center justify-end gap-(--aidex-space-2) text-right wrap-anywhere text-muted-foreground">
            {item.value}
          </dd>
        </div>
      ))}
    </dl>
  );
}
