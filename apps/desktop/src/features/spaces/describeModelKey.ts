import { describeCurrentModel } from "../chat/currentModel";
import type { ProviderCatalog } from "../model-manager/catalog/ProviderCatalog";

/** The name of a saved model, also of one that is not there any more. */
export const describeModelKey = (key: string, catalog: ProviderCatalog): string =>
  describeCurrentModel({ key, state: "unlisted", origin: "draft" }, catalog).name;
