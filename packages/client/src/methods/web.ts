import type {
  WebProviderInfo,
  WebSettingsPatch,
  WebSettingsView,
  WebTestParams,
  WebTestResult,
} from "../dto/web";

/** Web search settings and results. */
export type WebMethods = {
  "web.settings.get": { params: undefined; result: WebSettingsView };
  "web.settings.set": { params: WebSettingsPatch; result: WebSettingsView };
  "web.providers": { params: undefined; result: { providers: WebProviderInfo[] } };
  "web.test": { params: WebTestParams; result: WebTestResult };
  /** Opens an https URL from a result in the system browser after strict validation. */
  "web.open": { params: { url: string }; result: { opened: true } };
};
