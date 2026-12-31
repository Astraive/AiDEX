import type { CSSProperties, ReactNode, Ref } from "react";
import { SpaceIcon } from "./SpaceIcon";
import { spaceColorOf, type SpaceLook } from "./spaceLook";

export type SpaceHeaderProps = SpaceLook & {
  name: string;
  /** Under the name: what a space is for, or what this one holds. */
  description?: ReactNode;
  /** Beside the name, e.g. a `Badge` that says it is archived. */
  status?: ReactNode;
  /** Buttons and the space's menu, at the end of the row. */
  actions?: ReactNode;
  /** Lets the page move the focus to its title; the title takes it only from a script. */
  titleRef?: Ref<HTMLHeadingElement>;
};

/** The top of a space's page: its icon on a tile in its color, and its name as the page title. */
export function SpaceHeader({ icon, color, name, description, status, actions, titleRef }: SpaceHeaderProps) {
  return (
    <header className="flex min-w-0 flex-wrap items-start gap-x-(--aidex-space-4) gap-y-(--aidex-space-3)">
      <div className="flex min-w-0 flex-[1_1_20rem] items-start gap-(--aidex-space-3)">
        <span
          aria-hidden="true"
          style={{ "--space-color": spaceColorOf(color) } as CSSProperties}
          className="grid size-10 shrink-0 place-items-center rounded-(--aidex-radius-lg) border border-[color-mix(in_srgb,var(--space-color)_32%,transparent)] bg-[color-mix(in_srgb,var(--space-color)_14%,transparent)]"
        >
          <SpaceIcon icon={icon} color={color} />
        </span>
        <div className="flex min-w-0 flex-col gap-(--aidex-space-1)">
          <div className="flex min-h-10 min-w-0 flex-wrap items-center gap-x-(--aidex-space-2) gap-y-(--aidex-space-1)">
            <h1
              ref={titleRef}
              tabIndex={-1}
              dir="auto"
              className="min-w-0 font-(family-name:--aidex-font-display) text-(length:--aidex-text-xl) leading-tight font-semibold tracking-tight outline-none wrap-anywhere"
            >
              {name}
            </h1>
            {status}
          </div>
          {description ? <p className="text-sm text-pretty text-muted-foreground">{description}</p> : null}
        </div>
      </div>
      {actions ? <div className="flex min-h-10 shrink-0 flex-wrap items-center gap-(--aidex-space-2)">{actions}</div> : null}
    </header>
  );
}
