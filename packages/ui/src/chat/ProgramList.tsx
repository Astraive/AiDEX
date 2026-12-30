import { shownName } from "./ApprovalText";

export type Program = {
  /** What it is, e.g. "Hook" or "MCP server". */
  kind: string;
  /** Where it comes from, such as the path of its file. */
  path: string;
  name?: string;
  /** The command line that starts it, or its address. */
  command?: string;
  /** What else to know about it, e.g. "12 files". */
  note?: string;
};

export type ProgramListProps = {
  /** Accessible name, e.g. "Files that would run". */
  label: string;
  programs: readonly Program[];
};

/**
 * What would run once someone allows it, one row each. Paths, names and commands are shown exactly, with
 * unseen characters as codes, because they come from whoever wrote the files.
 */
export function ProgramList({ label, programs }: ProgramListProps) {
  return (
    <ul role="list" aria-label={label} className="min-w-0 divide-y divide-(--aidex-color-border-subtle) rounded-lg border bg-popover">
      {programs.map(({ kind, path, name, command, note }) => (
        <li
          key={`${kind} ${path} ${name ?? ""} ${command ?? ""}`}
          className="flex min-w-0 flex-wrap items-baseline gap-x-3 gap-y-1 px-3 py-2 text-sm"
        >
          <span className="w-24 shrink-0 text-xs font-medium text-muted-foreground">{kind}</span>
          <span className="flex min-w-0 flex-1 basis-60 flex-col gap-1">
            <span className="min-w-0 font-mono text-(length:--aidex-text-code) wrap-anywhere text-foreground">
              {shownName(path)}
              {note ? <span className="font-sans text-xs text-muted-foreground"> {note}</span> : null}
            </span>
            {name || command ? (
              <span className="min-w-0 text-xs wrap-anywhere text-muted-foreground">
                {name ? shownName(name) : null}
                {name && command ? " runs " : null}
                {command ? <code className="font-mono text-foreground">{shownName(command)}</code> : null}
              </span>
            ) : null}
          </span>
        </li>
      ))}
    </ul>
  );
}
