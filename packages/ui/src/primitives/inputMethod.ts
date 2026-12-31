/** WebKit gives the Enter that confirms an input method's word this code, after the composition has ended. */
const INPUT_METHOD_KEY = 229;

/** Whether a key press belongs to an input method, so that no control may act on it. */
export const isInputMethodKey = (event: { isComposing?: boolean; keyCode?: number }): boolean =>
  Boolean(event.isComposing) || event.keyCode === INPUT_METHOD_KEY;
