//! The model events the activity log records: `Spatie\Activitylog\Enums\ActivityEvent`.

use std::fmt;

/// The model events the activity log records. Every method that takes an event name also takes
/// this enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ActivityEvent {
    /// `created`
    Created,
    /// `updated`
    Updated,
    /// `deleted`
    Deleted,
    /// `restored`
    Restored,
}

impl ActivityEvent {
    /// The event's name, as the `event` column stores it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Created => "created",
            Self::Updated => "updated",
            Self::Deleted => "deleted",
            Self::Restored => "restored",
        }
    }
}

impl AsRef<str> for ActivityEvent {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl fmt::Display for ActivityEvent {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl From<ActivityEvent> for String {
    fn from(event: ActivityEvent) -> Self {
        event.as_str().to_owned()
    }
}

/// A log name: a string, or `None` for no log name. `BackedEnum|string|null` in the PHP package.
///
/// Implement it for your own enums of log names, returning the value they are stored as.
pub trait IntoLogName {
    /// The log name, or `None`.
    fn into_log_name(self) -> Option<String>;
}

impl IntoLogName for &str {
    fn into_log_name(self) -> Option<String> {
        Some(self.to_owned())
    }
}

impl IntoLogName for String {
    fn into_log_name(self) -> Option<String> {
        Some(self)
    }
}

impl IntoLogName for &String {
    fn into_log_name(self) -> Option<String> {
        Some(self.clone())
    }
}

impl<T: IntoLogName> IntoLogName for Option<T> {
    fn into_log_name(self) -> Option<String> {
        self.and_then(IntoLogName::into_log_name)
    }
}
