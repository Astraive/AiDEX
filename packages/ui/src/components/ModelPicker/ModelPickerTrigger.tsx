import { cn } from "cn";
import type { ComponentProps } from "react";
import { Badge } from "#components/ui/badge";
import { Button } from "#components/ui/button";
import { BrandIcon } from "../../icons/brands/BrandIcon";
import { ChevronDownIcon } from "../../icons/interface";
import { BoxIcon } from "../../icons/navigation";
import { Tooltip } from "../../primitives/Tooltip";
import type { ModelPickerModel, ModelPickerProvider } from "./types";
import { modelDisplayName } from "./view";

export type ModelPickerTriggerProps = Omit<
  ComponentProps<typeof Button>,
  "children" | "className" | "onToggle" | "size" | "type" | "variant"
> & {
  className?: string;
  /** Provider of the selected model; its brand icon leads the button. */
  provider?: ModelPickerProvider;
  /** Selected model; its short name is shown. */
  model?: ModelPickerModel;
  /** Text when no model is selected (default "Choose model"). */
  placeholder?: string;
  open: boolean;
  onToggle: () => void;
  /** `sm` (`--aidex-control-sm`) for composer toolbars; `md` (`--aidex-control-md`) beside standard buttons. */
  size?: "sm" | "md";
  /** Shortcut that toggles the picker, shown in the tooltip (e.g. "Ctrl+Shift+M"). */
  shortcutLabel?: string;
  disabled?: boolean;
};

/**
 * A long name is cut before the button gets narrower than its icons. In a narrow composer only the icons
 * stay, and the name is still read out.
 */
const TRIGGER = cn(
  "min-w-(--aidex-control-xl) max-w-full shrink justify-start text-muted-foreground hover:text-foreground aria-expanded:text-foreground has-data-[slot=badge]:shrink-0",
  // The toolbar scrolls, which clips a ring drawn outside of the button.
  "focus-visible:ring-inset @max-[520px]/composer:shrink-0",
);

/**
 * Compact button that shows the selected model and opens the `ModelPicker`. Its tooltip names the
 * full model and the shortcut; a caller's `title` replaces that text and is never a native tooltip.
 */
export function ModelPickerTrigger({
  provider,
  model,
  placeholder = "Choose model",
  open,
  onToggle,
  size = "sm",
  shortcutLabel,
  disabled = false,
  className,
  title,
  ...props
}: ModelPickerTriggerProps) {
  const label = model ? modelDisplayName(model) : placeholder;
  const tooltipName = `${model?.name ?? label}${model?.unavailable ? " (Unavailable)" : ""}`;
  return (
    <Tooltip
      content={title ?? tooltipName}
      shortcut={title === undefined ? shortcutLabel : undefined}
      disabled={disabled || open}
      // The button's own text already names the model and provider.
      describe={title !== undefined}
    >
      <Button
        variant="ghost"
        size={size === "sm" ? "sm" : "default"}
        aria-haspopup="dialog"
        aria-expanded={open}
        disabled={disabled}
        className={cn(TRIGGER, className)}
        onClick={onToggle}
        {...props}
      >
        <span className="inline-flex shrink-0" aria-hidden="true">
          {provider ? (
            <BrandIcon brand={provider.brand} monogramLabel={provider.name} size={16} aria-hidden />
          ) : (
            <BoxIcon className="size-4" />
          )}
        </span>
        <span
          className={cn(
            // Positioned, so its cut-off text also clips the spoken words inside it.
            "relative min-w-0 truncate @max-[520px]/composer:sr-only",
            size === "sm" ? "max-w-45" : "max-w-60",
          )}
        >
          <span className="sr-only">Model: </span>
          {label}
          {provider ? <span className="sr-only">, {provider.name}</span> : null}
        </span>
        {model?.unavailable ? (
          <Badge variant="outline" className="shrink-0 text-warning">
            Unavailable
          </Badge>
        ) : null}
        <ChevronDownIcon className={cn("size-3.5 text-muted-foreground transition-transform motion-reduce:transition-none", open && "rotate-180")} />
      </Button>
    </Tooltip>
  );
}
