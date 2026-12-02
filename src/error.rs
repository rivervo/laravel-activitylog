//! The activity log's errors.

/// The causer of an activity couldn't be determined: `CouldNotLogActivity` in the PHP package.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("Could not determine a user with identifier `{id}`.")]
pub struct CouldNotLogActivity {
    /// The identifier that matched no user.
    pub id: String,
}

impl CouldNotLogActivity {
    /// `CouldNotLogActivity::couldNotDetermineUser($id)` in the PHP package.
    pub fn could_not_determine_user(id: impl ToString) -> Self {
        Self { id: id.to_string() }
    }
}
