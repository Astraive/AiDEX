# `model.*`, `provider.*` and `network.*`

Models, the provider accounts that serve them, and the offline switch. The
model picker's favorites (`model.preferences.*`) are in
[settings.md](settings.md), account sign-in is in [auth.md](auth.md).

Transport, error codes and the other domains are in [README.md](README.md).

| Method | Params | Result |
| --- | --- | --- |
| `model.list` | none (absent, `null`, `[]`, `{}`), or `{refresh?: bool, provider_id?}` | `{models: [ModelDescriptor & {input?: {images: bool, pdf: bool}}...], failures: [{provider_id, kind, message}], default_model: ModelRef\|null, network: "online"\|"offline"}`; every enabled provider, reusing cached listings. `refresh` drops cached listings first; `provider_id` lists only that provider (an unknown or disabled one is a `failures` entry, not an error). `input` says whether the model reads image and PDF attachments through its provider account; it is computed on every listing and never persisted |
| `model.providers` | none | `{providers: [ProviderEntry...]}` ordered by id, disabled accounts included; opens no connection |
| `model.route` | `{task, privacy?, required_context?, needs_tools?, needs_json_schema?, secret_heavy?, model?: "provider/model"}` | `{decision: {task, privacy, primary, fallbacks, allow_remote, preferred_role, reasons, rejected: [{model, reason, ..., explanation}]}, model: ModelDescriptor, network, failures}` |
| `model.use` | `{provider_id, model_id}` | `{default_model, model: ModelDescriptor}` (persisted; the provider must list the model) |
| `model.default` | none | `{default_model: ModelRef\|null}` |
| `provider.add` | `{id, kind?: "openai-compatible", base_url, secret_name?, locality?: "remote", discover_models?, models?: [ModelConfig...], display_name?, preset_id?, enabled?: true}` | `ProviderEntry` |
| `provider.update` | as `provider.add` | `ProviderEntry`; the provider configuration is replaced as a whole. Of the account metadata, an absent field is kept and `null` clears it |
| `provider.patch` | `{id, display_name?: string\|null, enabled?}` | `ProviderEntry`; omitted fields stay, `null` clears the name. Runtime providers are `conflict` |
| `provider.presets` | none | `{presets: [ProviderPreset...]}` in presentation order |
| `provider.open_link` | `{preset_id, link: "api_key"\|"docs"}` | `{opened: true}`; opens the HTTPS link stored in that preset in the system browser. There is no URL parameter |
| `provider.remove` | `{id}` | `{removed: id}` (clears the default model if it pointed there; removing a ChatGPT account also signs it out, best effort) |
| `provider.health` | `{id}` | `{provider_id, status: "ready"\|"auth_required"\|"unavailable"\|"refused", error?, message?, latency_ms?, checked_at}` (a disabled account is `refused` without a connection) |
| `network.offline` | `{enabled}` | `{offline, network}` (persisted on the drive); turning it on also cancels active runs of conversations on an external runtime (before the runtime gate closes, so they settle as `cancelled`) and pending official runtime logins, ends every vendor process and official CLI command still running (an account status, import, or sign-out), and releases every launch parked for an approval (its temporary home is removed). Native runs continue; their remote requests are refused one by one. Offline is in effect, and this cleanup runs, even when persisting the switch fails |
| `network.status` | none | `{offline, network}` |

`ModelDescriptor` is `{model: {provider_id, model_id}, display_name, locality: "local"|"remote", context_window, max_output_tokens, capabilities: {chat, streaming, tool_calls: "native"|"structured"|"none", json_schema_output, vision, embeddings}, roles, cost, min_ram_bytes, source: "configured"|"discovered"|"catalog"|"assumed"}`.

No model method accepts or returns a credential value: `provider.add` takes a vault secret *name* (unknown fields such as `api_key` are invalid params).

Provider failures carry `data.kind` (`ProviderErrorKind`: `offline_refused` and `policy_denied` → -32021 `policy_denied`; `unauthorized` and `credential_unavailable` → -32020 `vault_locked`; `cancelled` → -32023; `invalid_request` and `context_overflow` → -32001; `model_not_found` → -32002; `unavailable`, `rate_limited`, `timeout`, `protocol`, `http` → -32022 `model_unavailable`). A failed route is -32022 (or -32002 for an unknown override) with `data: {kind: "no_route", reasons, rejected, failures}`.

`ProviderEntry` is `{descriptor: {id, kind, base_url, locality, auth: {type: "none"|"vault_secret", secret_name?}}, origin: "configured"|"runtime", display_name, preset_id, enabled, discover_models, declared_models: [ModelConfig...], catalog: {fetched_at, model_count, error: ProviderFailure|null}|null}`; `catalog` is the last listing this daemon recorded (kept in memory).

Account metadata (`display_name` 1-64 characters, `preset_id`, `enabled`) is stored in `private_config/provider-accounts.toml`, never in `providers.toml`, so an older daemon still loads `providers.toml` after `update.rollback`. A disabled account stays configured but is skipped by `model.list`, cannot be the default model, and is refused when a conversation runs on it (`unavailable`, "configured provider is unavailable"); disabling the account of the default model clears the default.

`ProviderPreset` is `{id, display_name, kind, base_url, discover_models, tool_calls, json_schema_output, authentication, oauth_supported, icon, category: "cloud"|"gateway"|"local"|"enterprise"|"custom", description, auth_methods: ["api_key"|"oauth_chatgpt"|"aws_sigv4"|"none"...], docs_url, api_key_url, key_placeholder}`.

`provider.open_link` resolves the URL only from the built-in preset table: an unknown preset or link is `invalid_params`, a preset without that link is `not_found`, offline mode is `policy_denied` with `data.reason = "offline_refused"`, and a browser that cannot be started is `unavailable` (`data.reason = "browser_unavailable"`; only Windows has an opener). The browser is started with fixed command text and the URL as environment data.
