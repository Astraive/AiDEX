import type { ChangeEvent } from "react";

/** The fields of a native `<select>` that change handlers read. */
export type SelectEventTarget = { value: string; name: string };
/** The fields of a native checkbox that change handlers read. */
export type CheckboxEventTarget = { checked: boolean; value: string; name: string };

/**
 * Builds a change event shaped like the native control's, for controls whose element is a button. Handlers
 * written for `event.target.value` or `event.target.checked` (and `currentTarget`, `name`) keep working.
 */
function createChangeEvent<Target extends object>(target: Target) {
  let defaultPrevented = false;
  let propagationStopped = false;
  return {
    type: "change",
    target,
    currentTarget: target,
    bubbles: true,
    cancelable: false,
    timeStamp: Date.now(),
    isTrusted: false,
    nativeEvent: new Event("change"),
    get defaultPrevented() {
      return defaultPrevented;
    },
    preventDefault() {
      defaultPrevented = true;
    },
    isDefaultPrevented() {
      return defaultPrevented;
    },
    stopPropagation() {
      propagationStopped = true;
    },
    isPropagationStopped() {
      return propagationStopped;
    },
    persist() {},
  };
}

/** The event `Select` passes to `onChange`. */
export function createSelectChangeEvent(value: string, name = ""): ChangeEvent<HTMLSelectElement> {
  return createChangeEvent<SelectEventTarget>({ value, name }) as unknown as ChangeEvent<HTMLSelectElement>;
}

/** The event `Checkbox` passes to `onChange`. A checkbox without a value submits "on", as a native one does. */
export function createCheckboxChangeEvent(checked: boolean, name = "", value = "on"): ChangeEvent<HTMLInputElement> {
  return createChangeEvent<CheckboxEventTarget>({ checked, value, name }) as unknown as ChangeEvent<HTMLInputElement>;
}
