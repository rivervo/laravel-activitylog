//! The fluent activity logger: `Spatie\Activitylog\Support\ActivityLogger` and the `activity()`
//! helper.

use std::fmt;

use laravel::model::Model;
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::Value as Json;

use crate::event::IntoLogName;
use crate::model_ref::ModelRef;
use crate::models::Activity;
use crate::pending::{PendingActivity, object_mut};
use crate::registry::Registry;
use crate::state::{ActivityLogStatus, CauserId, CauserInput, CauserResolver};

/// Starts logging an activity, to `log_name` or else the configured default log:
/// the `activity($logName)` helper.
///
/// ```ignore
/// activity()
///     .performed_on(&article)
///     .caused_by(&user)
///     .with_properties(json!({ "customProperty": "customValue" }))
///     .log("Look, I logged something")
///     .await?;
/// ```
///
/// # Panics
///
/// Panics outside the application.
pub fn activity() -> ActivityLogger {
    ActivityLogger::new()
}

/// Starts logging an activity to `log_name`: `activity('other-log')`.
///
/// # Panics
///
/// Panics outside the application.
pub fn activity_in(log_name: impl IntoLogName) -> ActivityLogger {
    ActivityLogger::new().use_log(log_name)
}

type Tap = Box<dyn FnOnce(&mut PendingActivity, Option<&str>) + Send>;

/// One call to the logger, replayed in order when the activity is logged, so the default causer
/// is resolved when the activity is logged, not when the logger is built.
enum Step {
    PerformedOn(ModelRef),
    CausedBy(CauserInput),
    CausedByAnonymous,
    Event(String),
    WithChanges(Result<Json, String>),
    WithProperties(Result<Json, String>),
    WithProperty(String, Result<Json, String>),
    CreatedAt(Timestamp),
    UseLog(Option<String>),
    Tap(Tap, Option<String>),
}

/// Builds and logs an activity. Start one with [`activity`].
///
/// Each method returns the logger for chaining. [`log`](Self::log) saves the activity and resets
/// the logger, so the same logger can log another activity.
pub struct ActivityLogger {
    default_log_name: Option<String>,
    status: ActivityLogStatus,
    steps: Vec<Step>,
}

impl fmt::Debug for ActivityLogger {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ActivityLogger")
            .field("default_log_name", &self.default_log_name)
            .field("steps", &self.steps.len())
            .finish()
    }
}

fn to_json(value: impl Serialize) -> Result<Json, String> {
    serde_json::to_value(value).map_err(|error| error.to_string())
}

impl ActivityLogger {
    /// A logger for the current request, job, or command.
    ///
    /// # Panics
    ///
    /// Panics outside the application.
    pub fn new() -> Self {
        Self {
            default_log_name: crate::config::current().default_log_name,
            status: ActivityLogStatus::current(),
            steps: Vec::new(),
        }
    }

    /// Uses `status` instead of the current request's status.
    #[must_use]
    pub fn set_log_status(mut self, status: ActivityLogStatus) -> Self {
        self.status = status;
        self
    }

    /// The model the activity is performed on.
    #[must_use]
    pub fn performed_on<M: Model + Serialize>(self, model: &M) -> Self {
        self.performed_on_ref(ModelRef::of(model))
    }

    /// [`performed_on`](Self::performed_on) for a model of any type.
    #[must_use]
    pub fn performed_on_ref(mut self, model: ModelRef) -> Self {
        self.steps.push(Step::PerformedOn(model));
        self
    }

    /// An alias of [`performed_on`](Self::performed_on).
    #[must_use]
    pub fn on<M: Model + Serialize>(self, model: &M) -> Self {
        self.performed_on(model)
    }

    /// The model that caused the activity.
    #[must_use]
    pub fn caused_by<M: Model + Serialize>(self, model: &M) -> Self {
        self.caused_by_ref(ModelRef::of(model))
    }

    /// [`caused_by`](Self::caused_by) for a model of any type.
    #[must_use]
    pub fn caused_by_ref(mut self, model: ModelRef) -> Self {
        self.steps.push(Step::CausedBy(CauserInput::Model(model)));
        self
    }

