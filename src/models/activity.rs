use laravel::db::{Builder, Condition};
use laravel::model::{Model, model};
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::{Map, Value as Json};

use crate::event::IntoLogName;
use crate::model_ref::{ModelRef, data_get};
use crate::pending::PendingActivity;
use crate::registry::Registry;
use crate::state::CauserResolver;

/// A logged activity: a row of the `activity_log` table, `Spatie\Activitylog\Models\Activity`.
///
/// `attribute_changes` holds the tracked model changes under `attributes` and `old`, and
/// `properties` your custom data. Both are stored as JSON, `[]` when empty, as the PHP package
/// stores an empty collection.
#[model(table = "activity_log")]
pub struct Activity {
    pub id: i64,
    pub log_name: Option<String>,
    pub description: String,
    /// The morph name of the model the activity was performed on, such as `article`.
    pub subject_type: Option<String>,
    pub subject_id: Option<i64>,
    pub event: Option<String>,
    /// The morph name of the model that caused the activity, such as `user`.
    pub causer_type: Option<String>,
    pub causer_id: Option<i64>,
    pub attribute_changes: Option<Json>,
    pub properties: Option<Json>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

impl Activity {
    /// Loads the model the activity was performed on, when it's a `M`. `None` when the subject is
    /// another model type, or its row no longer exists.
    ///
    /// # Errors
    ///
    /// Fails when the query fails.
    pub async fn subject<M: Model>(&self) -> laravel::Result<Option<M>> {
        load::<M>(self.subject_type.as_deref(), self.subject_id).await
    }

    /// Loads the model that caused the activity, when it's a `M`. `None` when the causer is
    /// another model type, or its row no longer exists.
    ///
    /// # Errors
    ///
    /// Fails when the query fails.
    pub async fn causer<M: Model>(&self) -> laravel::Result<Option<M>> {
        load::<M>(self.causer_type.as_deref(), self.causer_id).await
    }

    /// Whether the activity was performed on a `M`.
    pub fn subject_is<M: Model>(&self) -> bool {
        self.subject_type.as_deref() == Some(M::META.morph)
    }

    /// Whether the activity was caused by a `M`.
    pub fn causer_is<M: Model>(&self) -> bool {
        self.causer_type.as_deref() == Some(M::META.morph)
    }

    /// Reads a custom property by its dot-separated path, or `default` without one:
    /// `getProperty($propertyName, $defaultValue)`.
    pub fn get_property(&self, property_name: &str, default_value: Json) -> Json {
        self.properties
            .as_ref()
            .and_then(|properties| data_get(properties, property_name))
            .cloned()
            .unwrap_or(default_value)
    }

    /// The custom properties as a map, empty when there are none.
    pub fn properties_map(&self) -> Map<String, Json> {
        match &self.properties {
            Some(Json::Object(properties)) => properties.clone(),
            _ => Map::new(),
        }
    }

    /// Scope: the activities in any of `log_names`. `scopeInLog`.
    pub fn in_log<I: IntoIterator<Item: IntoLogName>>(log_names: I) -> Condition {
        let names: Vec<String> = log_names.into_iter().filter_map(IntoLogName::into_log_name).collect();
        Activity::log_name.is_in(names)
    }

    /// Scope: the activities caused by `causer`. `scopeCausedBy`.
    pub fn caused_by<M: Model + Serialize>(causer: &M) -> Condition {
        let causer = ModelRef::of(causer);
        Activity::causer_type.eq(causer.morph_type()) & key_matches(Activity::causer_id, &causer)
    }

    /// Scope: the activities performed on `subject`. `scopeForSubject`.
    pub fn for_subject<M: Model + Serialize>(subject: &M) -> Condition {
        let subject = ModelRef::of(subject);
        Activity::subject_type.eq(subject.morph_type()) & key_matches(Activity::subject_id, &subject)
    }

    /// Scope: the activities of `event`, such as `created` or [`ActivityEvent::Created`](crate::ActivityEvent::Created).
    /// `scopeForEvent`.
    pub fn for_event(event: impl AsRef<str>) -> Condition {
        Activity::event.eq(event.as_ref())
    }

    /// The activities caused by `causer`, as a query.
    pub fn query_caused_by<M: Model + Serialize>(causer: &M) -> Builder<Activity> {
        Activity::query().filter(Activity::caused_by(causer))
    }

    /// The activities performed on `subject`, as a query.
    pub fn query_for_subject<M: Model + Serialize>(subject: &M) -> Builder<Activity> {
        Activity::query().filter(Activity::for_subject(subject))
    }

    /// Runs `callback` on every activity before it's saved, after the subject's
    /// `before_activity_logged`: `Activity::beforeLogging($callback)`.
    ///
    /// The callback stays registered for the rest of the application's life. To register one at
    /// startup, use [`ActivitylogServiceProvider::before_logging`](crate::ActivitylogServiceProvider::before_logging).
    ///
    /// # Errors
    ///
    /// Fails when the activity log's provider isn't registered.
    pub async fn before_logging(
        callback: impl Fn(&mut PendingActivity) + Send + Sync + 'static,
    ) -> laravel::Result<()> {
        laravel::resolve::<Registry>()
            .await?
            .add_before_logging(std::sync::Arc::new(callback));
        Ok(())
    }

    /// Removes every `before_logging` callback: `LogActivityAction::clearBeforeLoggingCallbacks()`.
    ///
    /// # Errors
    ///
    /// Fails when the activity log's provider isn't registered.
    pub async fn clear_before_logging_callbacks() -> laravel::Result<()> {
        laravel::resolve::<Registry>().await?.clear_before_logging();
        Ok(())
    }

    /// Makes `causer` the causer of every activity in the current request, job, or command:
    /// `Activity::defaultCauser($causer)`. `None` removes it.
    pub fn default_causer<M: Model + Serialize>(causer: Option<&M>) {
        CauserResolver::current().set_causer(causer);
    }

    /// Makes `causer` the causer of the activities `future` logs, then restores the previous
    /// causer: `Activity::defaultCauser($causer, $callback)`.
    pub async fn default_causer_for<M: Model + Serialize, F: Future>(causer: Option<&M>, future: F) -> F::Output {
        CauserResolver::current().with_causer(causer, future).await
    }
}

fn key_matches(column: laravel::model::Column<Activity, Option<i64>>, model: &ModelRef) -> Condition {
    match model.key() {
        Ok(Some(key)) => column.eq(key),
        Ok(None) => column.is_null(),
        Err(_) => Activity::id.is_in(Vec::<i64>::new()),
    }
}

async fn load<M: Model>(morph: Option<&str>, key: Option<i64>) -> laravel::Result<Option<M>> {
    let (Some(morph), Some(key)) = (morph, key) else {
        return Ok(None);
    };

    if morph != M::META.morph {
        return Ok(None);
    }

    let Ok(key) = serde_json::from_value::<M::Key>(Json::from(key)) else {
        return Ok(None);
    };

    laravel::model::__query::<M>().find(key).await
}
