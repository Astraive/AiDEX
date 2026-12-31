# `space.*`

Spaces group conversations and hold what they share: instructions, defaults for
new conversations and links to projects. They are kept encrypted on the drive
beside the conversations. Every method needs an unlocked vault (`vault_locked`).

Transport, error codes and the other domains are in [README.md](README.md).

| Method | Params | Result |
| --- | --- | --- |
| `space.list` | none | `{spaces: [SpaceSummary...], unreadable: [id...]}`, newest first, archived ones included; `unreadable` names spaces this daemon cannot read |
| `space.get` | `{id}` | `Space` |
| `space.create` | `SpaceSettings`; `name` is required | `Space` |
| `space.update` | `{id, expected_revision, patch: SpaceSettings}` | `Space`; settings the patch leaves out stay as they are |
| `space.archive` | `{id, archived?}` (default `true`) | `Space` |
| `space.delete` | `{id, conversations?: "keep"\|"delete", fingerprint?}` (default `keep`) | `{deleted: true, conversations_kept, conversations_deleted}`; see below |
| `space.add_conversation` | `{space_id, session_id}` | `ConversationSummary`; a conversation in another space leaves it |
| `space.remove_conversation` | `{space_id, session_id}` | `ConversationSummary`; unchanged when the conversation is not in that space |

## Types

- `SpaceSettings` is `{name?, icon?, color?, instructions?, defaults?, workspace_ids?, memory_mode?}`. Unknown fields are `invalid_params`.
  - `name` is one line of 1-64 characters, and no two spaces have the same one (case is ignored).
  - `icon` is an icon name of the interface: 1-32 lowercase letters, digits or `-`. A new space has `layers`.
  - `color` is the name of a theme color: `accent` (of a new space) or `chart-1` to `chart-6`.
  - `instructions` has at most 8000 characters.
  - `defaults` is `{provider_id?, model_id?, runtime_id?, mode?: "chat"|"plan"|"agent"}`: what a client offers for a new conversation. A patch replaces it whole. `provider_id` and `model_id` are set together. There is no permission mode in it.
  - `workspace_ids` links at most 32 different projects.
  - `memory_mode` is `shared` (of a new space) or `isolated`: whether its conversations may also use the user's own memory.
- `Space` is `{id, name, icon, color, instructions, defaults, workspace_ids, memory_mode, revision, created_at, updated_at, archived_at?, conversations, delete_fingerprint}`. `conversations` is how many are in it. Times are Unix milliseconds. `revision` and `updated_at` change with the settings, not with archiving or with the conversations in the space.
- `SpaceSummary` is `{id, name, icon, color, revision, created_at, updated_at, archived_at?, conversations}`.
- `ConversationSummary` is described in [conversation.md](conversation.md); its `space_id` names the space, and `conversation.list {space_id}` lists the conversations in one.

## What a space does not do

A space gives no access to files and changes no permission. `workspace_ids` are
references: they are not checked when they are saved, and the project of a link
may be gone. A run works in the project its own conversation is configured
with, which is checked when the run starts. Joining or leaving a space changes
neither the configuration nor the messages of a conversation.

The daemon stores the settings only: it does not add the instructions, the
defaults or the memory mode to a run yet.

## Changes

`space.update` applies to the revision the client has read. When there is a
later one, it is `conflict` with `data.reason = "space_changed"` and
`data.revision`: read the space again.

A conversation is in one space at most. `conversation.create {space_id}` starts
one in a space, and `space.add_conversation` moves one there. It does not enter
or leave one while it has an active run (`conflict`, `run_active`); neither is a
space deleted while one of its conversations has one. A fork starts in the space
of its source, and deleting a conversation takes it out of its space.

`space.delete` keeps the conversations, in no space, unless `conversations` is
`"delete"`. That needs the space's current `delete_fingerprint` as
`fingerprint`, which stands for exactly the conversations in it: without it, or
when a conversation has come or gone since, the call is `conflict` with
`data.reason = "confirmation_required"` and the number of `conversations`, and
nothing is deleted. A client asks the user before it sends the fingerprint. An
empty space needs none. The conversations go as with `conversation.delete`, in
one transaction with the space. An `unreadable` space can be deleted too.

`space.create`, `update`, `archive` and `delete` publish `space.changed` with the
`space_id`, so every open window can read the spaces again, and which
conversations are in them. `space.add_conversation`, `space.remove_conversation`
and each conversation deleted with its space publish `conversation.changed`. The
events say nothing else, because the event log is not encrypted.

## Refusals

A refusal has `data.reason`:

| `reason` | Code | When |
| --- | --- | --- |
| `invalid_space` | `invalid_params` | a setting breaks its rule; `field` names it |
| `name_taken` | `conflict` | another space has the name |
| `too_many_spaces` | `conflict` | the drive holds 500 spaces already |
| `space_changed` | `conflict` | the space has a later `revision` |
| `confirmation_required` | `conflict` | other `conversations` would be deleted than were confirmed |
| `run_active` | `conflict` | a conversation concerned has an active run |
| `unreadable` | `conflict` | `space.get`, `update` or `archive` of a space `space.list` names as `unreadable`: it is damaged, or a newer daemon saved it |
