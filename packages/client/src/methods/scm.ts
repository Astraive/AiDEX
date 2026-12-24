import type {
  ScmBranchCreated,
  ScmBranches,
  ScmBranchesParams,
  ScmChanged,
  ScmCommit,
  ScmCommitParams,
  ScmCreateBranchParams,
  ScmDiff,
  ScmDiffFile,
  ScmDiffFileParams,
  ScmDiffParams,
  ScmFetched,
  ScmFetchParams,
  ScmPushed,
  ScmPushParams,
  ScmPushPreview,
  ScmPushPreviewParams,
  ScmStaged,
  ScmStageParams,
  ScmStatus,
  ScmStatusParams,
  ScmSwitched,
  ScmSwitchParams,
  ScmUnstageParams,
} from "../dto/scm";

/** Source control: changes, commits, branches and remotes. */
export type ScmMethods = {
  "scm.status": { params: ScmStatusParams | undefined; result: ScmStatus };
  /** The changed files; `scm.diff_file` gives the patch of one. */
  "scm.diff": { params: ScmDiffParams; result: ScmDiff };
  "scm.diff_file": { params: ScmDiffFileParams; result: ScmDiffFile };
  "scm.stage": { params: ScmStageParams; result: ScmStaged };
  "scm.unstage": { params: ScmUnstageParams; result: ScmChanged };
  "scm.commit": { params: ScmCommitParams; result: ScmCommit };
  "scm.branches": { params: ScmBranchesParams | undefined; result: ScmBranches };
  "scm.switch": { params: ScmSwitchParams; result: ScmSwitched };
  "scm.create_branch": { params: ScmCreateBranchParams; result: ScmBranchCreated };
  /** Refused in offline mode, like `scm.push`. */
  "scm.fetch": { params: ScmFetchParams; result: ScmFetched };
  "scm.push_preview": { params: ScmPushPreviewParams | undefined; result: ScmPushPreview };
  /** Sends exactly what `scm.push_preview` showed; never forces. */
  "scm.push": { params: ScmPushParams; result: ScmPushed };
};
