import type {
  ArtifactContent,
  ArtifactList,
  ArtifactListParams,
  ArtifactMeta,
  ArtifactPlanUpdateParams,
  ArtifactReadParams,
} from "../dto/artifacts";

/** Documents and plans a conversation produced. */
export type ArtifactsMethods = {
  "artifact.list": { params: ArtifactListParams; result: ArtifactList };
  "artifact.get": { params: { id: string }; result: ArtifactMeta };
  "artifact.read": { params: ArtifactReadParams; result: ArtifactContent };
  "artifact.delete": { params: { id: string }; result: { deleted: boolean } };
  "artifact.plan.update": { params: ArtifactPlanUpdateParams; result: ArtifactMeta };
};
