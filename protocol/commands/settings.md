# `settings.*`, `appearance.*` and `model.preferences.*`

Preferences that travel with the drive, in three separate vault records.

Transport, error codes and the other domains are in [README.md](README.md).

| Method | Params | Result |
| --- | --- | --- |
| `settings.get` | none | `AppPreferences` (defaults when never saved) |
| `settings.set` | `{patch: {<AppPreferences fields>}}` | the saved `AppPreferences`; fields the patch omits stay. An unknown field or a value out of bounds is `invalid_params` and changes nothing |
| `model.preferences.get` | none | `{favorite_models: [key...], hidden_models: [key...]}` (empty lists when never saved) |
| `model.preferences.set` | `{favorite_models?, hidden_models?}` | the saved record; an omitted (or `null`) list stays as saved |
| `appearance.get` | none | `Appearance`: `{ui_scale: 75-125, density: "compact"\|"comfortable"\|"spacious", chat_width: "narrow"\|"comfortable"\|"wide"\|"full", chat_font_size: 12-20, code_font_size: 10-18, sidebar_width: 208-480\|null, sidebar_auto_collapse, message_spacing: "compact"\|"comfortable"\|"relaxed"}`; when never saved `{100, "comfortable", "comfortable", 14, 13, null, true, "comfortable"}` with the `settings.*` density |
| `appearance.set` | `{ui_scale?, density?, chat_width?, chat_font_size?, code_font_size?, sidebar_width?: number\|null, sidebar_auto_collapse?, message_spacing?}` | the saved `Appearance`; omitted fields stay and `null` resets `sidebar_width` to the shell default. Unknown fields, unknown values and out-of-range numbers are `invalid_params` and change nothing |

`AppPreferences` is `{accent: "#rrggbb", theme: "dark"|"light"|"system", density: "comfortable"|"compact", reduce_motion, keyboard_hints, model_id, workspace_id, permission_mode: "supervised"|"auto_accept_edits"|"auto"|"full_access"|null, instructions, fallback_model: string|null, max_steps: 1-128, max_tokens: 1-32768, shortcuts: {new_session?, search?, toggle_sidebar?, providers?}}` (vault secret `aidex-preferences`, so the vault must be unlocked; vault errors map as for `vault.*`). `instructions` hold at most 32 KiB. A shortcut is 1-64 ASCII letters, digits and `+`, such as `Mod+Shift+p`.

Model preferences are a vault record separate from `settings.*` (vault secret `aidex-model-preferences`, so the vault must be unlocked; vault errors map as for `vault.*`). A key is `provider/model` or `runtime:<runtime_id>/<model>`: 3-512 bytes, containing `/`, without control characters. Duplicates are dropped keeping the first occurrence; at most 64 favorites and 512 hidden keys are kept. Invalid keys or lists are `invalid_params` and change nothing.

Appearance is a third vault record (secret `aidex-appearance`; the vault must be unlocked, and vault errors map as for `vault.*`). A patch is strict, but the saved record is read leniently: numbers are clamped, unknown values and wrong types read as their defaults, and fields a newer daemon wrote are kept (at most 32 in 4 KiB) but never returned, so later versions can add options without another record.

Density is split across two records: the `settings.*` density (`compact` or `comfortable`) stays the base that every version reads, and this record only refines comfortable to `spacious`. `appearance.set` with a `density` first writes that base through `settings.*` when it differs, then the record, and a compact base always wins, so a compact choice made in an older app after `update.rollback` survives the update.

Nothing is written when the patch changes nothing. The desktop applies `ui_scale` itself, as native webview zoom (`set_ui_scale`); the daemon only stores it.
