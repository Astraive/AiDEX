import { useState } from "react";
import { SegmentedControl, Stack, SwatchPicker } from "../../src/primitives";
import { accentPresets, applyAccent, applyAppearance, DEFAULT_ACCENT, DEFAULT_APPEARANCE_TOKENS, type UiDensity } from "../../src/themes";

type Theme = "dark" | "light";

/** Switches the page the way the apps do: `data-theme`, `applyAccent` and `applyAppearance` on `<html>`. */
export function Settings() {
  const [theme, setTheme] = useState<Theme>("dark");
  const [density, setDensity] = useState<UiDensity>("comfortable");
  const [accent, setAccent] = useState<string>(DEFAULT_ACCENT);
  return (
    <Stack direction="row" gap={4} align="center" wrap>
      <SegmentedControl
        label="Theme"
        options={[
          { value: "dark", label: "Dark" },
          { value: "light", label: "Light" },
        ]}
        value={theme}
        onValueChange={(value) => {
          setTheme(value);
          document.documentElement.dataset.theme = value;
        }}
      />
      <SegmentedControl
        label="Density"
        options={[
          { value: "compact", label: "Compact" },
          { value: "comfortable", label: "Comfortable" },
          { value: "spacious", label: "Spacious" },
        ]}
        value={density}
        onValueChange={(value) => {
          setDensity(value);
          applyAppearance({ ...DEFAULT_APPEARANCE_TOKENS, density: value });
        }}
      />
      <SwatchPicker
        label="Accent"
        labelVisibility="hidden"
        swatches={accentPresets}
        value={accent}
        onValueChange={(value) => {
          setAccent(value);
          applyAccent(value);
        }}
      />
    </Stack>
  );
}
