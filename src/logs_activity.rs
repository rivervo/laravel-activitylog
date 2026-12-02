//! Logging a model's events: the `LogsActivity`, `CausesActivity`, and `HasActivity` traits of the
//! PHP package.

use std::any::TypeId;

use laravel::db::{Builder, Value};
use laravel::event::Event;
use laravel::model::{Changes, Created, Deleted, Model, Updated};
use serde::Serialize;
use serde_json::{Map, Value as Json};

use crate::event::ActivityEvent;
use crate::logger::ActivityLogger;
use crate::model_ref::{data_get, data_set, is_null, value_to_json};
use crate::models::Activity;
use crate::options::LogOptions;
use crate::pending::PendingActivity;
use crate::state::{ActivityLogStatus, record_logging_disabled, set_record_logging};

/// A model whose creates, updates, and deletes are logged: the `LogsActivity` trait.
///
/// Implement it for the model and register the model with
/// [`ActivitylogServiceProvider::logs_activity`](crate::ActivitylogServiceProvider::logs_activity),
/// which listens to the model's `Created`, `Updated`, and `Deleted` events:
///
/// ```ignore
/// use laravel_activitylog::{LogOptions, LogsActivity};
///
/// impl LogsActivity for NewsItem {
///     fn activitylog_options(&self) -> LogOptions {
///         LogOptions::defaults().log_only(["name", "text"])
///     }
/// }
/// ```
///
/// The listeners run inside the write's database transaction, as the PHP package's model event
/// handlers do, so a rolled back write leaves no activity behind.
pub trait LogsActivity: Model + Serialize {
    /// The events to record, instead of `created`, `updated`, and `deleted`: the
    /// `$recordEvents` property.
    const RECORD_EVENTS: Option<&'static [&'static str]> = None;

    /// The events not to record: the `$doNotRecordEvents` property.
    const DO_NOT_RECORD_EVENTS: &'static [&'static str] = &[];

    /// The attributes [`LogOptions::log_fillable`] logs: the model's `$fillable`.
    const FILLABLE: &'static [&'static str] = &[];

    /// The attributes [`LogOptions::log_unguarded`] doesn't log: the model's `$guarded`. `*`
    /// guards every attribute.
    const GUARDED: &'static [&'static str] = &["*"];

    /// The column whose change from a time to NULL is a restore, which isn't logged as an update:
    /// `getDeletedAtColumn()`.
    const DELETED_AT: &'static str = "deleted_at";

    /// How the model logs its events: `getActivitylogOptions()`. The default logs the events
    /// without tracking attribute changes.
    fn activitylog_options(&self) -> LogOptions {
        LogOptions::defaults()
    }

    /// Changes an activity performed on the model before it's saved: `beforeActivityLogged`.
    fn before_activity_logged(&self, _activity: &mut PendingActivity, _event_name: &str) {}

    /// The value of `attribute` on the model's `relation`, for a logged attribute such as
    /// `user.name`: the PHP package loads the relation by its name.
    ///
    /// `attributes` holds the model's columns as they are for the values being logged, which are
    /// the columns from before an update for its `old` values, so an override can load the
    /// relation by the right foreign key.
    ///
    /// The default reads the relation from the model's serialized form, which includes it when
    /// it's loaded, and is `null` otherwise. Override it to load the relation:
    ///
    /// ```ignore
    /// async fn related_attribute(&self, attributes: &Map<String, Json>, relation: &str, attribute: &str)
    ///     -> laravel::Result<Json>
    /// {
    ///     let Some(user_id) = attributes.get("user_id").and_then(Json::as_i64) else {
    ///         return Ok(Json::Null);
    ///     };
    ///     let user = User::find(user_id).await?;
    ///     Ok(user.map_or(Json::Null, |user| json!(user)[attribute].clone()))
    /// }
    /// ```
    fn related_attribute(
        &self,
        _attributes: &Map<String, Json>,
        relation: &str,
        attribute: &str,
    ) -> impl Future<Output = laravel::Result<Json>> + Send {
        let value = serde_json::to_value(self)
            .ok()
            .and_then(|model| data_get(&model, &format!("{relation}.{attribute}")).cloned())
            .unwrap_or(Json::Null);

        async move { Ok(value) }
    }

    /// The activities performed on the model: `activitiesAsSubject()`.
    fn activities_as_subject(&self) -> Builder<Activity> {
        Activity::query_for_subject(self)
    }

    /// Stops logging the model events of this record in the current request, job, or command.
    fn disable_logging(&self) -> &Self {
        set_record_logging(TypeId::of::<Self>(), record_key(self), false);
        self
    }

    /// Logs the model events of this record again.
    fn enable_logging(&self) -> &Self {
        set_record_logging(TypeId::of::<Self>(), record_key(self), true);
        self
    }

    /// The attributes the model logs, from its options: `attributesToBeLogged()`.
    fn attributes_to_be_logged(&self) -> Vec<String> {
        attributes_to_be_logged::<Self>(&self.activitylog_options())
    }
}

