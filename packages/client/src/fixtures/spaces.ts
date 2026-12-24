import type { RpcParams, RpcResult } from "../rpc";

export const spaceCreateParams = {
  color: "chart-2",
  defaults: {
    mode: "agent",
    model_id: "fake-model",
    provider_id: "fake",
  },
  icon: "folder",
  instructions: "Answer in short sentences.",
  memory_mode: "isolated",
  name: "Contract fixture",
  workspace_ids: ["wsp_01MAK5RHGEPEQ6ZB007NAVVTFW"],
} satisfies RpcParams<"space.create">;
export const spaceCreate = {
  color: "chart-2",
  conversations: 0,
  created_at: 1798108822320,
  defaults: {
    mode: "agent",
    model_id: "fake-model",
    provider_id: "fake",
    runtime_id: null,
  },
  delete_fingerprint: "c75a145606ec3ce439d9f90f9703b4ac0486dd1baf2a0065b93981e8392ba411",
  icon: "folder",
  id: "spc_01MAKT6ESG1MBHPXDZ5T2NCQN4",
  instructions: "Answer in short sentences.",
  memory_mode: "isolated",
  name: "Contract fixture",
  revision: 1,
  updated_at: 1798108822320,
  workspace_ids: ["wsp_01MAK5RHGEPEQ6ZB007NAVVTFW"],
} satisfies RpcResult<"space.create">;
export const spaceAddConversationParams = {
  session_id: "session_01MAKT6ESM28DHG2K535DMZ746",
  space_id: "spc_01MAKT6ESG1MBHPXDZ5T2NCQN4",
} satisfies RpcParams<"space.add_conversation">;
export const spaceAddConversation = {
  created_at: 1798108822324,
  id: "session_01MAKT6ESM28DHG2K535DMZ746",
  locked: false,
  mode: "chat",
  model_id: "fake-model",
  pinned: false,
  provider_id: "fake",
  space_id: "spc_01MAKT6ESG1MBHPXDZ5T2NCQN4",
  status: "idle",
  title: "Contract fixture",
  unread: false,
  updated_at: 1798108822325,
} satisfies RpcResult<"space.add_conversation">;
export const spaceUpdateParams = {
  expected_revision: 1,
  id: "spc_01MAKT6ESG1MBHPXDZ5T2NCQN4",
  patch: {
    defaults: {},
    name: "Contract fixture two",
  },
} satisfies RpcParams<"space.update">;
export const spaceUpdate = {
  color: "chart-2",
  conversations: 1,
  created_at: 1798108822320,
  defaults: {
    mode: null,
    model_id: null,
    provider_id: null,
    runtime_id: null,
  },
  delete_fingerprint: "124112be243c51141ebd7b5390ddf22579ff7462f20cac1172afe15fc1f80b12",
  icon: "folder",
  id: "spc_01MAKT6ESG1MBHPXDZ5T2NCQN4",
  instructions: "Answer in short sentences.",
  memory_mode: "isolated",
  name: "Contract fixture two",
  revision: 2,
  updated_at: 1798108822337,
  workspace_ids: ["wsp_01MAK5RHGEPEQ6ZB007NAVVTFW"],
} satisfies RpcResult<"space.update">;
export const spaceList = {
  spaces: [
    {
      archived_at: 1798108822345,
      color: "chart-2",
      conversations: 1,
      created_at: 1798108822320,
      icon: "folder",
      id: "spc_01MAKT6ESG1MBHPXDZ5T2NCQN4",
      name: "Contract fixture two",
      revision: 2,
      updated_at: 1798108822337,
    },
  ],
  unreadable: [],
} satisfies RpcResult<"space.list">;
export const spaceGet = {
  archived_at: 1798108822345,
  color: "chart-2",
  conversations: 1,
  created_at: 1798108822320,
  defaults: {
    mode: null,
    model_id: null,
    provider_id: null,
    runtime_id: null,
  },
  delete_fingerprint: "124112be243c51141ebd7b5390ddf22579ff7462f20cac1172afe15fc1f80b12",
  icon: "folder",
  id: "spc_01MAKT6ESG1MBHPXDZ5T2NCQN4",
  instructions: "Answer in short sentences.",
  memory_mode: "isolated",
  name: "Contract fixture two",
  revision: 2,
  updated_at: 1798108822337,
  workspace_ids: ["wsp_01MAK5RHGEPEQ6ZB007NAVVTFW"],
} satisfies RpcResult<"space.get">;
export const spaceDeleteParams = {
  conversations: "delete",
  fingerprint: "124112be243c51141ebd7b5390ddf22579ff7462f20cac1172afe15fc1f80b12",
  id: "spc_01MAKT6ESG1MBHPXDZ5T2NCQN4",
} satisfies RpcParams<"space.delete">;
export const spaceDelete = {
  conversations_deleted: 1,
  conversations_kept: 0,
  deleted: true,
} satisfies RpcResult<"space.delete">;