    /// The user with `id` caused the activity. The user type is the one the provider names with
    /// [`user`](crate::ActivitylogServiceProvider::user).
    ///
    /// When no user has the ID, [`log`](Self::log) fails with
    /// [`CouldNotLogActivity`](crate::CouldNotLogActivity).
    #[must_use]
    pub fn caused_by_id(mut self, id: impl Into<CauserId>) -> Self {
        self.steps.push(Step::CausedBy(CauserInput::Id(id.into())));
        self
    }

    /// [`caused_by`](Self::caused_by) for an optional model. `None` changes nothing, as
    /// `causedBy(null)` does.
    #[must_use]
    pub fn caused_by_option<M: Model + Serialize>(self, model: Option<&M>) -> Self {
        match model {
            Some(model) => self.caused_by(model),
            None => self,
        }
    }

    /// An alias of [`caused_by`](Self::caused_by).
    #[must_use]
    pub fn by<M: Model + Serialize>(self, model: &M) -> Self {
        self.caused_by(model)
    }

    /// The activity has no causer, even when a user is logged in.
    #[must_use]
    pub fn caused_by_anonymous(mut self) -> Self {
        self.steps.push(Step::CausedByAnonymous);
        self
    }

    /// An alias of [`caused_by_anonymous`](Self::caused_by_anonymous).
    #[must_use]
    pub fn by_anonymous(self) -> Self {
        self.caused_by_anonymous()
    }

    /// The event, such as `created` or [`ActivityEvent::Created`](crate::ActivityEvent::Created).
    #[must_use]
    pub fn event(mut self, event: impl AsRef<str>) -> Self {
        self.steps.push(Step::Event(event.as_ref().to_owned()));
        self
    }

    /// An alias of [`event`](Self::event).
    #[must_use]
    pub fn set_event(self, event: impl AsRef<str>) -> Self {
        self.event(event)
    }

    /// The attribute changes, usually with `attributes` and `old` keys.
    #[must_use]
    pub fn with_changes(mut self, changes: impl Serialize) -> Self {
        self.steps.push(Step::WithChanges(to_json(changes)));
        self
    }

    /// Replaces the custom properties.
    #[must_use]
    pub fn with_properties(mut self, properties: impl Serialize) -> Self {
        self.steps.push(Step::WithProperties(to_json(properties)));
        self
    }

    /// Sets one custom property.
    #[must_use]
    pub fn with_property(mut self, key: impl Into<String>, value: impl Serialize) -> Self {
        self.steps.push(Step::WithProperty(key.into(), to_json(value)));
        self
    }

    /// When the activity happened.
    #[must_use]
    pub fn created_at(mut self, date_time: Timestamp) -> Self {
        self.steps.push(Step::CreatedAt(date_time));
        self
    }

    /// The log to write to. `None` writes the activity without a log name.
    #[must_use]
    pub fn use_log(mut self, log_name: impl IntoLogName) -> Self {
        self.steps.push(Step::UseLog(log_name.into_log_name()));
        self
    }

    /// An alias of [`use_log`](Self::use_log).
    #[must_use]
    pub fn in_log(self, log_name: impl IntoLogName) -> Self {
        self.use_log(log_name)
    }

    /// Changes the activity with `callback` before it's saved. The callback sees the default
    /// causer, and an explicit causer it sets is kept.
    #[must_use]
    pub fn tap(self, callback: impl FnOnce(&mut PendingActivity, Option<&str>) + Send + 'static) -> Self {
        self.tap_for_event(callback, None::<&str>)
    }

    /// [`tap`](Self::tap) with the event name the callback receives as its second argument.
    #[must_use]
    pub fn tap_for_event(
        mut self,
        callback: impl FnOnce(&mut PendingActivity, Option<&str>) + Send + 'static,
        event_name: Option<impl Into<String>>,
    ) -> Self {
        self.steps
            .push(Step::Tap(Box::new(callback), event_name.map(Into::into)));
        self
    }

