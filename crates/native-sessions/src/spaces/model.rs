//! What a space holds, and the rules its fields follow.
use crate::{Mode, StoreError};
use aidex_core::EntityId;
use aidex_providers::{ModelId, ProviderId};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{collections::BTreeSet, fmt};

/// Most spaces on a drive: a list opens every one of them.
pub const MAX_SPACES: usize = 500;
pub const MAX_SPACE_NAME_CHARS: usize = 64;
pub const MAX_SPACE_INSTRUCTIONS_CHARS: usize = 8000;
/// Most projects one space links.
pub const MAX_SPACE_WORKSPACES: usize = 32;
/// Theme colors a space can have, by the name of their `--aidex-*` token, so
/// that a space follows the theme.
pub const SPACE_COLORS: [&str; 7] = [
    "accent", "chart-1", "chart-2", "chart-3", "chart-4", "chart-5", "chart-6",
];
const MAX_ICON_BYTES: usize = 32;

/// A space as it is sealed. Fields of a newer build are kept as they were when
/// this one saves the space.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Space {
    /// `spc_<ULID>`.
    pub id: String,
    /// One line, unlike that of any other space.
    pub name: String,
    /// The name of an icon of the interface.
    pub icon: String,
    /// One of [`SPACE_COLORS`].
    pub color: String,
    pub instructions: String,
    #[serde(default)]
    pub defaults: SpaceDefaults,
    /// Projects the work is about, by id. A reference only: it gives no access,
    /// and its project may be gone.
    #[serde(default)]
    pub workspace_ids: Vec<String>,
    pub memory_mode: SpaceMemoryMode,
    /// Counts the changes made by [`SpaceChange`]; archiving is not one.
    pub revision: u64,
    pub created_at: u64,
    /// When `revision` last changed.
    pub updated_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archived_at: Option<u64>,
    #[serde(flatten)]
    pub(crate) unknown: Map<String, Value>,
}

/// What a new conversation of the space starts from, unless the user chooses
/// otherwise. Permissions are not among it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SpaceDefaults {
    /// Set together with `model_id`.
    pub provider_id: Option<String>,
    pub model_id: Option<String>,
    pub runtime_id: Option<String>,
    pub mode: Option<Mode>,
    #[serde(flatten)]
    pub(crate) unknown: Map<String, Value>,
}

/// Which memory the conversations of a space read. There is no fallback for a
/// mode this build does not know: reading more than the user allowed is worse
/// than not reading the space.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpaceMemoryMode {
    /// The user's own memory and the space's.
    #[default]
    Shared,
    /// Only the space's.
    Isolated,
}

/// The settings a caller gives a space. Absent ones stay as they are.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SpaceChange {
    pub name: Option<String>,
    pub icon: Option<String>,
    pub color: Option<String>,
    pub instructions: Option<String>,
    /// Replaces every default.
    pub defaults: Option<SpaceDefaultsChange>,
    pub workspace_ids: Option<Vec<String>>,
    pub memory_mode: Option<SpaceMemoryMode>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SpaceDefaultsChange {
    pub provider_id: Option<String>,
    pub model_id: Option<String>,
    pub runtime_id: Option<String>,
    pub mode: Option<Mode>,
}

/// A space with what a client shows about its conversations.
#[derive(Clone, Debug, Serialize)]
pub struct SpaceDetail {
    #[serde(flatten)]
    pub space: Space,
    /// How many conversations are in it.
    pub conversations: usize,
    /// Names exactly these conversations when they are deleted with the space.
    pub delete_fingerprint: String,
}

/// The list entry of a space.
#[derive(Clone, Debug, Serialize)]
pub struct SpaceSummary {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub color: String,
    pub revision: u64,
    pub created_at: u64,
    pub updated_at: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archived_at: Option<u64>,
    pub conversations: usize,
}

/// Every space, newest first.
#[derive(Clone, Debug, Default, Serialize)]
pub struct SpaceList {
    pub spaces: Vec<SpaceSummary>,
    /// Ids of spaces this build cannot read (damaged, or of a newer build).
    pub unreadable: Vec<String>,
}

/// Why a space was not read or changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpaceError {
    /// A field breaks its rule.
    Invalid {
        field: &'static str,
        rule: String,
    },
    TooMany,
    NameTaken,
    /// The space was changed since the revision the caller names.
    Changed {
        revision: u64,
    },
    /// Conversations would be deleted that the caller did not confirm.
    Unconfirmed {
        conversations: usize,
    },
    /// A conversation cannot enter or leave a space during a run.
    RunActive,
    /// The space is there, but damaged or of a newer build.
    Unreadable,
    /// Any other failure, in the words of the store.
    Store(StoreError),
}

impl SpaceError {
    pub(crate) fn invalid(field: &'static str, rule: impl Into<String>) -> Self {
        Self::Invalid {
            field,
            rule: rule.into(),
        }
    }
}