/// A model that causes activities: the `CausesActivity` trait.
pub trait CausesActivity: Model + Serialize {
    /// The activities the model caused: `activitiesAsCauser()`.
    fn activities_as_causer(&self) -> Builder<Activity> {
        Activity::query_caused_by(self)
    }
}

/// A model that both logs and causes activities, such as a user: the `HasActivity` trait.
pub trait HasActivity: LogsActivity + CausesActivity {
    /// The activities performed on the model: `activities()`.
    fn activities(&self) -> Builder<Activity> {
        self.activities_as_subject()
    }
}

impl<M: LogsActivity + CausesActivity> HasActivity for M {}

fn record_key<M: Model>(model: &M) -> String {
    M::META.key.get(model).to_string()
}

/// The `Created` listener for `M`.
pub(crate) async fn on_created<M: LogsActivity>(event: Event<Created<M>>) -> laravel::Result<()> {
    record(&event.model, ActivityEvent::Created.as_str(), None).await
}

/// The `Updated` listener for `M`.
pub(crate) async fn on_updated<M: LogsActivity>(event: Event<Updated<M>>) -> laravel::Result<()> {
    record(&event.model, ActivityEvent::Updated.as_str(), Some(&event.changes)).await
}

/// The `Deleted` listener for `M`.
pub(crate) async fn on_deleted<M: LogsActivity>(event: Event<Deleted<M>>) -> laravel::Result<()> {
    record(&event.model, ActivityEvent::Deleted.as_str(), None).await
}

/// Calls `before_activity_logged` on a type-erased `M`.
pub(crate) fn subject_hook<M: LogsActivity>(
    model: &(dyn std::any::Any + Send + Sync),
    activity: &mut PendingActivity,
    event_name: &str,
) {
    if let Some(model) = model.downcast_ref::<M>() {
        model.before_activity_logged(activity, event_name);
    }
}

/// The events `M` records: `eventsToBeRecorded()`.
fn events_to_be_recorded<M: LogsActivity>() -> Vec<&'static str> {
    let events: &[&'static str] = M::RECORD_EVENTS.unwrap_or(&["created", "updated", "deleted"]);

    events
        .iter()
        .copied()
        .filter(|event| !M::DO_NOT_RECORD_EVENTS.contains(event))
        .collect()
}

type Columns = Vec<(&'static str, Value<'static>)>;

fn columns_of<M: Model>(model: &M) -> Columns {
    M::META
        .columns
        .iter()
        .map(|field| (field.name, (field.value)(model).into_owned()))
        .collect()
}

async fn record<M: LogsActivity>(model: &M, event: &str, changes: Option<&Changes<M>>) -> laravel::Result<()> {
    let events = events_to_be_recorded::<M>();

    if !events.contains(&event) {
        return Ok(());
    }

    let options = model.activitylog_options();

    if !should_log_event(model, event, &options, changes) {
        return Ok(());
    }

    let description = match &options.description_for_event {
        Some(describe) => describe(event),
        None => event.to_owned(),
    };

    if description.is_empty() {
        return Ok(());
    }

    let attribute_changes = build_changes(model, event, &options, changes, &events).await?;

    if should_skip_empty_log(&options, &attribute_changes) {
        return Ok(());
    }

    let log_name = options
        .log_name
        .clone()
        .or_else(|| crate::config::current().default_log_name);

    ActivityLogger::new()
        .use_log(log_name)
        .event(event)
        .performed_on(model)
        .with_changes(Json::Object(attribute_changes))
        .log(&description)
        .await?;

    Ok(())
}

