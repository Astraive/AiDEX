// What the screens say about Oh My Pi, from `runtime.health` and `runtime.catalog`.
import type { RuntimeConfig, RuntimeDriverInfo, RuntimeHealth } from "@aidex/client/dto/runtime";
import { PERMISSION_LABELS } from "../../chat/continuation/permissions";
import { BUNDLED_OMP, supportsModelDiscovery } from "./runtimes";

/** How a program is named where the person sees it. */
export function ompProgramName(executable: string): string {
  return executable === BUNDLED_OMP ? "The Oh My Pi that comes with AiDEX" : executable;
}

/** Where the Oh My Pi that would start was found. */
export function ompSourceText(executable: string, report: RuntimeHealth | null): string {
  const source = report?.executable_source ?? (executable === BUNDLED_OMP ? "bundle" : null);
  switch (source) {
    case "bundle":
      return "Comes with AiDEX";
    case "configured":
      return `Chosen in its settings: ${executable}`;
    case "override":
      return "Named by the AIDEX_OMP setting of this computer";
    case "path":
      return "Installed on this computer";
    default:
      return report ? "Not found" : "Not checked yet";
  }
}

/** Its version and whether AiDEX is tested with it. */
export function ompVersionText(report: RuntimeHealth | null): string {
  if (!report?.version) return "Not known yet";
  if (report.compatibility === "tested") return `${report.version}, tested with AiDEX`;
  if (report.compatibility === "untested") {
    const tested = report.tested_version ? ` AiDEX is tested with ${report.tested_version}.` : "";
    return `${report.version}, not tested with AiDEX.${tested}`;
  }
  return report.version;
}

/** How Oh My Pi signs in. It never says it is signed in unless AiDEX Core confirmed it. */
export function ompAccountText(runtime: Pick<RuntimeConfig, "auth">, report: RuntimeHealth | null): string {
  if (report?.authenticated) return "Signed in";
  if (runtime.auth.kind === "vault") return "Uses an API key kept in the drive vault. Not checked with the provider.";
  return "AiDEX passes it no key. Its sign-in is not checked.";
}

/** What the driver says it can do, in words. */
export function ompCapabilities(driver: RuntimeDriverInfo): string[] {
  return [
    ...(driver.modes.includes("agent") ? ["Works as an agent inside a project"] : []),
    ...(driver.permission_modes.length
      ? [`Permissions: ${driver.permission_modes.map((mode) => PERMISSION_LABELS[mode]).join(", ")}`]
      : []),
    ...(supportsModelDiscovery(driver.driver) ? ["Lists the models it can use"] : []),
    ...(driver.auth_methods.includes("vault") ? ["Can use an API key from the drive vault"] : []),
  ];
}

/** Every limitation AiDEX Core reports for the driver and for this runtime, once each. */
export function ompLimitations(driver: RuntimeDriverInfo | undefined, report: RuntimeHealth | null): string[] {
  return [...new Set([...(driver?.limitations ?? []), ...(report?.limitations ?? [])])];
}
