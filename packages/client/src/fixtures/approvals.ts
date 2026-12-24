import type { RpcParams, RpcResult } from "../rpc";

export const approvalListParams = {
  status: "pending",
  offset: 0,
  limit: 5,
} satisfies RpcParams<"approval.list">;
export const approvalList = {
  approvals: [],
  next_offset: null,
  offset: 0,
  total_approvals: 0,
  truncated: false,
} satisfies RpcResult<"approval.list">;

/** A file write whose arguments and preview are longer than the list sends. */
export const cutApprovalListParams = {
  run_id: "run_01MAJAB5S2DB5QXCVM1ME0DF9T",
  status: "pending",
  offset: 0,
  limit: 5,
} satisfies RpcParams<"approval.list">;
export const cutApprovalList = {
  approvals: [
    {
      arguments: {
        content: "export const status1 = \"Order 1 is on its way\";\nexport const status2 = \"Order 2 is on its way\";\nexport const status3 = \"Order 3 is on its way\";\nexport const status4 = \"Order 4 is on its way\";\nexport const status5 = \"Order 5 is on its way\";\nexport const status6 = \"Order 6 is on its way\";\nexport const status7 = \"Order 7 is on its way\";\nexport const status8 = \"Order 8 is on its way\";\nexport const status9 = \"Order 9 is on its way\";\nexport const status10 = \"Order 10 is on its way\";\nexport const status11 = \"Order",
        create_only: false,
        expected_sha256: null,
        path: "status.ts",
      },
      arguments_bytes: 906,
      arguments_truncated: true,
      fingerprint: "5bf32d5ee5c3ec6c8f0b3f097aca37b3f0bfa9d3288e755795c1689af5bc3aea",
      id: "approval_01MAJAB5W8Q7666RKBVT3FW0X6",
      preview: {
        files: [
          {
            additions: 16,
            after_sha256: "6674146e754a093b8ff825cfa340a8f3b0fb34f48af94e9c79b00a385b88677c",
            before_sha256: null,
            binary: false,
            deletions: 0,
            kind: "created",
            path: "status.ts",
            truncated: false,
            unified: "--- /dev/null\n+++ b/status.ts\n@@ -0,0 +1,16 @@\n+export const status1 = \"Order 1 is on its way\";\n+export const status2 = \"Order 2 is on its way\";\n+export const status3 = \"Order 3 is on its way\";\n+export const status4 = \"Order 4 is on its way\";\n+export const status5 = \"Order 5 is on its way\";\n+export const status6 = \"Order 6 is on its way\";\n+export const status7 = \"Order 7 is on its way\";\n+export const status8 = \"Order 8 is on its way\";\n+export const status9 = \"Order 9 is on its way\";\n+export const status10 =",
          },
        ],
        files_omitted: 0,
      },
      preview_truncated: true,
      run_id: "run_01MAJAB5S2DB5QXCVM1ME0DF9T",
      runtime_id: null,
      runtime_ref_omitted: false,
      runtime_request_id: null,
      status: "pending",
      tool_name: "fs_write",
    },
  ],
  next_offset: null,
  offset: 0,
  total_approvals: 1,
  truncated: false,
} satisfies RpcResult<"approval.list">;

