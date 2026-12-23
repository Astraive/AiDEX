/** On touch screens a small control takes presses from at least 44px around its middle. */
export const TOUCH_TARGET =
  "relative pointer-coarse:after:absolute pointer-coarse:after:top-1/2 pointer-coarse:after:left-1/2 pointer-coarse:after:size-[max(100%,var(--aidex-touch-target))] pointer-coarse:after:-translate-1/2";

/**
 * Colors, shadow and movement ease; upstream eases everything. That would include `visibility`: a
 * control in a panel that has just been shown would still count as hidden, and could not take focus.
 */
export const EASED = "transition";
