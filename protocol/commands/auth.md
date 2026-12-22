# `auth.*`

Sign-in to a provider account in the browser (ChatGPT). The token exchange stays
in the daemon: no method accepts or returns a token. The accounts themselves are
`provider.*` in [models.md](models.md); sign-in of an external runtime is
`runtime.auth.*` and `runtime.login.*` in [runtime.md](runtime.md).

Transport, error codes and the other domains are in [README.md](README.md).

| Method | Params | Result |
| --- | --- | --- |
| `auth.start` | `{provider_id, method: "chatgpt"}` | `{flow_id, provider_id, authorization_url, expires_at}` (Unix milliseconds) of a browser sign-in; the client opens the URL with `auth.open`. `provider_id` in the result is the account the sign-in will create or reconnect: an existing account that is not a ChatGPT sign-in is never replaced, and a new id is chosen instead |
| `auth.status` | `{flow_id}` or `{provider_id}` (`flow_id` wins when both are given) | `AuthStatus` of that sign-in or account |
| `auth.cancel` | `{flow_id}` | `AuthStatus`; a sign-in that is no longer pending keeps its state |
| `auth.disconnect` | `{provider_id}` | `AuthStatus`; the tokens are revoked at the provider and removed from the vault. They are removed also when the revocation cannot be confirmed, and `error` then says so |
| `auth.open` | `{authorization_url}` | `{opened: true}`; opens the page of a pending sign-in in the system browser. A URL that is not one of a pending sign-in is `invalid_argument` |

`AuthStatus` is `{state: "pending"|"connected"|"failed"|"cancelled"|"expired"|"disconnected", provider_id, account_label: string|null, error: string|null}`. A provider that never signed in is `disconnected`.

Errors carry `data.reason`: `vault_locked` (-32020), `invalid_auth_request` (-32001), `auth_not_found` (-32002), `auth_pending` (-32004: a sign-in of that account is already pending), and `unavailable` (-32006) with `offline_refused`, `auth_unavailable`, `token_exchange_network_failed`, `token_exchange_rejected`, `invalid_token_response`, `identity_keys_unavailable`, `reauthorization_required`, `consent_denied`, `chatgpt_plan_permission_missing`, `invalid_identity_token`, or `invalid_auth_callback`.
