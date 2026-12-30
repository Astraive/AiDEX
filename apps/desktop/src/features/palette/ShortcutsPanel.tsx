import { useEffect, useState } from "react";
import { DataTable, Dialog, Notice, SectionHeader, type DataTableColumn } from "@aidex/ui/components";
import { Button, Kbd, Select, Stack, Text } from "@aidex/ui/primitives";
import type { KeybindingRule, KeybindingWhen } from "@aidex/client/dto/preferences";
import { useAppearance } from "../../app/providers/appearance";
import { useBindings } from "../../hooks/useKeybindings";
import { useModifierKeyLabel } from "../../hooks/useModifierKeyLabel";
import { chordFromEvent, keyChordParts } from "../../lib/keyChord";
import {
  chordProblem,
  commandLabel,
  conflictsOf,
  effectiveBindings,
  MAX_RULES,
  whenChoices,
  whenLabel,
  withoutRules,
  withRule,
  type Binding,
} from "../../lib/keybindings";
import { isApplePlatform } from "../../lib/platform";
import { keyCommands, type KeyCommand } from "../../lib/shortcuts";
import { usePreferences } from "../../app/providers/preferences";

type Row = {
  id: string;
  action: string;
  command?: KeyCommand;
  bindings: readonly Binding[];
  /** Chords of a fixed key, which has no binding to change. */
  fixed?: string;
};

const ZOOM: readonly Row[] = [
  { id: "zoom-in", action: "Zoom in", bindings: [], fixed: "Mod+=" },
  { id: "zoom-out", action: "Zoom out", bindings: [], fixed: "Mod+-" },
  { id: "zoom-reset", action: "Reset zoom", bindings: [], fixed: "Mod+0" },
];

/** The keyboard shortcuts that work, and the way to change them. */
export function ShortcutsPanel() {
  const modifierKey = useModifierKeyLabel();
  const { appearance, ready, unsupported, error, update } = useAppearance();
  const bindings = useBindings();
  const apple = typeof navigator !== "undefined" && isApplePlatform();
  const [editing, setEditing] = useState<KeyCommand | null>(null);
  const rules = appearance.keybindings;
  // An older Core saves none.
  const editable = ready && !unsupported && rules !== undefined;
  const save = (next: KeybindingRule[]) => void update({ keybindings: next });

  const rows: readonly Row[] = [
    ...keyCommands.map((command) => ({
      id: command.id,
      action: command.label,
      command,
      bindings: bindings.filter((binding) => binding.command === command.id),
    })),
    // The zoom keys are fixed (see app/providers/zoomKeys.ts) and need a Core with `appearance.*`.
    ...(unsupported ? [] : ZOOM),
  ];

  const keys = (chord: string) => (
    <Stack direction="row" gap={1} align="center">
      {keyChordParts(chord, modifierKey).map((key) => (
        <Kbd key={key}>{key}</Kbd>
      ))}
    </Stack>
  );

  const columns: readonly DataTableColumn<Row>[] = [
    { key: "action", header: "Action", rowHeader: true },
    {
      key: "keys",
      header: "Keys",
      render: (row) => {
        if (row.fixed) return keys(row.fixed);
        if (!row.bindings.length)
          return (
            <Text as="span" variant="label" tone="muted">
              No key
            </Text>
          );
        return (
          <Stack gap={1}>
            {row.bindings.map((binding) => (
              <Stack key={`${binding.chord}:${binding.when ?? ""}`} gap={1}>
                {keys(binding.chord)}
                {conflictsOf(binding, bindings, apple).map(({ other, wins }) => (
                  <Text key={other.command} variant="label" tone="secondary">
                    {`Also used by ${commandLabel(other.command)}. ${wins ? commandLabel(other.command) : row.action} wins.`}
                  </Text>
                ))}
              </Stack>
            ))}
          </Stack>
        );
      },
    },
    {
      key: "when",
      header: "Where",
      render: (row) => (row.bindings[0] ? whenLabel(row.bindings[0].when) : row.fixed ? whenLabel(undefined) : null),
    },
    {
      key: "change",
      header: "Change",
      align: "end",
      render: ({ command }) =>
        !command || !editable ? null : (
          <Stack direction="row" gap={1} justify="end">
            <Button size="sm" variant="ghost" aria-label={`Change the key for ${command.label}`} onClick={() => setEditing(command)}>
              Change
            </Button>
            <Button
              size="sm"
              variant="ghost"
              aria-label={`Reset the key for ${command.label}`}
              disabled={!rules.some((rule) => rule.command === command.id)}
              onClick={() => save(withoutRules(rules, command.id))}
            >
              Reset
            </Button>
          </Stack>
        ),
    },
  ];

  return (
    <section>
      <SectionHeader
        title="Keyboard shortcuts"
        actions={
          editable ? (
            <Button size="sm" variant="outline" disabled={!rules.length} onClick={() => save([])}>
              Reset all
            </Button>
          ) : undefined
        }
      />
      <Stack gap={4}>
        {error ? <Notice tone="danger">{error}</Notice> : null}
        {ready && !editable ? (
          <Notice>Update AiDEX Core to change these keys.</Notice>
        ) : null}
        <DataTable caption="Keyboard shortcuts" hideCaption columns={columns} rows={rows} rowKey={(row) => row.id} />
        <Text tone="muted">
          {`While the model picker is open, ${modifierKey}+1 to ${modifierKey}+9 choose a listed model and ${modifierKey}+Shift+Up or Down switch providers. No key approves a request, unlocks the drive or deletes anything.`}
        </Text>
      </Stack>
      {editing && editable ? (
        <KeyDialog command={editing} rules={rules} onSave={save} onClose={() => setEditing(null)} />
      ) : null}
    </section>
  );
}

