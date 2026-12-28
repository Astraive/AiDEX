import { DataTable, SectionHeader, type DataTableColumn } from "@aidex/ui/components";
import { Kbd, Stack, Text } from "@aidex/ui/primitives";
import { useAppearance } from "../../app/providers/appearance";
import { usePreferences } from "../../app/providers/preferences";
import { useModifierKeyLabel } from "../../hooks/useModifierKeyLabel";
import { keyChordParts } from "../../lib/keyChord";
import {
  DEFAULT_NEW_SESSION_SHORTCUT,
  DEFAULT_PROVIDERS_SHORTCUT,
  DEFAULT_SEARCH_SHORTCUT,
  DEFAULT_TOGGLE_SIDEBAR_SHORTCUT,
  MODEL_PICKER_SHORTCUT,
  PANEL_SHORTCUT,
  SETTINGS_SHORTCUT,
} from "../../lib/shortcuts";

type Shortcut = {
  id: string;
  action: string;
  /** Chord such as "Mod+Shift+p"; `Mod` is ⌘ on Apple platforms and Ctrl elsewhere. */
  chord: string;
};

/** The keyboard shortcuts that work. */
export function ShortcutsPanel() {
  const modifierKey = useModifierKeyLabel();
  const { settings } = usePreferences();
  const { unsupported } = useAppearance();
  const shortcuts: readonly Shortcut[] = [
    { id: "new-session", action: "New thread", chord: settings.shortcuts?.new_session || DEFAULT_NEW_SESSION_SHORTCUT },
    { id: "search", action: "Search", chord: settings.shortcuts?.search || DEFAULT_SEARCH_SHORTCUT },
    { id: "model-picker", action: "Choose a model (in a thread)", chord: MODEL_PICKER_SHORTCUT },
    { id: "providers", action: "Open models and providers", chord: settings.shortcuts?.providers || DEFAULT_PROVIDERS_SHORTCUT },
    {
      id: "toggle-sidebar",
      action: "Toggle sidebar",
      chord: settings.shortcuts?.toggle_sidebar || DEFAULT_TOGGLE_SIDEBAR_SHORTCUT,
    },
    { id: "toggle-panel", action: "Toggle the panel beside the thread", chord: PANEL_SHORTCUT },
    { id: "settings", action: "Open settings", chord: SETTINGS_SHORTCUT },
    // The zoom keys are fixed (see app/providers/zoomKeys.ts) and need a Core with `appearance.*`.
    ...(unsupported
      ? []
      : [
          { id: "zoom-in", action: "Zoom in", chord: "Mod+=" },
          { id: "zoom-out", action: "Zoom out", chord: "Mod+-" },
          { id: "zoom-reset", action: "Reset zoom", chord: "Mod+0" },
        ]),
  ];

  const columns: readonly DataTableColumn<Shortcut>[] = [
    { key: "action", header: "Action", rowHeader: true },
    {
      key: "keys",
      header: "Keys",
      render: (shortcut) => (
        <Stack direction="row" gap={1} align="center">
          {keyChordParts(shortcut.chord, modifierKey).map((key) => (
            <Kbd key={key}>{key}</Kbd>
          ))}
        </Stack>
      ),
    },
  ];

  return (
    <section>
      <SectionHeader title="Keyboard shortcuts" />
      <Stack gap={4}>
        <DataTable caption="Keyboard shortcuts" hideCaption columns={columns} rows={shortcuts} rowKey={(row) => row.id} />
        <Text tone="muted">
          {`While the model picker is open, ${modifierKey}+1 to ${modifierKey}+9 choose a listed model and ${modifierKey}+Shift+Up or Down switch providers.`}
        </Text>
      </Stack>
    </section>
  );
}
