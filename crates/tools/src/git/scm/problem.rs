//! Why a source control action was refused or failed.

use aidex_core::ServiceErrorCode;

use crate::ToolError;

/// A refusal or failure the client can act on. [`reason`](Self::reason) is stable.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScmProblem {
    /// HEAD, the staged changes, or a diff differ from what the client saw.
    Stale,
    /// Nothing to stage, unstage, or commit there.
    NoChanges,
    /// Files with merge conflicts are in the way.
    Conflicted,
    /// Changed files are in the way of switching.
    UncommittedChanges,
    /// Git would overwrite a file that is not committed, such as an ignored one.
    WouldOverwrite,
    /// No branch is checked out.
    DetachedHead,
    /// Commits made without a branch would be left behind.
    CommitsWithoutBranch,
    /// A merge, rebase, or similar is unfinished.
    OperationInProgress,
    BranchExists,
    /// Another working tree of the repository has the branch checked out.
    BranchInUse,
    BranchNotFound,
    RevisionNotFound,
    /// No branch to compare with, or no common history with it.
    NoBase,
    /// No name and email for the commit.
    IdentityUnknown,
    /// These hunks cannot be staged one by one.
    HunksNotSelectable,
    /// The path is another repository that is no submodule of this one.
    NestedRepository,
    RemoteNotFound,
    /// The repository's settings leave open where the remote leads.
    UnclearDestination,
    /// The remote leads elsewhere than the client was shown.
    DestinationChanged,
    NothingToPush,
    PushRejected,
    SignInRequired,
    RemoteUnreachable,
}

impl ScmProblem {
    pub fn code(self) -> ServiceErrorCode {
        match self {
            Self::Stale
            | Self::NoChanges
            | Self::Conflicted
            | Self::UncommittedChanges
            | Self::WouldOverwrite
            | Self::DetachedHead
            | Self::CommitsWithoutBranch
            | Self::OperationInProgress
            | Self::BranchExists
            | Self::BranchInUse
            | Self::DestinationChanged
            | Self::NothingToPush
            | Self::PushRejected => ServiceErrorCode::Conflict,
            Self::BranchNotFound | Self::RevisionNotFound | Self::NoBase | Self::RemoteNotFound => {
                ServiceErrorCode::NotFound
            }
            Self::IdentityUnknown | Self::HunksNotSelectable | Self::NestedRepository => {
                ServiceErrorCode::InvalidArgument
            }
            Self::UnclearDestination | Self::SignInRequired => ServiceErrorCode::PermissionDenied,
            Self::RemoteUnreachable => ServiceErrorCode::Unavailable,
        }
    }

    pub fn reason(self) -> &'static str {
        match self {
            Self::Stale => "stale",
            Self::NoChanges => "no_changes",
            Self::Conflicted => "conflicted",
            Self::UncommittedChanges => "uncommitted_changes",
            Self::WouldOverwrite => "would_overwrite",
            Self::DetachedHead => "detached_head",
            Self::CommitsWithoutBranch => "commits_without_branch",
            Self::OperationInProgress => "operation_in_progress",
            Self::BranchExists => "branch_exists",
            Self::BranchInUse => "branch_in_use",
            Self::BranchNotFound => "branch_not_found",
            Self::RevisionNotFound => "revision_not_found",
            Self::NoBase => "no_base",
            Self::IdentityUnknown => "identity_unknown",
            Self::HunksNotSelectable => "hunks_not_selectable",
            Self::NestedRepository => "nested_repository",
            Self::RemoteNotFound => "remote_not_found",
            Self::UnclearDestination => "unclear_destination",
            Self::DestinationChanged => "destination_changed",
            Self::NothingToPush => "nothing_to_push",
            Self::PushRejected => "push_rejected",
            Self::SignInRequired => "sign_in_required",
            Self::RemoteUnreachable => "remote_unreachable",
        }
    }

    pub(super) fn with(self, message: impl Into<String>) -> ToolError {
        ToolError::SourceControl {
            problem: self,
            message: message.into(),
        }
    }
}