    /// Calls `callback` with the logger when `value` is true: `Conditionable::when`.
    #[must_use]
    pub fn when(self, value: bool, callback: impl FnOnce(Self) -> Self) -> Self {
        if value { callback(self) } else { self }
    }

    /// Calls `callback` with the logger when `value` is false: `Conditionable::unless`.
    #[must_use]
    pub fn unless(self, value: bool, callback: impl FnOnce(Self) -> Self) -> Self {
        self.when(!value, callback)
    }

    /// Log activities again in the current request, job, or command.
    #[must_use]
    pub fn enable_logging(self) -> Self {
        self.status.enable();
        self
    }

    /// Stop logging activities in the current request, job, or command.
    #[must_use]
    pub fn disable_logging(self) -> Self {
        self.status.disable();
        self
    }

    /// Runs `future` without logging activities, then restores logging, even when the future
    /// fails. When logging is already disabled, it stays disabled.
    pub async fn without_logging<F: Future>(&self, future: F) -> F::Output {
        if self.status.disabled() {
            return future.await;
        }

        self.status.disable();
        let _enable = EnableOnDrop(self.status.clone());

        future.await
    }

    /// Saves the activity with `description` and resets the logger.
    ///
    /// `:subject.*`, `:causer.*`, and `:properties.*` placeholders in the description are
    /// replaced with the activity's values, as in `Subject name is :subject.name`.
    ///
    /// Returns `None` when logging is disabled, or when the activity was buffered.
    ///
    /// # Errors
    ///
    /// Fails when the causer can't be resolved, a property can't be serialized, or the insert
    /// fails.
    pub async fn log(&mut self, description: &str) -> laravel::Result<Option<Activity>> {
        if self.status.disabled() {
            return Ok(None);
        }

        let steps = std::mem::take(&mut self.steps);
        let activity = build(self.default_log_name.clone(), steps).await?;

        let registry = laravel::resolve::<Registry>().await?;
        let action = registry.log_activity_action.clone();

        action.execute(activity, description).await
    }
}

async fn build(default_log_name: Option<String>, steps: Vec<Step>) -> laravel::Result<PendingActivity> {
    let resolver = CauserResolver::current();
    let mut activity = PendingActivity::new(default_log_name);
    let mut causer_was_set = false;

    for step in steps {
        match step {
            Step::PerformedOn(model) => activity.subject = Some(model),
            Step::CausedBy(input) => {
                activity.causer = resolver.resolve(Some(input)).await?;
                causer_was_set = true;
            }
            Step::CausedByAnonymous => {
                activity.causer = None;
                causer_was_set = true;
            }
            Step::Event(event) => activity.event = Some(event),
            Step::WithChanges(changes) => activity.attribute_changes = changes.map_err(laravel::Error::msg)?,
            Step::WithProperties(properties) => activity.properties = properties.map_err(laravel::Error::msg)?,
            Step::WithProperty(key, value) => {
                object_mut(&mut activity.properties).insert(key, value.map_err(laravel::Error::msg)?);
            }
            Step::CreatedAt(created_at) => activity.created_at = Some(created_at),
            Step::UseLog(log_name) => activity.log_name = log_name,
            Step::Tap(callback, event_name) => {
                use_default_causer_if_none_was_given(&resolver, &mut activity, causer_was_set).await?;
                causer_was_set = true;
                callback(&mut activity, event_name.as_deref());
            }
        }
    }

    use_default_causer_if_none_was_given(&resolver, &mut activity, causer_was_set).await?;

    Ok(activity)
}

impl Default for ActivityLogger {
    fn default() -> Self {
        Self::new()
    }
}

async fn use_default_causer_if_none_was_given(
    resolver: &CauserResolver,
    activity: &mut PendingActivity,
    causer_was_set: bool,
) -> laravel::Result<()> {
    if causer_was_set || activity.causer_id().is_some() {
        return Ok(());
    }

    activity.causer = resolver.resolve(None).await?;
    Ok(())
}

struct EnableOnDrop(ActivityLogStatus);

impl Drop for EnableOnDrop {
    fn drop(&mut self) {
        self.0.enable();
    }
}
