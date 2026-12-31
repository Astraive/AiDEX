import type {
  ModelRef,
  NetworkStatus,
  ProviderAccount,
  ProviderAddParams,
  ProviderFailure,
  ProviderKind,
  ProviderModel,
  ProviderPreset,
} from "../../dto/models";
import type { ModelsMethods } from "../../methods/models";
import { find, type Handlers } from "../handlers";
import { isoAgo, type DesktopState } from "./state";

const unauthorized: ProviderFailure = {
  provider_id: "openrouter",
  kind: "unauthorized",
  message: "401 Unauthorized",
};

const account = (
  id: string,
  display_name: string,
  kind: ProviderKind,
  model_count: number,
  error: ProviderFailure | null = null,
): ProviderAccount => ({
  descriptor: {
    id,
    kind,
    base_url: null,
    locality: "remote",
    auth: { type: "vault_secret", secret_name: `${id}-key` },
  },
  origin: "configured",
  display_name,
  preset_id: id,
  enabled: true,
  discover_models: true,
  declared_models: [],
  catalog: { fetched_at: isoAgo(6), model_count, error },
});

const model = (
  provider_id: string,
  model_id: string,
  display_name: string,
  context_window: number,
  input_per_million: number,
  output_per_million: number,
): ProviderModel => ({
  model: { provider_id, model_id },
  display_name,
  locality: "remote",
  context_window,
  max_output_tokens: 32_000,
  capabilities: {
    chat: true,
    streaming: true,
    tool_calls: "native",
    json_schema_output: true,
    vision: true,
    embeddings: false,
  },
  roles: ["code", "general"],
  cost: { input_per_million, output_per_million },
  min_ram_bytes: null,
  source: "catalog",
  input: { images: true, pdf: true },
});
const liveModels = [
  model("anthropic", "claude-sonnet", "Claude Sonnet", 200_000, 3, 15),
  model("anthropic", "claude-opus", "Claude Opus", 200_000, 5, 25),
  model("anthropic", "claude-haiku", "Claude Haiku", 200_000, 1, 5),
  model("openai", "gpt-codex", "GPT Codex", 400_000, 1.25, 10),
  model("openai", "gpt-mini", "GPT Mini", 400_000, 0.25, 2),
];

const preset = (
  id: string,
  display_name: string,
  kind: ProviderKind,
  category: ProviderPreset["category"],
  description: string,
): ProviderPreset => {
  const local = category === "local";
  const oauth_supported = id === "openai";
  return {
    id,
    display_name,
    kind,
    base_url: local ? "http://127.0.0.1:11434/v1" : `https://api.${id}.example/v1`,
    discover_models: true,
    tool_calls: true,
    json_schema_output: true,
    authentication: local ? "none" : "api_key_vault",
    oauth_supported,
    icon: id,
    category,
    description,
    auth_methods: local ? ["none"] : oauth_supported ? ["oauth_chatgpt", "api_key"] : ["api_key"],
    docs_url: `https://${id}.example/docs`,
    api_key_url: local ? null : `https://${id}.example/keys`,
    key_placeholder: local ? null : "sk-...",
  };
};
const presets = [
  preset("openai", "OpenAI", "openai-responses", "cloud", "GPT models, by key or ChatGPT plan."),
  preset("anthropic", "Anthropic", "anthropic", "cloud", "Claude models."),
  preset("gemini", "Google Gemini", "gemini", "cloud", "Gemini models."),
  preset("groq", "Groq", "openai-compatible", "cloud", "Fast open models."),
  preset("openrouter", "OpenRouter", "openai-compatible", "gateway", "Many vendors behind one key."),
  preset("ollama", "Ollama", "openai-compatible", "local", "Models running on this computer."),
];

export function modelsHandlers(state: DesktopState): Handlers<ModelsMethods> {
  // Only a provider the drive has lists models.
  const listed = () =>
    liveModels.filter(({ model: { provider_id } }) =>
      providers.some(({ descriptor }) => descriptor.id === provider_id),
    );
  const unkeyed: ProviderFailure = {
    provider_id: "anthropic",
    kind: "credential_unavailable",
    message: "the vault has no key for this provider",
  };
  let providers = state.scenario === "no-provider"
    ? [account("anthropic", "Anthropic", "anthropic", 0, unkeyed)]
    : state.empty
    ? []
    : [
        account("anthropic", "Anthropic", "anthropic", 3),
        account("openai", "OpenAI", "openai-responses", 2),
        account("openrouter", "OpenRouter", "openai-compatible", 0, unauthorized),
      ];
  let selected: ModelRef | null = state.empty || state.scenario === "no-provider" ? null : liveModels[0].model;
  let network: NetworkStatus = { network: "online", offline: false };

  const defaultModel = () => {
    const found = listed().find(
      ({ model: { provider_id, model_id } }) =>
        provider_id === selected?.provider_id && model_id === selected.model_id,
    );
    return { default_model: selected, ...(found ? { model: found } : {}) };
  };
  const byId = (id: string) => find(providers, ({ descriptor }) => descriptor.id === id, "provider");
  const save = (id: string, changes: Partial<ProviderAccount>) => {
    const saved = { ...byId(id), ...changes };
    providers = providers.map((provider) => (provider.descriptor.id === id ? saved : provider));
    return saved;
  };
  const configured = (params: ProviderAddParams): ProviderAccount => ({
    ...account(params.id, params.display_name ?? params.id, params.kind, 0),
    preset_id: params.preset_id ?? null,
    enabled: params.enabled ?? true,
  });

  return {
    "model.list": (params) => ({
      models: listed().filter(
        ({ model: { provider_id } }) =>
          (!params?.provider_id || provider_id === params.provider_id) &&
          !(state.scenario === "no-provider" && provider_id === unkeyed.provider_id),
      ),
      failures: state.scenario === "no-provider" ? [unkeyed] : state.empty ? [] : [unauthorized],
      default_model: selected,
      network: network.network,
    }),
    "model.providers": () => ({ providers }),
    "model.default": defaultModel,
    "model.use": (ref) => {
      selected = ref;
      return defaultModel();
    },
    "network.status": () => network,
    "network.offline": ({ enabled }) =>
      (network = { offline: enabled, network: enabled ? "offline" : "online" }),
    "provider.presets": () => ({ presets }),
    "provider.add": (params) => {
      const added = configured(params);
      providers = [...providers, added];
      return added;
    },
    "provider.update": (params) => save(params.id, configured(params)),
    "provider.patch": ({ id, display_name, enabled }) =>
      save(id, {
        ...(display_name === undefined ? {} : { display_name }),
        ...(enabled === undefined ? {} : { enabled }),
      }),
    "provider.remove": ({ id }) => {
      const removed = byId(id);
      providers = providers.filter((provider) => provider !== removed);
      return { removed: id };
    },
    "provider.health": ({ id }) => {
      const checked_at = new Date().toISOString();
      const error = byId(id).catalog?.error;
      return error
        ? {
            provider_id: id,
            status: "auth_required",
            error: error.kind,
            message: error.message,
            checked_at,
          }
        : { provider_id: id, status: "ready", latency_ms: 212, checked_at };
    },
    "provider.open_link": () => ({ opened: true }),
  };
}
