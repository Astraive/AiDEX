/**
 * Spread on an opaque surface that has to look the same under every theme, so that no theme can disguise what a
 * person is asked: approvals, the vault and trust. It has the colors of the built-in theme with the same base,
 * and the default accent. What portals out of it, such as a tooltip, takes the theme's colors, except what
 * opens from a `Dialog` with `builtInColors`.
 */
export const builtInColors = { "data-aidex-colors": "built-in" } as const;
