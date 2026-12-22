// Saves favorite and hidden model changes one at a time. `model.preferences.set` replaces a whole list,
// so each list sent is built from the lists AiDEX Core last returned plus every change not saved yet.
import type { ModelPreferences } from "@aidex/client/dto/preferences";

/** One model added to (`on`) or taken out of a list. */
export type PreferenceChange = { list: keyof ModelPreferences; key: string; on: boolean };

/** Decides a change from the lists as shown now, or refuses it with `null`. */
export type PreferenceEdit = (current: ModelPreferences) => PreferenceChange | null;

type QueueOptions = {
  read: () => Promise<ModelPreferences>;
  save: (patch: Partial<ModelPreferences>) => Promise<ModelPreferences>;
  /** The lists to show: the saved ones with every unsaved change applied. */
  onChange: (lists: ModelPreferences) => void;
  /** The lists could not be read, so the changes waiting for them were dropped. */
  onReadError: (caught: unknown) => void;
  /** AiDEX Core did not save a change; it is no longer shown. */
  onSaveError: (caught: unknown) => void;
};

export type ModelPreferencesQueue = {
  /** Applies `edit` at once and saves it; without known lists it reads them first. */
  change: (edit: PreferenceEdit) => void;
  /** Lists read elsewhere. Ignored while a change is being saved: its answer is newer. */
  refreshed: (lists: ModelPreferences) => void;
  /** The lists belong to another drive or cannot be read any more: forget them and later answers. */
  close: () => void;
};

export function applyChanges(
  lists: ModelPreferences,
  changes: readonly PreferenceChange[],
): ModelPreferences {
  const next = { ...lists };
  for (const { list, key, on } of changes) {
    if (next[list].includes(key) === on) continue;
    next[list] = on ? [...next[list], key] : next[list].filter((entry) => entry !== key);
  }
  return next;
}

export function createModelPreferencesQueue(options: QueueOptions): ModelPreferencesQueue {
  /** The lists AiDEX Core last returned. */
  let saved: ModelPreferences | null = null;
  /** Edits made before the lists were known. */
  let waiting: PreferenceEdit[] = [];
  let sending: PreferenceChange[] = [];
  let unsent: PreferenceChange[] = [];
  /** A failed save left it unknown what is stored: read again before building the next list. */
  let stale = false;
  let running = false;
  let closed = false;

  const show = () => {
    if (saved) options.onChange(applyChanges(saved, [...sending, ...unsent]));
  };
  const accept = (lists: ModelPreferences, edit: PreferenceEdit) => {
    const change = edit(applyChanges(lists, [...sending, ...unsent]));
    if (change) unsent.push(change);
  };

  /** Runs until every change is saved or refused; one request at a time. */
  const run = async () => {
    if (running) return;
    running = true;
    while (!closed && (waiting.length > 0 || unsent.length > 0)) {
      if (!saved || stale) {
        try {
          const lists = await options.read();
          if (closed) return;
          saved = lists;
          stale = false;
        } catch (caught) {
          if (closed) return;
          waiting = [];
          unsent = [];
          show();
          options.onReadError(caught);
          break;
        }
        for (const edit of waiting.splice(0)) accept(saved, edit);
        show();
        continue;
      }
      sending = unsent.splice(0);
      const next = applyChanges(saved, sending);
      const patch: Partial<ModelPreferences> = {};
      for (const { list } of sending) patch[list] = next[list];
      try {
        const lists = await options.save(patch);
        if (closed) return;
        saved = lists;
        sending = [];
      } catch (caught) {
        sending = [];
        stale = true;
        options.onSaveError(caught);
      }
      if (!closed) show();
    }
    running = false;
  };

  return {
    change: (edit) => {
      if (closed) return;
      if (saved) {
        accept(saved, edit);
        show();
      } else waiting.push(edit);
      void run();
    },
    refreshed: (lists) => {
      if (closed || running) return;
      saved = lists;
      stale = false;
      show();
    },
    close: () => {
      closed = true;
    },
  };
}
