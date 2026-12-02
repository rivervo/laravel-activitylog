//! How a model logs its events: `Spatie\Activitylog\Support\LogOptions`.

use std::fmt;
use std::sync::Arc;

use crate::event::IntoLogName;

/// The description callback of [`LogOptions::set_description_for_event`].
pub type DescriptionForEvent = Arc<dyn Fn(&str) -> String + Send + Sync>;

/// How a [`LogsActivity`](crate::LogsActivity) model logs its events, returned from its
/// `activitylog_options` method.
///
/// ```ignore
/// fn activitylog_options(&self) -> LogOptions {
///     LogOptions::defaults()
///         .log_only(["name", "text"])
///         .log_only_dirty()
///         .dont_log_empty_changes()
///         .use_log_name("articles")
///         .set_description_for_event(|event| format!("This model has been {event}"))
/// }
/// ```
#[derive(Clone)]
pub struct LogOptions {
    /// The log name, or `None` for the configured default.
    pub log_name: Option<String>,
    /// Whether events without attribute changes are logged.
    pub log_empty_changes: bool,
    /// Whether the model's [`FILLABLE`](crate::LogsActivity::FILLABLE) attributes are logged.
    pub log_fillable: bool,
    /// Whether only the attributes that changed are logged.
    pub log_only_dirty: bool,
    /// Whether the attributes that aren't [`GUARDED`](crate::LogsActivity::GUARDED) are logged.
    pub log_unguarded: bool,
    /// The attributes to log. `*` logs every column.
    pub log_attributes: Vec<String>,
    /// The attributes never to log.
    pub log_except_attributes: Vec<String>,
    /// An update that changes only these attributes isn't logged.
    pub dont_log_if_attributes_changed_only: Vec<String>,
    /// The attributes logged as the database stores them, without formatting.
    pub attribute_raw_values: Vec<String>,
    /// The callback that describes an event.
    pub description_for_event: Option<DescriptionForEvent>,
}

impl Default for LogOptions {
    fn default() -> Self {
        Self {
            log_name: None,
            log_empty_changes: true,
            log_fillable: false,
            log_only_dirty: false,
            log_unguarded: false,
            log_attributes: Vec::new(),
            log_except_attributes: Vec::new(),
            dont_log_if_attributes_changed_only: Vec::new(),
            attribute_raw_values: Vec::new(),
            description_for_event: None,
        }
    }
}

impl fmt::Debug for LogOptions {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LogOptions")
            .field("log_name", &self.log_name)
            .field("log_empty_changes", &self.log_empty_changes)
            .field("log_fillable", &self.log_fillable)
            .field("log_only_dirty", &self.log_only_dirty)
            .field("log_unguarded", &self.log_unguarded)
            .field("log_attributes", &self.log_attributes)
            .field("log_except_attributes", &self.log_except_attributes)
            .field(
                "dont_log_if_attributes_changed_only",
                &self.dont_log_if_attributes_changed_only,
            )
            .field("attribute_raw_values", &self.attribute_raw_values)
            .field("description_for_event", &self.description_for_event.is_some())
            .finish()
    }
}

fn strings<I: IntoIterator<Item: AsRef<str>>>(items: I) -> Vec<String> {
    items.into_iter().map(|item| item.as_ref().to_owned()).collect()
}

impl LogOptions {
    /// Start configuring the model with the default options.
    pub fn defaults() -> Self {
        Self::default()
    }

    /// Log all attributes on the model.
    #[must_use]
    pub fn log_all(self) -> Self {
        self.log_only(["*"])
    }

    /// Log all attributes that are not listed in [`GUARDED`](crate::LogsActivity::GUARDED).
    #[must_use]
    pub fn log_unguarded(mut self) -> Self {
        self.log_unguarded = true;
        self
    }

    /// Log changes to all the [`FILLABLE`](crate::LogsActivity::FILLABLE) attributes of the model.
    #[must_use]
    pub fn log_fillable(mut self) -> Self {
        self.log_fillable = true;
        self
    }

    /// Stop logging the fillable attributes of the model.
    #[must_use]
    pub fn dont_log_fillable(mut self) -> Self {
        self.log_fillable = false;
        self
    }

    /// Log only the attributes that actually changed in an update.
    #[must_use]
    pub fn log_only_dirty(mut self) -> Self {
        self.log_only_dirty = true;
        self
    }

    /// Only log changes to these specific attributes. `relation.attribute` logs an attribute of a
    /// related model, and `column->key` a key of a JSON column.
    #[must_use]
    pub fn log_only<I: IntoIterator<Item: AsRef<str>>>(mut self, attributes: I) -> Self {
        self.log_attributes = strings(attributes);
        self
    }

    /// Exclude these attributes from being logged.
    #[must_use]
    pub fn log_except<I: IntoIterator<Item: AsRef<str>>>(mut self, attributes: I) -> Self {
        self.log_except_attributes = strings(attributes);
        self
    }

    /// Don't log an update if only these attributes changed.
    #[must_use]
    pub fn dont_log_if_attributes_changed_only<I: IntoIterator<Item: AsRef<str>>>(mut self, attributes: I) -> Self {
        self.dont_log_if_attributes_changed_only = strings(attributes);
        self
    }

    /// Don't store empty logs. Empty logs can occur when you're tracking specific attributes but
    /// none of them actually changed.
    #[must_use]
    pub fn dont_log_empty_changes(mut self) -> Self {
        self.log_empty_changes = false;
        self
    }

    /// Allow storing empty logs.
    #[must_use]
    pub fn log_empty_changes(mut self) -> Self {
        self.log_empty_changes = true;
        self
    }

    /// Customize the log name.
    #[must_use]
    pub fn use_log_name(mut self, log_name: impl IntoLogName) -> Self {
        self.log_name = log_name.into_log_name();
        self
    }

    /// Customize the log description using a callback, which receives the event name.
    #[must_use]
    pub fn set_description_for_event(mut self, callback: impl Fn(&str) -> String + Send + Sync + 'static) -> Self {
        self.description_for_event = Some(Arc::new(callback));
        self
    }

    /// Log these attributes as the database stores them, without formatting dates.
    #[must_use]
    pub fn use_attribute_raw_values<I: IntoIterator<Item: AsRef<str>>>(mut self, attributes: I) -> Self {
        self.attribute_raw_values = strings(attributes);
        self
    }
}