/// `shouldLogEvent()`.
fn should_log_event<M: LogsActivity>(
    model: &M,
    event: &str,
    options: &LogOptions,
    changes: Option<&Changes<M>>,
) -> bool {
    if record_logging_disabled(TypeId::of::<M>(), &record_key(model)) {
        return false;
    }

    if ActivityLogStatus::current().disabled() {
        return false;
    }

    if !matches!(event, "created" | "updated") {
        return true;
    }

    if is_restoring::<M>(changes) {
        return false;
    }

    let dirty: Vec<&str> = match changes {
        Some(changes) => changes.columns().collect(),
        None => columns_of(model)
            .into_iter()
            .filter(|(_, value)| !is_null(value))
            .map(|(name, _)| name)
            .collect(),
    };

    dirty.iter().any(|column| {
        !options
            .dont_log_if_attributes_changed_only
            .iter()
            .any(|ignored| ignored == column)
    })
}

/// `isRestoring()`: the deleted-at column changed from a time to NULL.
fn is_restoring<M: LogsActivity>(changes: Option<&Changes<M>>) -> bool {
    changes.is_some_and(|changes| {
        changes
            .iter()
            .any(|change| change.column == M::DELETED_AT && !is_null(&change.old) && is_null(&change.new))
    })
}

/// `attributesToBeLogged()`.
pub(crate) fn attributes_to_be_logged<M: LogsActivity>(options: &LogOptions) -> Vec<String> {
    let columns: Vec<String> = M::META.columns.iter().map(|field| field.name.to_owned()).collect();
    let mut attributes: Vec<String> = Vec::new();

    if options.log_fillable {
        attributes.extend(M::FILLABLE.iter().map(|name| (*name).to_owned()));
    }

    if options.log_unguarded && !M::GUARDED.contains(&"*") {
        attributes.extend(
            columns
                .iter()
                .filter(|name| !M::GUARDED.contains(&name.as_str()))
                .cloned(),
        );
    }

    if !options.log_attributes.is_empty() {
        attributes.extend(options.log_attributes.iter().filter(|name| *name != "*").cloned());

        if options.log_attributes.iter().any(|name| name == "*") {
            attributes.extend(columns.iter().cloned());
        }
    }

    let default_except = crate::config::current().default_except_attributes;
    let excluded: Vec<&String> = options.log_except_attributes.iter().chain(&default_except).collect();

    let mut unique = Vec::new();
    for attribute in attributes {
        if !excluded.contains(&&attribute) && !unique.contains(&attribute) {
            unique.push(attribute);
        }
    }

    unique
}

/// `buildChanges()`.
async fn build_changes<M: LogsActivity>(
    model: &M,
    event: &str,
    options: &LogOptions,
    changes: Option<&Changes<M>>,
    events: &[&str],
) -> laravel::Result<Map<String, Json>> {
    let attributes = attributes_to_be_logged::<M>(options);

    if attributes.is_empty() {
        return Ok(Map::new());
    }

    let columns = columns_of(model);
    let mut properties = Map::new();
    let new_values = extract_changes(model, &columns, &attributes, options).await?;
    properties.insert("attributes".to_owned(), Json::Object(new_values.clone()));

    let is_updated = event == "updated" && events.contains(&"updated");

    if is_updated {
        let mut old_columns = columns.clone();
        if let Some(changes) = changes {
            for change in changes.iter() {
                if let Some(column) = old_columns.iter_mut().find(|(name, _)| *name == change.column) {
                    column.1 = change.old.clone();
                }
            }
        }

        let old_values = extract_changes(model, &old_columns, &attributes, options).await?;
        let mut old: Map<String, Json> = new_values.keys().map(|key| (key.clone(), Json::Null)).collect();
        for (key, value) in old_values {
            old.insert(key, value);
        }
        properties.insert("old".to_owned(), Json::Object(old));
    }

    if options.log_only_dirty
        && let Some(Json::Object(old)) = properties.get("old").cloned()
    {
        let (changed, old) = filter_dirty(&new_values, &old);
        properties.insert("attributes".to_owned(), Json::Object(changed));
        properties.insert("old".to_owned(), Json::Object(old));
    }

    if event == "deleted" && events.contains(&"deleted") {
        let attributes = properties.remove("attributes").unwrap_or(Json::Null);
        properties.insert("old".to_owned(), attributes);
    }

    Ok(properties)
}

