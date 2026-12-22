import type { SearchProvider, WebProviderInfo, WebSettingsView } from "../../dto/web";
import type { WebMethods } from "../../methods/web";
import type { Handlers } from "../handlers";
import type { DesktopState } from "./state";

const provider = (
  id: SearchProvider,
  display_name: string,
  description: string,
  extra: Partial<WebProviderInfo> = {},
): WebProviderInfo => ({
  id,
  display_name,
  icon: id,
  description,
  requires_key: true,
  accepts_key: true,
  requires_endpoint: false,
  endpoint: `https://api.${id}.example/search`,
  key_url: `https://${id}.example/keys`,
  docs_url: `https://${id}.example/docs`,
  ...extra,
});
const keyless = { requires_key: false, accepts_key: false, key_url: null };
const providers = [
  provider("brave", "Brave Search", "Independent web index. Needs an API key."),
  provider("searxng", "SearXNG", "Your own SearXNG instance. No key needed.", {
    ...keyless,
    requires_endpoint: true,
    endpoint: null,
  }),
  provider("duckduckgo", "DuckDuckGo", "Instant answers only. No key needed.", keyless),
];

export function webHandlers(state: DesktopState): Handlers<WebMethods> {
  let settings: WebSettingsView = {
    version: 1,
    enabled: !state.empty,
    provider: state.empty ? "duckduckgo" : "brave",
    endpoint: null,
    secret_name: state.empty ? null : "brave-key",
    max_results: 5,
    fetch_enabled: true,
    configured: true,
    credential_consumer: "process:web",
  };
  return {
    "web.settings.get": () => settings,
    "web.settings.set": (patch) => (settings = { ...settings, ...patch }),
    "web.providers": () => ({ providers }),
    "web.open": () => ({ opened: true }),
  };
}
