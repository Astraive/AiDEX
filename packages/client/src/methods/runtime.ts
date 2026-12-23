import type { AuthFlowStart, AuthFlowStatus } from "../dto/auth";
import type {
  RuntimeAccountStatus,
  RuntimeConfig,
  RuntimeDriver,
  RuntimeDriverInfo,
  RuntimeHealth,
  RuntimeInstallResult,
  RuntimeLoginStatus,
  RuntimeModel,
} from "../dto/runtime";

/** External agent runtimes, their models, and their accounts. */
export type RuntimeMethods = {
  "runtime.catalog": { params: undefined; result: RuntimeDriverInfo[] };
  "runtime.list": { params: undefined; result: { runtimes: RuntimeConfig[] } };
  "runtime.add": { params: RuntimeConfig; result: RuntimeConfig };
  "runtime.update": { params: RuntimeConfig; result: RuntimeConfig };
  "runtime.remove": { params: { id: string }; result: { removed: boolean } };
  "runtime.config.get": { params: { id: string }; result: RuntimeConfig };
  /** Adds or replaces a runtime without the id checks of `runtime.add` and `runtime.update`. */
  "runtime.config.save": { params: RuntimeConfig; result: RuntimeConfig };
  "runtime.health": { params: { id: string }; result: RuntimeHealth };
  "runtime.models": { params: { id: string }; result: { models: RuntimeModel[] } };
  "runtime.install": {
    params: { driver: RuntimeDriver; source?: string };
    result: RuntimeInstallResult;
  };
  "runtime.auth.start": { params: { id: string }; result: AuthFlowStart };
  "runtime.auth.status": {
    params: { id: string; flow_id?: string };
    result: AuthFlowStatus;
  };
  "runtime.auth.cancel": {
    params: { id: string; flow_id: string };
    result: AuthFlowStatus;
  };
  /** A managed runtime account (Codex only); never returns credential bytes. */
  "runtime.account.status": { params: { id: string }; result: RuntimeAccountStatus };
  /**
   * Imports an explicit absolute `auth.json` file (or its directory) into the runtime's encrypted
   * account profile once the official CLI confirms it.
   */
  "runtime.profile.import": {
    params: { id: string; source: string };
    result: RuntimeAccountStatus;
  };
  /** Starts the official CLI's browser login in an app-owned temporary home. */
  "runtime.login.start": { params: { id: string }; result: RuntimeLoginStatus };
  "runtime.login.status": {
    params: { id: string; flow_id: string };
    result: RuntimeLoginStatus;
  };
  "runtime.login.cancel": {
    params: { id: string; flow_id: string };
    result: RuntimeLoginStatus;
  };
  /** Signs out and removes the runtime's encrypted account profile and session snapshots. */
  "runtime.login.logout": { params: { id: string }; result: RuntimeAccountStatus };
};
