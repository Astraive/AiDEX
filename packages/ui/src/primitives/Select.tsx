"use client";

import { cn } from "cn";
import {
  useContext,
  useEffect,
  useImperativeHandle,
  useLayoutEffect,
  useRef,
  useState,
  type ComponentPropsWithRef,
  type HTMLAttributes,
} from "react";
import {
  Select as BaseSelect,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "#components/ui/select";
import { createSelectChangeEvent } from "./changeEvent";
import { FieldShell, useFieldIds } from "./FieldShell";
import { PopupColors } from "./popupColors";
import { ignoreHeldKey, returnFocusTo } from "./returnFocus";

export type SelectOption = { value: string; label: string; disabled?: boolean };

export type SelectProps = Omit<ComponentPropsWithRef<"select">, "children" | "size"> & {
  label: string;
  labelVisibility?: "visible" | "hidden";
  options: readonly SelectOption[];
  hint?: string;
  /** `field` matches text fields; `ghost` is a borderless inline picker (e.g. a model switcher in a toolbar). */
  variant?: "field" | "ghost";
  /** Applied to the outer wrapper, not the trigger. */
  className?: string;
  /** Called with the chosen value, after `onChange`. */
  onValueChange?: (value: string) => void;
};

/** What a `ref` to the Select reaches: the parts of a `<select>` callers use. */
type SelectHandle = Pick<HTMLSelectElement, "focus" | "blur" | "value" | "name">;

/** Plain props a `<select>` caller may set that mean the same on the trigger button. */
const TRIGGER_PROPS = new Set(["title", "autoFocus", "tabIndex", "style", "onFocus", "onBlur", "onKeyDown"]);

/** Props passed through to the trigger: ARIA and data attributes, plus the plain ones above. */
function passThrough(props: Record<string, unknown>): HTMLAttributes<HTMLButtonElement> {
  const result: Record<string, unknown> = {};
  for (const [key, value] of Object.entries(props)) {
    if (key.startsWith("aria-") || key.startsWith("data-") || TRIGGER_PROPS.has(key)) result[key] = value;
  }
  return result as HTMLAttributes<HTMLButtonElement>;
}

const VARIANTS = {
  field: { size: "default", className: "w-full px-(--aidex-control-pad-x)" },
  ghost: {
    size: "sm",
    className:
      "w-auto max-w-full border-transparent px-(--aidex-space-2) text-(length:--aidex-text-label) text-(--aidex-color-text-secondary) hover:bg-muted hover:text-foreground aria-expanded:bg-muted aria-expanded:text-foreground dark:bg-transparent dark:hover:bg-muted",
  },
} as const;

/**
 * A select drawn with AiDEX tokens instead of the platform's list: arrow keys, Home/End, typeahead and
 * Enter work, the open list lines the chosen option up with the trigger, and a press outside only
 * closes it. It keeps the native select's API: `onChange` receives an event with `target.value` and
 * `target.name`, `id` names the trigger (so `<label for>` and a SettingRow `controlId` reach it; a
 * label press focuses it without opening), `ref.current.focus()` works, and `name` / `required` take
 * part in forms.
 */
export function Select({
  label,
  labelVisibility = "visible",
  options,
  hint,
  variant = "field",
  className,
  id,
  ref,
  value,
  defaultValue,
  name,
  required,
  disabled,
  form,
  autoComplete,
  onChange,
  onValueChange,
  "aria-describedby": describedBy,
  "aria-label": ariaLabel,
  ...rest
}: SelectProps) {
  const ids = useFieldIds(id, { hint }, describedBy);
  const triggerRef = useRef<HTMLButtonElement>(null);

  // A native select with no value shows (and holds) its first enabled option.
  const fallback = options.find((option) => !option.disabled)?.value ?? options[0]?.value ?? "";
  const colors = useContext(PopupColors);
  const [ownValue, setOwnValue] = useState(() => (defaultValue === undefined ? fallback : String(defaultValue)));
  const current = value === undefined ? ownValue : String(value);
  const valueRef = useRef(current);
  useLayoutEffect(() => {
    valueRef.current = current;
  });

  useImperativeHandle(
    ref,
    () =>
      ({
        focus: (options?: FocusOptions) => triggerRef.current?.focus(options),
        blur: () => triggerRef.current?.blur(),
        get value() {
          return valueRef.current;
        },
        get name() {
          return name ?? "";
        },
      }) satisfies SelectHandle as unknown as HTMLSelectElement,
    [name],
  );

  // A press on any `<label for>` this trigger (its own, or a SettingRow's) focuses it without
  // opening, as with a native select. Cancelling the label's click stops it reaching the trigger.
  useEffect(() => {
    const onClick = (event: MouseEvent) => {
      const trigger = triggerRef.current;
      const labelElement = event.target instanceof Element ? event.target.closest("label") : null;
      if (!trigger || !labelElement || labelElement.control !== trigger) return;
      event.preventDefault();
      if (!trigger.matches(":disabled")) trigger.focus();
    };
    document.addEventListener("click", onClick, true);
    return () => document.removeEventListener("click", onClick, true);
  }, []);

  const shown = options.find((option) => option.value === current) ?? options.find((option) => option.value === fallback);
  // The list takes the field's name too.
  const named = ariaLabel ? { "aria-label": ariaLabel } : { "aria-labelledby": ids.labelId };

  return (
    <FieldShell
      ids={ids}
      label={label}
      labelVisibility={labelVisibility}
      hint={hint}
      className={cn(variant === "ghost" && "w-auto min-w-0 flex-none", className)}
    >
      <BaseSelect
        value={current}
        items={options as SelectOption[]}
        name={name}
        form={form}
        autoComplete={autoComplete}
        required={required}
        disabled={disabled}
        onOpenChange={(next) => {
          if (!next) ignoreHeldKey();
        }}
        onValueChange={(next) => {
          if (next === null) return;
          if (value === undefined) setOwnValue(next);
          onChange?.(createSelectChangeEvent(next, name));
          onValueChange?.(next);
        }}
      >
        <SelectTrigger
          {...passThrough(rest)}
          {...named}
          ref={triggerRef}
          id={ids.controlId}
          size={VARIANTS[variant].size}
          className={cn("min-w-0 cursor-pointer", VARIANTS[variant].className)}
          aria-describedby={ids.describedBy}
        >
          <SelectValue className="min-w-0 *:truncate">{() => <span>{shown?.label ?? ""}</span>}</SelectValue>
        </SelectTrigger>
        <SelectContent
          {...named}
          {...colors}
          finalFocus={() => returnFocusTo(triggerRef.current)}
          className="max-h-[min(var(--available-height),20rem)] w-auto max-w-[calc(100vw-2rem)] min-w-(--anchor-width) overscroll-contain p-1"
        >
          {options.map((option) => (
            <SelectItem
              key={option.value}
              value={option.value}
              label={option.label}
              disabled={option.disabled}
              className="cursor-pointer"
            >
              {option.label}
            </SelectItem>
          ))}
        </SelectContent>
      </BaseSelect>
    </FieldShell>
  );
}
