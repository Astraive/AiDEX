import type {
  PluginDetail,
  PluginInstallOutcome,
  PluginInstallParams,
  PluginList,
  PluginSetEnabledParams,
  PluginSummary,
  PluginTrustParams,
  PluginUninstalled,
} from "../dto/plugins";

/** Installed plugins. */
export type PluginsMethods = {
  "plugin.list": { params: undefined; result: PluginList };
  "plugin.show": { params: { name: string }; result: PluginDetail };
  "plugin.install": { params: PluginInstallParams; result: PluginInstallOutcome };
  "plugin.trust": { params: PluginTrustParams; result: PluginSummary };
  "plugin.set_enabled": { params: PluginSetEnabledParams; result: PluginSummary };
  "plugin.uninstall": { params: { name: string }; result: PluginUninstalled };
};
