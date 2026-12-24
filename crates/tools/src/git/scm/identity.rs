//! Who a commit is by.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{Call, owned};
use crate::ToolError;

/// Who a commit is by.
#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Identity {
    pub name: String,
    pub email: String,
}

/// The author the configuration git sees here names, so that git does not make one up.
/// The machine's own settings are not among it: AiDEX carries its settings on its drive.
pub(super) fn identity(call: &Call<'_>) -> Result<Option<Identity>, ToolError> {
    let args = ["config", "--null", "--get-regexp", r"^user\.(name|email)$"];
    let Some(output) = call.read_optional(owned(&args))? else {
        return Ok(None);
    };
    let mut found = Identity::default();
    for variable in String::from_utf8_lossy(&output.bytes).split('\0') {
        // The last value counts.
        match variable.split_once('\n') {
            Some(("user.name", name)) => found.name = name.trim().to_owned(),
            Some(("user.email", email)) => found.email = email.trim().to_owned(),
            _ => {}
        }
    }
    Ok(Some(found).filter(|found| !found.name.is_empty() && !found.email.is_empty()))
}
