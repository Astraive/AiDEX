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
- `parseTheme(text)` reads a file and `validateTheme(value)` a parsed one. Both return the theme, or the problems with the path of each field, e.g. `tokenColors[3].settings.foreground`. Unknown fields, CSS such as `url()` or `var()`, system colors, see-through colors, files over 256 KB and themes that would be larger than that once saved are refused.

`resolveTheme(theme, { accent })` (`resolve.ts`) turns one theme into all that is drawn from it:

- `tokens`: a value for every color and chart token. `applyTheme(tokens)` writes them on `<html>`, and `applyTheme(null)` removes them. Set `data-theme` to the theme's `base` as well.
- `code`: a Shiki theme for code blocks and diffs (`code.ts`). Its name changes with its colors, because Shiki keeps a theme by name.
- `terminal`: the `theme` option of an xterm terminal (`terminal.ts`). Set `minimumContrastRatio` to 4.5 too, for programs that color the cells themselves.
- `adjustments`: the colors of the file that were replaced, with their path, contrast and replacement.

Text under 4.5:1 on any surface it can be on, and charts and focus rings under 3:1, become the built-in color. Where that does not read either, they get the nearest lightness that does and keep their hue. A surface on which only white or black would read becomes the built-in one, so that a danger still looks like one; `HUE_LIMIT` in `readable.ts` is the color it has to carry. Missing colors derive from the ones that are there, so two are enough. `accent` is the user's own accent; it replaces the one of the theme.

`../tokens/pairs.ts` lists the pairs that are measured. `resolve.test.ts` checks them for random themes, and that no accepted theme emits anything except color values for known tokens.

## Themes from other products

`importTheme(text, { name })` (`import/importTheme.ts`) reads a theme file of AiDEX, Orca, OMP or VS Code and returns an AiDEX theme, or the problems with the path of each field in that file. `name` is for files without one, such as Orca's; the name of the file will do. It reads no other file and stores nothing.

| From | What is used | What is left out |
| --- | --- | --- |
| Orca | App themes with their code colors, and terminal themes | Background images, and tokens without a match here |
| OMP | `vars`, 256-color numbers, `colors`, `terminal`, `export.pageBg` | Symbols, status line and thinking colors, colored borders |
| VS Code | `colors`, `tokenColors`; comments and trailing commas are fine | Semantic colors. A theme that needs a second file is refused |

- Every result passes `validateTheme`, so an import can hold nothing that a theme file cannot. Fields without a place here are ignored; a used field with a wrong value is a problem.
- See-through colors are painted on the background. `base` follows the background and text, whatever the file says.
- `id` comes from the name, so two themes can have the same one. Whoever stores them has to settle that.
- Only the built-in palettes ship. The files in `import/fixtures` are our own. Check the license of a palette before adding it, list it in `scripts/notices.ts`, and run `bun run --cwd packages/ui notices`.

## Surfaces that keep the built-in colors

Approvals, the vault with its passphrase, and the review that trusts a plugin keep them. Spread `builtInColors` on such a surface, which has to be opaque, or set `builtInColors` on a `Dialog`. It has the colors of the built-in theme with the same base and the default accent, whatever the theme or the user's accent is:

```tsx
<Card {...builtInColors}>…</Card>
```

It works by declaring every color again (`[data-aidex-colors="built-in"]` in `../tokens/tokens.css`, `../styles.css` and `../styles/shadcn.css`); `tokens.test.ts` fails when one is left out. A `Dialog` with `builtInColors` also gives them to the lists, menus, popovers and tooltips opened from it. Two things are not covered: what portals out of any other such surface, such as a tooltip on a card, and code drawn with the `code` theme, so give a code block or diff on such a surface the built-in one.

Every other screen follows the theme. That includes the forms that take a key for a model provider, web search or an MCP server, the list of plugins, and the update screen.
