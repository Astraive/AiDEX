import type { ArtifactsMethods } from "../../methods/artifacts";
import { find, pageOf, type Handlers } from "../handlers";
import { plan } from "./conversationRecords";
import { whileUnlocked, type DesktopState } from "./state";

export function artifactsHandlers(state: DesktopState): Handlers<ArtifactsMethods> {
  const artifacts = state.empty ? [] : [plan];
  const byId = (id: string) => find(artifacts, ({ meta }) => meta.id === id, "artifact");

  return whileUnlocked<Handlers<ArtifactsMethods>>(state, {
    "artifact.list": ({ session_id, ...params }) => {
      const metas = artifacts.map(({ meta }) => meta);
      const { items, total, page } = pageOf(
        metas.filter((meta) => meta.session_id === session_id),
        params,
      );
      return { artifacts: items, total_artifacts: total, ...page };
    },
    "artifact.get": ({ id }) => byId(id).meta,
    "artifact.read": ({ id }) => {
      const { meta, content } = byId(id);
      return {
        id,
        encoding: "utf8",
        content,
        offset: 0,
        next_offset: null,
        total_bytes: meta.size,
        sha256: meta.sha256,
      };
    },
  });
}
