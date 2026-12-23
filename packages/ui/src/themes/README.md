# Themes

`accents.ts` defines the accent presets and `applyAccent`, which sets `--aidex-color-accent` at runtime, with an `on-accent` text color that reads on it and a hover fill that keeps it readable. The rest of the accent family (border, soft, ring, focus, text) is derived from the accent in `../tokens/tokens.css`. The dark theme is the default; `html[data-theme="light"]` in `../styles.css` switches to the light one.

`appearance.ts` applies the sizing and layout options. It does not depend on `@aidex/client`; the app maps its stored appearance record to `AppearanceTokens`.

- `appearanceAttributes(t)` returns the `<html>` dataset values: `uiDensity` is always set, while `chatWidth` and `messageSpacing` are null (absent) at their comfortable default.
- `appearanceVariables(t)` returns `--aidex-text-chat`, `--aidex-text-code`, `--aidex-code-line-height` (round(size × 1.54) px), and `--aidex-sidebar-width` (null removes it, so the shell default applies). Sizes are clamped to 12–20, 10–18 and 208–480 px.
- `applyAppearance(t, root = document.documentElement)` writes those dataset keys and properties one at a time. It never replaces `style.cssText`, so the accent set by `applyAccent` on the same element survives.

Interface scale is not a token: the desktop host sets it as native webview zoom. The density, chat-width and message-spacing blocks that read these attributes are in `../styles.css`; `../tokens/README.md` lists their values.

## Theme files

A theme is JSON with solid hex colors and nothing else that reaches a stylesheet. `format.ts` has the types and the limits.

```json
{
  "schemaVersion": 1,
  "id": "quiet-night",
  "name": "Quiet night",
  "base": "dark",
  "colors": { "background": "#101418", "foreground": "#e6e9ee", "accent": "#6fb1ff" },
  "tokenColors": [{ "scope": "comment", "settings": { "foreground": "#8899aa", "fontStyle": "italic" } }],
  "terminal": { "background": "#0c0f12", "red": "#ff9ba3" }
}
```

- Only `colors.background` and `colors.foreground` are required. `THEME_COLOR_KEYS` lists the other colors and `THEME_COLOR_TOKENS` the token each one becomes.
- `tokenColors` colors code by TextMate scope. `terminal` takes `background`, `foreground`, `cursor`, `selection` and the 16 ANSI colors.
- `parseTheme(text)` reads a file and `validateTheme(value)` a parsed one. Both return the theme, or the problems with the path of each field, e.g. `tokenColors[3].settings.foreground`. Unknown fields, CSS such as `url()` or `var()`, system colors, see-through colors and files over 256 KB are refused.

`resolveTheme(theme, { accent })` (`resolve.ts`) turns one theme into all that is drawn from it:

- `tokens`: a value for every color and chart token. `applyTheme(tokens)` writes them on `<html>`, and `applyTheme(null)` removes them. Set `data-theme` to the theme's `base` as well.
- `code`: a Shiki theme for code blocks and diffs (`code.ts`). Its name changes with its colors, because Shiki keeps a theme by name.
- `terminal`: the `theme` option of an xterm terminal (`terminal.ts`). Set `minimumContrastRatio` to 4.5 too, for programs that color the cells themselves.
- `adjustments`: the colors of the file that were replaced, with their path, contrast and replacement.

Text under 4.5:1 on any surface it can be on, and charts and focus rings under 3:1, become the built-in color. Where that does not read either, they get the nearest lightness that does. Missing colors derive from the ones that are there, so two are enough. `accent` is the user's own accent; it replaces the one of the theme.

`../tokens/pairs.ts` lists the pairs that are measured. `resolve.test.ts` checks them for random themes, and that no accepted theme emits anything except color values for known tokens.

## Surfaces that keep the built-in colors

Spread `builtInColors` on an opaque surface that asks for an approval, a secret or trust, or set `builtInColors` on a `Dialog`. It has the colors of the built-in theme with the same base and the default accent, whatever the theme or the user's accent is:

```tsx
<Card {...builtInColors}>…</Card>
```

It works by declaring every color again (`[data-aidex-colors="built-in"]` in `../tokens/tokens.css`, `../styles.css` and `../styles/shadcn.css`); `tokens.test.ts` fails when one is left out. Two things are not covered: what portals out of the surface, such as a tooltip, and code drawn with the `code` theme, so give a code block or diff on such a surface the built-in one.