/// `extractChanges()`: the logged attributes' values, from `columns`.
async fn extract_changes<M: LogsActivity>(
    model: &M,
    columns: &Columns,
    attributes: &[String],
    options: &LogOptions,
) -> laravel::Result<Map<String, Json>> {
    let column_values: Map<String, Json> = columns
        .iter()
        .map(|(name, value)| ((*name).to_owned(), value_to_json(value, true)))
        .collect();
    let mut changes = Map::new();

    for attribute in attributes {
        if let Some((relation, related_attribute)) = attribute.rsplit_once('.') {
            let value = model
                .related_attribute(&column_values, relation, related_attribute)
                .await?;
            changes.entry(attribute.clone()).or_insert(value);
            continue;
        }

        if attribute.contains("->") {
            let value = resolve_json_attribute(columns, attribute);
            data_set(&mut changes, &attribute.replace("->", "."), value);
            continue;
        }

        let value = resolve_attribute_value(model, columns, attribute, options);
        changes.entry(attribute.clone()).or_insert(value);
    }

    Ok(changes)
}

/// `ChangeDetector::resolveJsonAttribute()`: a key of a JSON column, such as `json->data`.
fn resolve_json_attribute(columns: &Columns, attribute: &str) -> Json {
    let mut path = attribute.split("->");
    let column = path.next().unwrap_or_default();
    let path: Vec<&str> = path.collect();

    let Some((_, value)) = columns.iter().find(|(name, _)| *name == column) else {
        return Json::Null;
    };

    let Value::Json(Some(_)) = value else {
        return Json::Null;
    };

    data_get(&value_to_json(value, true), &path.join("."))
        .cloned()
        .unwrap_or(Json::Null)
}

/// `resolveAttributeValue()`: a column's value, formatted unless it's a raw value.
fn resolve_attribute_value<M: LogsActivity>(
    model: &M,
    columns: &Columns,
    attribute: &str,
    options: &LogOptions,
) -> Json {
    let raw = options.attribute_raw_values.iter().any(|name| name == attribute);

    match columns.iter().find(|(name, _)| *name == attribute) {
        Some((_, value)) => value_to_json(value, raw),
        None => serde_json::to_value(model)
            .ok()
            .and_then(|model| model.get(attribute).cloned())
            .unwrap_or(Json::Null),
    }
}

/// `ChangeDetector::filterDirty()`: the attributes whose values differ from the old values, and
/// the old values of those attributes.
pub(crate) fn filter_dirty(new: &Map<String, Json>, old: &Map<String, Json>) -> (Map<String, Json>, Map<String, Json>) {
    let changed: Map<String, Json> = new
        .iter()
        .filter(|(key, value)| match old.get(*key) {
            Some(old) => !same(value, old),
            None => true,
        })
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();

    let old = old
        .iter()
        .filter(|(key, _)| changed.contains_key(*key))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();

    (changed, old)
}

/// `compareValues()`: null equals only null, and numbers compare by value, as PHP's `<=>` does.
fn same(new: &Json, old: &Json) -> bool {
    match (new, old) {
        (Json::Null, Json::Null) => true,
        (Json::Null, _) | (_, Json::Null) => false,
        (Json::Number(_) | Json::String(_), Json::Number(_) | Json::String(_)) => match (number(new), number(old)) {
            (Some(new), Some(old)) => new == old,
            _ => new == old,
        },
        _ => new == old,
    }
}

fn number(value: &Json) -> Option<f64> {
    match value {
        Json::Number(number) => number.as_f64(),
        Json::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

/// `shouldSkipEmptyLog()`.
fn should_skip_empty_log(options: &LogOptions, changes: &Map<String, Json>) -> bool {
    if options.log_empty_changes {
        return false;
    }

    let empty = |key: &str| match changes.get(key) {
        None | Some(Json::Null) => true,
        Some(Json::Object(values)) => values.is_empty(),
        Some(Json::Array(values)) => values.is_empty(),
        Some(_) => false,
    };

    empty("attributes") && empty("old")
}
