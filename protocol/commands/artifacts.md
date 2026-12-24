# `artifact.*`

Documents, code, plans and web pages that runs of a conversation produced.

Transport, error codes and the other domains are in [README.md](README.md).

| Method | Params | Result |
| --- | --- | --- |
| `artifact.list` | `{session_id, offset?, limit?}` (native conversation id; `limit` 1-100, default 100) | `{artifacts: [ArtifactMeta...], total_artifacts, offset, next_offset, truncated}`, newest first |
| `artifact.get` | `{id}` | `ArtifactMeta` |
| `artifact.read` | `{id, offset?, limit?}` (byte `offset`, default 0; `limit` default and maximum 65536, larger values are clamped) | `{id, encoding: "utf8"\|"base64", content, offset, next_offset, total_bytes, sha256}`; `utf8` pages start and end on character boundaries (an `offset` inside a character is `invalid_params`), and `next_offset` is `null` on the last page |
| `artifact.delete` | `{id}` | `{deleted: bool}` (`false` when no such artifact exists); the encrypted bytes are removed too |
| `artifact.plan.update` | `{id, status: "active"\|"superseded"\|"completed"}` | `ArtifactMeta`; only `plan` artifacts (`conflict` otherwise); making a plan `active` supersedes the conversation's other active plan |

`ArtifactMeta` is `{id: "art_<ULID>", session_id, run_id, name, kind: "document"|"code"|"data"|"diagram"|"plan"|"web_page"|"other", mime, language, size, sha256, encoding: "utf8"|"base64", plan_status: "active"|"superseded"|"completed"|null, created_at, updated_at}` (`run_id` and `language` may be `null`; `plan_status` is set exactly for `plan` artifacts; `sha256` is of the plaintext; times are Unix milliseconds). Artifacts belong to native conversations and live in the encrypted native store: names, metadata, and bytes (at most 16 MiB; above 1 MiB in encrypted blob files) are sealed with the vault-held record key, so every `artifact.*` method needs an unlocked vault (`vault_locked` otherwise). There is no RPC that creates artifacts: the native harness produces them, and deleting a conversation deletes its artifacts. Unknown artifacts and conversations are `not_found`; malformed parameters, an `offset` beyond `total_bytes`, and a zero `limit` are `invalid_params`; an artifact whose encrypted bytes fail authentication is `conflict`.
