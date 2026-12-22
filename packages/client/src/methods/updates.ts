import type {
  ApplyReport,
  CheckReport,
  RollbackReport,
  UpdateRollbackParams,
  UpdateSourceParams,
  UpdateStatus,
} from "../dto/updates";

/** AiDEX updates. The long operations are in `LONG_RPC_METHODS` (`../rpc`). */
export type UpdatesMethods = {
  "update.status": { params: undefined; result: UpdateStatus };
  /** Stages and verifies a package without changing anything. */
  "update.check": { params: UpdateSourceParams; result: CheckReport };
  /** Switches to a verified package; it takes effect on the next launch. */
  "update.apply": { params: UpdateSourceParams; result: ApplyReport };
  /** Swaps the current and previous versions after re-verifying the previous one. */
  "update.rollback": { params: UpdateRollbackParams | undefined; result: RollbackReport };
};