/** Takes the next key press with Ctrl, Alt or ⌘ (or a function key) as the command's key. */
function KeyDialog({
  command,
  rules,
  onSave,
  onClose,
}: {
  command: KeyCommand;
  rules: readonly KeybindingRule[];
  onSave: (rules: KeybindingRule[]) => void;
  onClose: () => void;
}) {
  const modifierKey = useModifierKeyLabel();
  const { settings } = usePreferences();
  const bindings = useBindings();
  const apple = isApplePlatform();
  const current = bindings.findLast((binding) => binding.command === command.id);
  const [chord, setChord] = useState<string | null>(null);
  const [when, setWhen] = useState<KeybindingWhen | "">(current?.when ?? command.when ?? "");

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.repeat || event.isComposing || event.keyCode === 229) return;
      const pressed = chordFromEvent(event, apple);
      // Tab, Escape, Enter and plain keys go on working the dialog.
      const combined = event.ctrlKey || event.metaKey || event.altKey || /^F\d+$/.test(event.key);
      if (!pressed || !combined) return;
      event.preventDefault();
      event.stopPropagation();
      setChord(pressed);
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [apple]);

  const problem = chord ? chordProblem(chord, apple) : null;
  const chosen = chord ?? current?.chord;
  const next = chosen ? withRule(rules, command.id, chosen, when || undefined) : null;
  const tooMany = next !== null && next.length > MAX_RULES;
  // What would be in the way after saving.
  const after = next && !problem ? effectiveBindings(next, settings.shortcuts, apple) : [];
  const mine = after.findLast((binding) => binding.command === command.id);
  const conflicts = mine ? conflictsOf(mine, after, apple) : [];
  const unchanged = chosen === current?.chord && (when || undefined) === current?.when;

  const finish = (saved: KeybindingRule[]) => {
    onSave(saved);
    onClose();
  };

  return (
    <Dialog
      open
      onClose={onClose}
      title={`Change the key for ${command.label}`}
      description="Press the new keys, with Ctrl or Alt, or a function key."
      footer={
        <>
          <Button variant="ghost" disabled={!current} onClick={() => finish(withRule(rules, command.id, ""))}>
            Remove key
          </Button>
          <Button variant="outline" onClick={onClose}>
            Cancel
          </Button>
          <Button disabled={!next || Boolean(problem) || tooMany || unchanged} onClick={() => finish(next!)}>
            Save
          </Button>
        </>
      }
    >
      <Stack gap={4}>
        <Stack direction="row" gap={1} align="center" role="status" aria-label="New key">
          {chosen ? (
            keyChordParts(chosen, modifierKey).map((key) => <Kbd key={key}>{key}</Kbd>)
          ) : (
            <Text as="span" tone="muted">
              No key yet
            </Text>
          )}
        </Stack>
        {problem ? <Notice tone="warning">{problem}</Notice> : null}
        {tooMany ? <Notice tone="warning">There are too many custom keys. Reset one first.</Notice> : null}
        {conflicts.map(({ other }) => (
          <Notice key={other.command} tone="warning">
            {`${commandLabel(other.command)} uses this key too. ${command.label} will take it.`}
          </Notice>
        ))}
        <Select
          label="Works"
          value={when}
          options={whenChoices.map(({ value, label }) => ({ value, label }))}
          onValueChange={(value) => setWhen(value as KeybindingWhen | "")}
        />
      </Stack>
    </Dialog>
  );
}
