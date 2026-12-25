import type { SessionDetail } from "../../dto/sessions";

/** What the daemon keeps beside a conversation, and the commands it has applied. */
export type Meta = {
  updated_at?: number;
  archived_at?: number;
  snoozed_until?: number;
  settled_at?: number;
  unread?: boolean;
  space_id?: string;
  commands: Map<string, string>;
};

const metas = new WeakMap<SessionDetail, Meta>();

export function metaOf(session: SessionDetail): Meta {
  const meta = metas.get(session) ?? { commands: new Map<string, string>() };
  metas.set(session, meta);
  return meta;
}

/** A run of `session` goes on only once the user has answered: it is no longer put aside in any way. */
export function waitForUser(session: SessionDetail): void {
  const meta = metaOf(session);
  delete meta.archived_at;
  delete meta.snoozed_until;
  delete meta.settled_at;
  meta.unread = true;
}
