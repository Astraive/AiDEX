import { useEffect, useId, useRef, useState, type ComponentPropsWithRef, type Key, type ReactNode } from "react";
import { cx } from "../../utils/cx";
import { TableBody, TableCaption, TableCell, TableHead, TableHeader, TableRow } from "../ui/table";

export type DataTableColumn<Row> = {
  /** Unique column id; also the row field shown when `render` is omitted. */
  key: string;
  header: ReactNode;
  /** `end` right-aligns the column and uses tabular figures, for numbers. */
  align?: "start" | "end";
  /** CSS width, e.g. "120px" or "30%". */
  width?: string;
  /** Renders the cell as a row header (`<th scope="row">`), typically the name column. */
  rowHeader?: boolean;
  render?: (row: Row, index: number) => ReactNode;
};

export type DataTableProps<Row> = Omit<ComponentPropsWithRef<"table">, "children"> & {
  columns: readonly DataTableColumn<Row>[];
  rows: readonly Row[];
  rowKey: (row: Row, index: number) => Key;
  /** Names the table for assistive technology. */
  caption?: ReactNode;
  /** Visually hides the caption when a nearby heading already names the table. */
  hideCaption?: boolean;
  /** Shown in place of rows when `rows` is empty. */
  emptyText?: ReactNode;
};

function defaultCell<Row>(row: Row, key: string): ReactNode {
  const value = (row as unknown as Record<string, unknown>)[key];
  return value == null ? "" : String(value);
}

/** Whether the box holds more than it shows sideways, so a keyboard needs to reach it to scroll. */
function useScrolls() {
  const ref = useRef<HTMLDivElement>(null);
  const [scrolls, setScrolls] = useState(false);
  useEffect(() => {
    const box = ref.current;
    if (!box) return;
    const measure = () => setScrolls(box.scrollWidth > box.clientWidth + 1);
    const observer = new ResizeObserver(measure);
    observer.observe(box);
    if (box.firstElementChild) observer.observe(box.firstElementChild);
    measure();
    return () => observer.disconnect();
  }, []);
  return [ref, scrolls] as const;
}

const HEAD =
  "border-border px-(--aidex-space-3) py-(--aidex-space-2) text-xs font-semibold tracking-wider text-muted-foreground uppercase select-none";
// Columns keep whole-word widths; a table that cannot fit scrolls inside the wrapper instead.
// Rows are ruled edge to edge, so focus rings stay inside the cell.
const CELL =
  "h-(--aidex-control-xl) px-(--aidex-space-3) py-(--aidex-space-2) text-left align-middle whitespace-normal wrap-break-word text-(--aidex-color-text-secondary) [&_:focus-visible]:-outline-offset-2";
const END = "text-right whitespace-nowrap tabular-nums";

/**
 * Semantic data table with muted headers, ruled rows, and an empty state. A table wider than its
 * container scrolls sideways inside its own wrapper instead of widening the page. With a caption,
 * the wrapper is a region named by it, and it takes focus while there is something to scroll to.
 */
export function DataTable<Row>({
  columns,
  rows,
  rowKey,
  caption,
  hideCaption = false,
  emptyText = "No data",
  className,
  ...props
}: DataTableProps<Row>) {
  const captionId = useId();
  const [wrapper, scrolls] = useScrolls();
  return (
    <div
      ref={wrapper}
      // Positioned, so the visually hidden caption anchors inside it.
      className="relative max-w-full overflow-x-auto"
      role={caption ? "region" : undefined}
      aria-labelledby={caption ? captionId : undefined}
      tabIndex={scrolls ? 0 : undefined}
    >
      <table data-slot="table" className={cx("w-full border-collapse text-(length:--aidex-text-label)", className)} {...props}>
        {caption ? (
          <TableCaption
            id={captionId}
            className={hideCaption ? "sr-only" : "mt-0 caption-top pb-(--aidex-space-3) text-left font-semibold text-foreground"}
          >
            {caption}
          </TableCaption>
        ) : null}
        <colgroup>
          {columns.map((column) => (
            <col key={column.key} style={column.width ? { width: column.width } : undefined} />
          ))}
        </colgroup>
        <TableHeader>
          <TableRow className="hover:bg-transparent">
            {columns.map((column) => (
              <TableHead key={column.key} scope="col" className={cx(HEAD, column.align === "end" && END)}>
                {column.header}
              </TableHead>
            ))}
          </TableRow>
        </TableHeader>
        <TableBody className="[&_tr:last-child]:border-b">
          {rows.length === 0 ? (
            <TableRow className="hover:bg-transparent">
              <TableCell colSpan={columns.length} className="px-(--aidex-space-5) py-(--aidex-space-10) text-center whitespace-normal text-muted-foreground">
                {emptyText}
              </TableCell>
            </TableRow>
          ) : (
            rows.map((row, index) => (
              <TableRow key={rowKey(row, index)} className="hover:bg-foreground/3">
                {columns.map((column) => {
                  const content = column.render ? column.render(row, index) : defaultCell(row, column.key);
                  const align = column.align === "end" && END;
                  return column.rowHeader ? (
                    <TableHead key={column.key} scope="row" className={cx(CELL, "font-medium text-foreground", align)}>
                      {content}
                    </TableHead>
                  ) : (
                    <TableCell key={column.key} className={cx(CELL, align)}>
                      {content}
                    </TableCell>
                  );
                })}
              </TableRow>
            ))
          )}
        </TableBody>
      </table>
    </div>
  );
}
