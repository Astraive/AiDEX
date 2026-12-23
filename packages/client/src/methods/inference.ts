import type {
  InferenceCatalog,
  InferenceOptions,
  InferenceRuntime,
  InferenceStatus,
  ManagedModel,
} from "../dto/inference";

/** Local models and the engine that runs them. */
export type InferenceMethods = {
  "inference.catalog": { params: undefined; result: InferenceCatalog };
  "inference.status": { params: undefined; result: InferenceStatus };
  "inference.import": {
    params: { source: string; name?: string };
    result: ManagedModel;
  };
  "inference.runtime.install": {
    params: { source?: string };
    result: InferenceRuntime;
  };
  "inference.start": { params: InferenceOptions; result: InferenceStatus };
  "inference.stop": { params: undefined; result: InferenceStatus };
  "inference.cancel": { params: undefined; result: { cancelled: boolean } };
  "inference.model.remove": {
    params: { id: string };
    result: { removed: boolean };
  };
};
