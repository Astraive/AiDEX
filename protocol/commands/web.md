# `web.*`

Web search and fetch for runs, and opening a result in the browser.

Transport, error codes and the other domains are in [README.md](README.md).

| Method | Params | Result |
| --- | --- | --- |
| `web.settings.get` | none | `WebSettingsView` (defaults when `private_config/web.toml` does not exist; reading never creates it) |
| `web.settings.set` | `{enabled?, provider?: "brave"\|"tavily"\|"exa"\|"searxng"\|"duckduckgo", endpoint?: string\|null, secret_name?: string\|null, max_results?: 1-10, fetch_enabled?}` | `WebSettingsView`; omitted fields stay, `null` (or `""`) clears `endpoint`/`secret_name`, and changing `provider` clears `secret_name` unless the same patch names one (a key never follows a provider change). Unknown fields (a key value) are `invalid_params`; a key is stored only with `vault.secret.set` for `process:web` |
| `web.providers` | none | `{providers: [{id, display_name, icon, description, requires_key, accepts_key, requires_endpoint, endpoint, key_url, docs_url}...]}` in presentation order; `icon` is the brand icon key (`brave`, `tavily`, `exa`, `searxng`, `duckduckgo`) |
| `web.test` | `{query, max_results?: 1-10, settings?: <web.settings.set patch>}` | `{provider, results: [SearchResult...], elapsed_ms}`; runs one search with the stored settings (plus the unsaved `settings` patch, which is not stored), whether or not `enabled` is on |
| `web.open` | `{url}` | `{opened: true}`; opens a result link in the system browser after strict validation (absolute http(s), a host, no credentials, whitespace, or control characters, at most 4096 bytes); the system opener accepts only `https://` |

`WebSettingsView` is `{version: 1, enabled, provider, endpoint: string|null, secret_name: string|null, max_results, fetch_enabled, configured, problem?, credential_consumer: "process:web"}`: the closed-schema `private_config/web.toml` (secret *names* only) plus `configured` (`false` with a `problem` when SearXNG has no endpoint or a key provider has no `secret_name`).

`SearchResult` is `{title, url, snippet, published?, source: provider}` with plain-text titles and snippets and absolute http(s) URLs.

A search first asks the egress gate: the offline switch (`policy_denied`, `data.reason = "offline_refused"`), an emergency stop, then a `network.request` intent for the provider host under the active profile, privacy mode, network mode, and policy documents (`policy_denied`, `data.reason = "policy_denied"`; an approval verdict is refused, since a synchronous request cannot wait). Each decision is recorded as `policy.decision`. Only then is the key released, through a 30-second vault handle for `process:web` after a `secret.use` evaluation (`secret.granted`/`secret.revoked`); a locked vault is `vault_locked`.

Web errors carry `data.reason`: `invalid_request`, `invalid_url`, `invalid_settings`, `not_configured`, `target_refused`, `offline_refused`, `policy_denied`, `vault_locked`, `secret_not_found`, `secret_denied`, `secret_invalid`, `credential_unavailable`, `unauthorized` (the provider refused the key), `rate_limited` (HTTP 429, or a DuckDuckGo bot check), `http_error`, `unsupported_content_type`, `too_many_redirects`, `protocol`, `timeout`, `cancelled`, `unavailable`, or `io`; messages name hosts and providers, never a URL query, a header, a response body, or a key.

`web.open` errors are `invalid_params` (`invalid_url`), `invalid_argument` (`https_required`), `policy_denied` (`offline_refused`, checked before anything is launched), or `unavailable` (`browser_unavailable`).
