//! Spaces: instructions, defaults and conversations that belong together.
//!
//! A space says what work is about. It holds references to projects, never
//! access to them, and has no say in what a run may do.
mod members;
mod model;
mod store;

pub use model::{
    MAX_SPACE_INSTRUCTIONS_CHARS, MAX_SPACE_NAME_CHARS, MAX_SPACE_WORKSPACES, MAX_SPACES,
    SPACE_COLORS, Space, SpaceChange, SpaceDefaults, SpaceDefaultsChange, SpaceDetail, SpaceError,
    SpaceList, SpaceMemoryMode, SpaceSummary,
};
pub use store::{DeletedSpace, SpaceConversations};

pub(crate) use members::{copy_membership, remove_member};
pub(crate) use store::prepare;
