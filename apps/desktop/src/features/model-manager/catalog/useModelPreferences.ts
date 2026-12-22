import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { call } from "@aidex/client/rpc";
import { ErrorKind, toAidexError } from "@aidex/client/errors";
import type { ModelPreferences } from "@aidex/client/dto/preferences";
import { useToast } from "../../../app/providers/toast";
import { useRpc } from "../../../hooks/useRpc";
import {
  createModelPreferencesQueue,
  type ModelPreferencesQueue,
  type PreferenceEdit,
} from "./modelPreferencesQueue";

/** Bounds enforced by the daemon (`aidex-preferences::ModelPreferences`). */
const MAX_FAVORITES = 64;
const MAX_HIDDEN = 512;
const EMPTY: ModelPreferences = { favorite_models: [], hidden_models: [] };

export type ModelPreferencesState = {
  favorites: ReadonlySet<string>;
  hidden: ReadonlySet<string>;
  toggleFavorite: (key: string) => void;
  setHidden: (key: string, hidden: boolean) => void;
  /** Why favorites and hidden models cannot be read or saved right now, if they cannot. */
  error: string | null;
  /** Read the saved lists again (for example after the vault was unlocked elsewhere). */
  reload: () => void;
};

/**
 * Model picker favorites and hidden models (`model.preferences.*`). Changes apply at once and are saved
 * one after another (`modelPreferencesQueue.ts`); one the daemon refuses is taken back with a toast. An
 * older daemon without the methods reads as empty.
 */
export function useModelPreferences(): ModelPreferencesState {
  const notify = useToast();
  const query = useRpc("model.preferences.get");
  // The saved lists with every unsaved change applied; null until the daemon's lists are known.
  const [local, setLocal] = useState<ModelPreferences | null>(null);
  const current = local ?? query.data ?? EMPTY;
  const unsupported = query.error?.kind === ErrorKind.methodNotFound;
  const refetch = query.refetch;

  const createQueue = useCallback(
    () =>
      createModelPreferencesQueue({
        read: () => call("model.preferences.get"),
        save: (patch) => call("model.preferences.set", patch),
        onChange: setLocal,
        onReadError: (caught) =>
          notify(`Model preferences could not be read: ${toAidexError(caught).message}`, "danger"),
        onSaveError: (caught) => {
          notify(`Model preferences were not saved: ${toAidexError(caught).message}`, "danger");
          refetch();
        },
      }),
    [notify, refetch],
  );
  const queueRef = useRef<ModelPreferencesQueue | null>(null);
  const data = query.data;
  useEffect(() => {
    if (data) {
      queueRef.current ??= createQueue();
      queueRef.current.refreshed(data);
      return;
    }
    // Another drive, or lists that cannot be read any more: start over.
    queueRef.current?.close();
    queueRef.current = null;
    setLocal(null);
    // Only a new answer counts: the same one again would undo changes saved since.
  }, [data]);

  const change = useCallback(
    (edit: PreferenceEdit) => {
      if (unsupported) {
        notify("Favorites and hidden models need a newer AiDEX Core.", "danger");
        return;
      }
      queueRef.current ??= createQueue();
      queueRef.current.change(edit);
    },
    [notify, unsupported, createQueue],
  );

  const toggleFavorite = useCallback(
    (key: string) =>
      change(({ favorite_models }) => {
        const on = !favorite_models.includes(key);
        if (on && favorite_models.length >= MAX_FAVORITES) {
          notify(`You can keep up to ${MAX_FAVORITES} favorite models.`, "danger");
          return null;
        }
        return { list: "favorite_models", key, on };
      }),
    [notify, change],
  );

  const setHidden = useCallback(
    (key: string, hide: boolean) =>
      change(({ hidden_models }) => {
        if (hidden_models.includes(key) === hide) return null;
        if (hide && hidden_models.length >= MAX_HIDDEN) {
          notify(`You can hide up to ${MAX_HIDDEN} models.`, "danger");
          return null;
        }
        return { list: "hidden_models", key, on: hide };
      }),
    [notify, change],
  );

  const favorites = useMemo(() => new Set(current.favorite_models), [current.favorite_models]);
  const hidden = useMemo(() => new Set(current.hidden_models), [current.hidden_models]);
  // Lists read by a later change replace a stale read error.
  const error = unsupported || local !== null ? null : (query.error?.message ?? null);
  return useMemo(
    () => ({ favorites, hidden, toggleFavorite, setHidden, error, reload: refetch }),
    [favorites, hidden, toggleFavorite, setHidden, error, refetch],
  );
}
