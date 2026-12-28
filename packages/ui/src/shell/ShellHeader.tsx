import type { ReactNode } from "react";
import { ChevronRightIcon } from "../icons/interface";

export type Crumb = { label: string; icon?: ReactNode; onSelect?: () => void };

export type ShellHeaderProps = {
  /** Icon buttons before the crumbs, e.g. the one that shows the sidebar. */
  start?: ReactNode;
  /** Where the page is, outermost first, e.g. the space and the project. */
  crumbs?: readonly Crumb[];
  /** Icon buttons at the end. */
  actions?: ReactNode;
};

/** The bar at the top of the main region. */
export function ShellHeader({ start, crumbs = [], actions }: ShellHeaderProps) {
  return (
    <header className="flex min-h-(--aidex-topbar-height) shrink-0 items-center gap-(--aidex-space-2) px-(--aidex-space-3) select-none">
      {start}
      {crumbs.length ? (
        <nav aria-label="Location" className="min-w-0 flex-1">
          <ol className="flex min-w-0 items-center gap-(--aidex-space-1) text-(length:--aidex-text-label) text-muted-foreground">
            {crumbs.map(({ label, icon, onSelect }, index) => (
              <li key={`${index}:${label}`} className="flex min-w-0 items-center gap-(--aidex-space-1)">
                {index ? <ChevronRightIcon className="size-3 shrink-0" /> : null}
                {onSelect ? (
                  <button
                    type="button"
                    className="flex min-w-0 cursor-pointer items-center gap-(--aidex-space-1-5) rounded-sm px-(--aidex-space-1) py-(--aidex-space-0-5) outline-none hover:bg-muted hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring [&_svg]:size-3.5 [&_svg]:shrink-0"
                    onClick={onSelect}
                  >
                    {icon}
                    <span className="truncate">{label}</span>
                  </button>
                ) : (
                  <span className="flex min-w-0 items-center gap-(--aidex-space-1-5) px-(--aidex-space-1) [&_svg]:size-3.5 [&_svg]:shrink-0">
                    {icon}
                    <span className="truncate">{label}</span>
                  </span>
                )}
              </li>
            ))}
          </ol>
        </nav>
      ) : (
        <div className="flex-1" />
      )}
      {actions ? <div className="flex shrink-0 items-center gap-(--aidex-space-1)">{actions}</div> : null}
    </header>
  );
}
