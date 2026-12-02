//! An activity that is about to be logged.

use laravel::model::Model;
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::{Map, Value as Json};

use crate::model_ref::{ModelRef, data_get};

/// An activity before it's saved: the unsaved `Activity` model that the PHP package passes to
/// `tap`, `beforeLogging` callbacks, and a subject's `beforeActivityLogged`.
///
/// Change any field. `subject` and `causer` are the `subject()->associate(..)` and
/// `causer()->associate(..)` of the PHP package; set them to `None` to dissociate.
#[derive(Debug, Clone)]
pub struct PendingActivity {
    /// The log name.
    pub log_name: Option<String>,
    /// A description set before logging, which takes precedence over the description passed to
    /// `log`.
    pub description: Option<String>,
    /// The model the activity was performed on.
    pub subject: Option<ModelRef>,
    /// The model that caused the activity.
    pub causer: Option<ModelRef>,
    /// The event, such as `created`.
    pub event: Option<String>,
    /// The tracked attribute changes, with `attributes` and `old` keys.
    pub attribute_changes: Json,
    /// Custom properties.
    pub properties: Json,
    /// When the activity happened. `None` uses the time it's saved.
    pub created_at: Option<Timestamp>,
    /// When the activity last changed. `None` uses the time it's saved.
    pub updated_at: Option<Timestamp>,
}

impl PendingActivity {
    pub(crate) fn new(log_name: Option<String>) -> Self {
        Self {
            log_name,
            description: None,
            subject: None,
            causer: None,
            event: None,
            attribute_changes: Json::Array(Vec::new()),
            properties: Json::Array(Vec::new()),
            created_at: None,
            updated_at: None,
        }
    }

    /// The `subject_type` column.
    pub fn subject_type(&self) -> Option<&'static str> {
        self.subject.as_ref().map(ModelRef::morph_type)
    }

    /// The `subject_id` column.
    pub fn subject_id(&self) -> Option<i64> {
        self.subject.as_ref().and_then(ModelRef::key_or_none)
    }

    /// The `causer_type` column.
    pub fn causer_type(&self) -> Option<&'static str> {
        self.causer.as_ref().map(ModelRef::morph_type)
    }

    /// The `causer_id` column.
    pub fn causer_id(&self) -> Option<i64> {
        self.causer.as_ref().and_then(ModelRef::key_or_none)
    }

    /// Associates `causer` with the activity: `$activity->causer()->associate($causer)`.
    pub fn associate_causer<M: Model + Serialize>(&mut self, causer: &M) {
        self.causer = Some(ModelRef::of(causer));
    }

    /// Associates `subject` with the activity: `$activity->subject()->associate($subject)`.
    pub fn associate_subject<M: Model + Serialize>(&mut self, subject: &M) {
        self.subject = Some(ModelRef::of(subject));
    }

    /// Reads a custom property by its dot-separated path, or `default` without one.
    pub fn get_property(&self, path: &str, default: Json) -> Json {
        data_get(&self.properties, path).cloned().unwrap_or(default)
    }

    /// Sets the custom property `key`: `$activity->properties->put($key, $value)`.
    pub fn put_property(&mut self, key: impl Into<String>, value: Json) {
        object_mut(&mut self.properties).insert(key.into(), value);
    }
}

/// The JSON object a collection column holds, made an object first when it's an empty list or
/// null, as the PHP package's collections treat `[]`.
pub(crate) fn object_mut(value: &mut Json) -> &mut Map<String, Json> {
    if !value.is_object() {
        let entries = match value {
            Json::Array(items) => items
                .iter()
                .enumerate()
                .map(|(index, item)| (index.to_string(), item.clone()))
                .collect(),
            _ => Map::new(),
        };
        *value = Json::Object(entries);
    }

    value.as_object_mut().expect("the value was just made an object")
}

/// The JSON a collection column stores: an empty collection is `[]`, as `collect()->toJson()`
/// writes it.
pub(crate) fn stored(value: &Json) -> Json {
    match value {
        Json::Object(object) if object.is_empty() => Json::Array(Vec::new()),
        other => other.clone(),
    }
}
