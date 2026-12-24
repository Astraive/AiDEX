import type { Theme, ThemeBase } from "./format";

/**
 * The two built-in themes in the theme format: what a color falls back to when a theme's own is hard to read.
 * The app draws them from ../tokens/tokens.css and ../styles.css; resolve.test.ts keeps the values equal.
 */
export const BUILT_IN_THEMES: Readonly<Record<ThemeBase, Theme>> = {
  dark: {
    schemaVersion: 1,
    id: "aidex-dark",
    name: "AiDEX dark",
    base: "dark",
    colors: {
      background: "#09090a",
      surface: "#0b0c0d",
      surfaceRaised: "#111417",
      surfaceHover: "#171a1f",
      surfaceStrong: "#21252b",
      surfaceStronger: "#2e343d",
      borderSubtle: "#1e2126",
      border: "#2a2e35",
      borderStrong: "#3a3f47",
      foreground: "#f5f6f8",
      foregroundSecondary: "#b7c5da",
      foregroundMuted: "#9aa6b6",
      accent: "#1a8cff",
      onAccent: "#04111d",
      success: "#10c77e",
      warning: "#e0a33a",
      danger: "#f47a84",
      chart1: "#1a8cff",
      chart2: "#d95926",
      chart3: "#199e70",
      chart4: "#c98500",
      chart5: "#d55181",
      chart6: "#008300",
    },
  },
  light: {
    schemaVersion: 1,
    id: "aidex-light",
    name: "AiDEX light",
    base: "light",
    colors: {
      background: "#f7f8fa",
      surface: "#ffffff",
      surfaceRaised: "#f0f2f5",
      surfaceHover: "#e7ebf0",
      surfaceStrong: "#dde3eb",
      surfaceStronger: "#ced6e0",
      borderSubtle: "#e0e5eb",
      border: "#c4ccd8",
      borderStrong: "#a4afbf",
      foreground: "#151a23",
      foregroundSecondary: "#354359",
      foregroundMuted: "#56657a",
      accent: "#1a8cff",
      onAccent: "#04111d",
      success: "#056240",
      warning: "#7a4c04",
      danger: "#a31a32",
      chart1: "#1a74d9",
      chart2: "#c9501f",
      chart3: "#0a8068",
      chart4: "#b07500",
      chart5: "#c23c6c",
      chart6: "#006e00",
    },
  },
};

/** Hues for the terminal colors that have no counterpart in the app. */
export const TERMINAL_HUES = { blue: "#4aa3ff", magenta: "#c88bff", cyan: "#2ec5d3" } as const;
