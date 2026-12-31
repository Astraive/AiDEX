// The details of a model are opened from its provider's list or from Local models; the route's tab
// keeps which, so Back and the settings navigation agree with where the user came from.
import type { Route } from "../../lib/routes";
import { parseModelKey } from "./catalog/modelKeys";
import { providerSelectionId } from "./providers/selection";

export const modelRoute = (key: string, from: "providers" | "local"): Route => ({ page: "model", id: key, tab: from });

export const isFromLocalModels = ({ page, tab }: Route): boolean => page === "model" && tab === "local";

/** The list the details were opened from, with the model's provider selected in it. */
export function listOfModel(route: Route): { label: string; route: Route } {
  if (isFromLocalModels(route)) return { label: "Local models", route: { page: "models", tab: "local" } };
  const target = parseModelKey(route.id);
  const id = target?.kind === "native" ? providerSelectionId("provider", target.providerId) : undefined;
  return { label: "Models and providers", route: { page: "models", tab: "providers", ...(id ? { id } : {}) } };
}