impl From<StoreError> for SpaceError {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

impl fmt::Display for SpaceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid { field, rule } => write!(f, "{field}: {rule}"),
            Self::TooMany => write!(f, "a drive holds at most {MAX_SPACES} spaces"),
            Self::NameTaken => f.write_str("another space has this name"),
            Self::Changed { .. } => f.write_str("the space was changed since it was read"),
            Self::Unconfirmed { conversations } => write!(
                f,
                "deleting the {conversations} conversations of the space needs its current \
                 delete_fingerprint"
            ),
            Self::RunActive => f.write_str(
                "cancel the active run of the conversation before changing which space it is in",
            ),
            Self::Unreadable => f.write_str(
                "the space cannot be read: it is damaged, or a newer version of AiDEX saved it",
            ),
            Self::Store(error) => f.write_str(error),
        }
    }
}

impl std::error::Error for SpaceError {}

impl Space {
    /// A space without a name yet.
    pub(crate) fn blank(id: String, time: u64) -> Self {
        Self {
            id,
            name: String::new(),
            icon: "layers".into(),
            color: SPACE_COLORS[0].into(),
            instructions: String::new(),
            defaults: SpaceDefaults::default(),
            workspace_ids: vec![],
            memory_mode: SpaceMemoryMode::default(),
            revision: 1,
            created_at: time,
            updated_at: time,
            archived_at: None,
            unknown: Map::new(),
        }
    }

    /// Take over what `change` sets. Only what it sets is checked, so a value of
    /// a newer build does not stop a change to another field.
    pub(crate) fn apply(&mut self, change: SpaceChange) -> Result<(), SpaceError> {
        if let Some(name) = change.name {
            self.name = checked_name(&name)?;
        }
        if let Some(icon) = change.icon {
            self.icon = checked_icon(icon)?;
        }
        if let Some(color) = change.color {
            if !SPACE_COLORS.contains(&color.as_str()) {
                return Err(SpaceError::invalid(
                    "color",
                    format!("one of {}", SPACE_COLORS.join(", ")),
                ));
            }
            self.color = color;
        }
        if let Some(instructions) = change.instructions {
            if instructions.chars().count() > MAX_SPACE_INSTRUCTIONS_CHARS {
                return Err(SpaceError::invalid(
                    "instructions",
                    format!("at most {MAX_SPACE_INSTRUCTIONS_CHARS} characters"),
                ));
            }
            self.instructions = instructions;
        }
        if let Some(defaults) = change.defaults {
            self.defaults.apply(defaults)?;
        }
        if let Some(workspace_ids) = change.workspace_ids {
            self.workspace_ids = checked_workspaces(workspace_ids)?;
        }
        if let Some(memory_mode) = change.memory_mode {
            self.memory_mode = memory_mode;
        }
        Ok(())
    }

    pub(crate) fn has_name(&self, name: &str) -> bool {
        self.name.to_lowercase() == name.to_lowercase()
    }

    pub(crate) fn summary(self, conversations: usize) -> SpaceSummary {
        SpaceSummary {
            id: self.id,
            name: self.name,
            icon: self.icon,
            color: self.color,
            revision: self.revision,
            created_at: self.created_at,
            updated_at: self.updated_at,
            archived_at: self.archived_at,
            conversations,
        }
    }
}

impl SpaceDefaults {
    fn apply(&mut self, change: SpaceDefaultsChange) -> Result<(), SpaceError> {
        let invalid = |rule: String| SpaceError::invalid("defaults", rule);
        match (&change.provider_id, &change.model_id) {
            (None, None) => {}
            (Some(provider), Some(model)) => {
                ProviderId::new(provider.as_str()).map_err(|e| invalid(e.to_string()))?;
                ModelId::new(model.as_str()).map_err(|e| invalid(e.to_string()))?;
            }
            _ => return Err(invalid("provider_id and model_id are set together".into())),
        }
        if let Some(runtime) = &change.runtime_id {
            EntityId::new(runtime.as_str()).map_err(|e| invalid(format!("runtime_id: {e}")))?;
        }
        self.provider_id = change.provider_id;
        self.model_id = change.model_id;
        self.runtime_id = change.runtime_id;
        self.mode = change.mode;
        Ok(())
    }
}

fn checked_name(name: &str) -> Result<String, SpaceError> {
    let name = name.trim();
    if name.is_empty()
        || name.chars().count() > MAX_SPACE_NAME_CHARS
        || name.chars().any(char::is_control)
    {
        return Err(SpaceError::invalid(
            "name",
            format!("one line of 1-{MAX_SPACE_NAME_CHARS} characters"),
        ));
    }
    Ok(name.to_owned())
}

fn checked_icon(icon: String) -> Result<String, SpaceError> {
    let named = !icon.is_empty()
        && icon.len() <= MAX_ICON_BYTES
        && icon
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    if !named {
        return Err(SpaceError::invalid(
            "icon",
            format!("1-{MAX_ICON_BYTES} lowercase letters, digits or `-`"),
        ));
    }
    Ok(icon)
}

fn checked_workspaces(ids: Vec<String>) -> Result<Vec<String>, SpaceError> {
    let distinct: BTreeSet<&str> = ids.iter().map(String::as_str).collect();
    if ids.len() > MAX_SPACE_WORKSPACES
        || distinct.len() != ids.len()
        || ids.iter().any(|id| EntityId::new(id.as_str()).is_err())
    {
        return Err(SpaceError::invalid(
            "workspace_ids",
            format!("at most {MAX_SPACE_WORKSPACES} different project ids"),
        ));
    }
    Ok(ids)
}