/** The first 16 bytes of its arguments, then all of them. */
export const approvalArgumentsPageParams = {
  id: "approval_01MAJAB5W8Q7666RKBVT3FW0X6",
  offset: 0,
  limit: 16,
} satisfies RpcParams<"approval.arguments">;
export const approvalArgumentsPage = {
  content: "{\"content\":\"expo",
  digest: "a40ad794d5f6db088963896588e7ba368a02c9aad89a4cbb49f52a49088193a8",
  exists: true,
  next_offset: 16,
  offset: 0,
  total_bytes: 906,
  truncated: true,
} satisfies RpcResult<"approval.arguments">;
export const approvalArgumentsParams = {
  id: "approval_01MAJAB5W8Q7666RKBVT3FW0X6",
  offset: 0,
  limit: 65536,
} satisfies RpcParams<"approval.arguments">;
export const approvalArguments = {
  content: "{\"content\":\"export const status1 = \\\"Order 1 is on its way\\\";\\nexport const status2 = \\\"Order 2 is on its way\\\";\\nexport const status3 = \\\"Order 3 is on its way\\\";\\nexport const status4 = \\\"Order 4 is on its way\\\";\\nexport const status5 = \\\"Order 5 is on its way\\\";\\nexport const status6 = \\\"Order 6 is on its way\\\";\\nexport const status7 = \\\"Order 7 is on its way\\\";\\nexport const status8 = \\\"Order 8 is on its way\\\";\\nexport const status9 = \\\"Order 9 is on its way\\\";\\nexport const status10 = \\\"Order 10 is on its way\\\";\\nexport const status11 = \\\"Order 11 is on its way\\\";\\nexport const status12 = \\\"Order 12 is on its way\\\";\\nexport const status13 = \\\"Order 13 is on its way\\\";\\nexport const status14 = \\\"Order 14 is on its way\\\";\\nexport const status15 = \\\"Order 15 is on its way\\\";\\nexport const status16 = \\\"Order 16 is on its way\\\";\\n\",\"create_only\":false,\"expected_sha256\":null,\"path\":\"status.ts\"}",
  digest: "a40ad794d5f6db088963896588e7ba368a02c9aad89a4cbb49f52a49088193a8",
  exists: true,
  next_offset: null,
  offset: 0,
  total_bytes: 906,
  truncated: false,
} satisfies RpcResult<"approval.arguments">;

export const approvalPreviewParams = {
  id: "approval_01MAJAB5W8Q7666RKBVT3FW0X6",
  offset: 0,
  limit: 65536,
} satisfies RpcParams<"approval.preview">;
export const approvalPreview = {
  content: "{\"files\":[{\"additions\":16,\"after_sha256\":\"6674146e754a093b8ff825cfa340a8f3b0fb34f48af94e9c79b00a385b88677c\",\"before_sha256\":null,\"binary\":false,\"deletions\":0,\"kind\":\"created\",\"path\":\"status.ts\",\"truncated\":false,\"unified\":\"--- /dev/null\\n+++ b/status.ts\\n@@ -0,0 +1,16 @@\\n+export const status1 = \\\"Order 1 is on its way\\\";\\n+export const status2 = \\\"Order 2 is on its way\\\";\\n+export const status3 = \\\"Order 3 is on its way\\\";\\n+export const status4 = \\\"Order 4 is on its way\\\";\\n+export const status5 = \\\"Order 5 is on its way\\\";\\n+export const status6 = \\\"Order 6 is on its way\\\";\\n+export const status7 = \\\"Order 7 is on its way\\\";\\n+export const status8 = \\\"Order 8 is on its way\\\";\\n+export const status9 = \\\"Order 9 is on its way\\\";\\n+export const status10 = \\\"Order 10 is on its way\\\";\\n+export const status11 = \\\"Order 11 is on its way\\\";\\n+export const status12 = \\\"Order 12 is on its way\\\";\\n+export const status13 = \\\"Order 13 is on its way\\\";\\n+export const status14 = \\\"Order 14 is on its way\\\";\\n+export const status15 = \\\"Order 15 is on its way\\\";\\n+export const status16 = \\\"Order 16 is on its way\\\";\\n\"}],\"files_omitted\":0}",
  digest: "eac75a309eff972b1406d74ef6f5a104298cf385494bb3c00fd384a9ee878614",
  exists: true,
  next_offset: null,
  offset: 0,
  total_bytes: 1141,
  truncated: false,
} satisfies RpcResult<"approval.preview">;

/** The preview of a command, which has none. */
export const emptyApprovalPreviewParams = {
  id: "approval_01MAJAB60Y4VQ62F2JM02J3HZD",
  offset: 0,
  limit: 65536,
} satisfies RpcParams<"approval.preview">;
export const emptyApprovalPreview = {
  content: "",
  digest: null,
  exists: false,
  next_offset: null,
  offset: 0,
  total_bytes: 0,
  truncated: false,
} satisfies RpcResult<"approval.preview">;
