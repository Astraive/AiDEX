/**
 * The names a mock host uses on `window`. Neither may ever appear in a built app; the release specs
 * search the static exports for `MOCK_MARKER`, which both start with.
 */
export type MockWindow<Options, Host> = {
  __AIDEX_MOCK__?: Options;
  __AIDEX_MOCK_HOST__?: Host;
};

export const MOCK_MARKER = "__AIDEX_MOCK";
