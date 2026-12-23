import { THEME_TOKENS, type ThemeTokens } from "./resolve";

/**
 * Draws the app in a theme: writes its colors as inline properties of `<html>`, or removes them for the
 * built-in themes. Nothing but known tokens is written. The caller sets `data-theme` to the theme's `base`,
 * as it does for the built-in ones, and calls `applyAccent` after going back to a built-in theme.
 *
 * Elements marked with `builtInColors` do not change.
 */
export function applyTheme(tokens: ThemeTokens | null, root: Pick<HTMLElement, "style"> = document.documentElement): void {
  for (const token of THEME_TOKENS) {
    if (tokens) root.style.setProperty(token, tokens[token]);
    else root.style.removeProperty(token);
  }
}
