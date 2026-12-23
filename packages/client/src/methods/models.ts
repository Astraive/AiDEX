import type {
  DefaultModel,
  ModelList,
  ModelListParams,
  NetworkStatus,
  ProviderAccount,
  ProviderAddParams,
  ProviderHealth,
  ProviderPatchParams,
  ProviderPreset,
} from "../dto/models";

/** Model providers, their models, and offline mode. */
export type ModelsMethods = {
  "model.list": { params: ModelListParams | undefined; result: ModelList };
  "model.providers": {
    params: undefined;
    result: { providers: ProviderAccount[] };
  };
  "model.use": {
    params: { provider_id: string; model_id: string };
    result: DefaultModel;
  };
  "model.default": { params: undefined; result: DefaultModel };
  "network.status": { params: undefined; result: NetworkStatus };
  /** Turns offline mode on or off; while it is on, AiDEX refuses network use. */
  "network.offline": { params: { enabled: boolean }; result: NetworkStatus };
  "provider.presets": {
    params: undefined;
    result: { presets: ProviderPreset[] };
  };
  "provider.add": { params: ProviderAddParams; result: ProviderAccount };
  "provider.update": { params: ProviderAddParams; result: ProviderAccount };
  "provider.patch": { params: ProviderPatchParams; result: ProviderAccount };
  "provider.remove": { params: { id: string }; result: { removed: string } };
  "provider.health": { params: { id: string }; result: ProviderHealth };
  /** Opens a preset's own API-key or docs page in the system browser; never takes a URL. */
  "provider.open_link": {
    params: { preset_id: string; link: "api_key" | "docs" };
    result: { opened: true };
  };
};
