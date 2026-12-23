import type { AuthFlowStart, AuthFlowStatus } from "../dto/auth";

/** Browser sign-in flows for model providers. */
export type AuthMethods = {
  "auth.start": {
    params: { provider_id: string; method: "chatgpt" };
    result: AuthFlowStart;
  };
  "auth.open": { params: { authorization_url: string }; result: { opened: true } };
  "auth.status": {
    params: { flow_id?: string; provider_id?: string };
    result: AuthFlowStatus;
  };
  "auth.cancel": { params: { flow_id: string }; result: AuthFlowStatus };
  "auth.disconnect": { params: { provider_id: string }; result: AuthFlowStatus };
};
