//! The actions that log and clean activities: `Spatie\Activitylog\Actions`.
//!
//! The PHP package lets an application extend `LogActivityAction` and `CleanActivityLogAction` and
//! name its classes in `activitylog.actions`. Here, implement [`LogActivityAction`] or
//! [`CleanActivityLogAction`], override the methods you need, and register the action with
//! [`ActivitylogServiceProvider::log_activity_action`](crate::ActivitylogServiceProvider::log_activity_action)
//! or [`clean_activity_log_action`](crate::ActivitylogServiceProvider::clean_activity_log_action).

use futures_util::future::BoxFuture;
use laravel::time::{Timestamp, ToSpan};
use serde_json::Value as Json;

use crate::buffer::ActivityBuffer;
use crate::model_ref::data_get;
use crate::models::Activity;
use crate::pending::{PendingActivity, stored};
use crate::registry::Registry;

/// Logs an activity: `Spatie\Activitylog\Actions\LogActivityAction`.
///
/// Every method has the PHP package's behavior as its default, so an implementation overrides
/// only what it changes, as a PHP subclass overrides protected methods:
///
/// ```ignore
/// struct RedactingAction;
///
/// impl LogActivityAction for RedactingAction {
///     fn transform_changes(&self, activity: &mut PendingActivity) {
///         if let Some(attributes) = activity.attribute_changes["attributes"].as_object_mut() {
///             attributes.remove("password");
///         }
///     }
/// }
/// ```
pub trait LogActivityAction: Send + Sync + 'static {
    /// Logs `activity` with `description`, and returns the saved activity, or `None` when the
    /// activity was buffered.
    fn execute<'a>(
        &'a self,
        mut activity: PendingActivity,
        description: &'a str,
    ) -> BoxFuture<'a, laravel::Result<Option<Activity>>> {
        Box::pin(async move {
            activity.description = Some(self.resolve_description(&activity, description));

            self.transform_changes(&mut activity);

            let registry = laravel::resolve::<Registry>().await?;

            self.before_activity_logged(&registry, &mut activity);

            for callback in registry.before_logging_callbacks() {
                callback(&mut activity);
            }

            self.save(activity).await
        })
    }

    /// The description to save: one set on the activity before logging, or else `description`,
    /// with its placeholders replaced.
    fn resolve_description(&self, activity: &PendingActivity, description: &str) -> String {
        let description = activity.description.as_deref().unwrap_or(description);
        self.replace_placeholders(description, activity)
    }

    /// Changes the activity's attribute changes before it's saved. Does nothing by default.
    fn transform_changes(&self, _activity: &mut PendingActivity) {}

    /// Calls the subject's [`before_activity_logged`](crate::LogsActivity::before_activity_logged)
    /// when the subject is a model the provider registered with `logs_activity`.
    #[doc(hidden)]
    fn before_activity_logged(&self, registry: &Registry, activity: &mut PendingActivity) {
        let Some(subject) = activity.subject.clone() else {
            return;
        };

        if let Some(hook) = registry.subject_hooks.get(&subject.type_id()) {
            let event = activity.event.clone().unwrap_or_default();
            hook(subject.model(), activity, &event);
        }
    }

    /// Saves the activity, or adds it to the buffer when buffering is enabled.
    fn save(&self, activity: PendingActivity) -> BoxFuture<'_, laravel::Result<Option<Activity>>> {
        Box::pin(async move {
            subject_key(activity.subject.as_ref())?;
            subject_key(activity.causer.as_ref())?;

            if self.should_buffer() {
                laravel::resolve::<ActivityBuffer>().await?.add(&activity);
                return Ok(None);
            }

            save_activity(&activity).await.map(Some)
        })
    }

    /// Whether activities are buffered: the `buffer_enabled` setting.
    fn should_buffer(&self) -> bool {
        crate::config::current().buffer_enabled
    }

    /// Replaces `:subject.*`, `:causer.*`, and `:properties.*` placeholders in `description` with
    /// the activity's values.
    fn replace_placeholders(&self, description: &str, activity: &PendingActivity) -> String {
        replace_placeholders(description, activity)
    }
}

/// The PHP package's `LogActivityAction`, unchanged.
#[derive(Debug, Clone, Copy, Default)]
pub struct DefaultLogActivityAction;

impl LogActivityAction for DefaultLogActivityAction {}

/// Deletes old activities: `Spatie\Activitylog\Actions\CleanActivityLogAction`.
pub trait CleanActivityLogAction: Send + Sync + 'static {
    /// Deletes the activities older than `max_age_in_days`, only in `log_name` when given, and
    /// returns how many it deleted.
    fn execute<'a>(&'a self, max_age_in_days: i64, log_name: Option<&'a str>) -> BoxFuture<'a, laravel::Result<u64>> {
        Box::pin(async move {
            let cut_off_date = self.get_cut_off_date(max_age_in_days)?;
            self.delete_old_activities(cut_off_date, log_name).await
        })
    }

    /// The time before which activities are deleted.
    ///
    /// # Errors
    ///
    /// Fails when `max_age_in_days` is out of range.
    fn get_cut_off_date(&self, max_age_in_days: i64) -> laravel::Result<Timestamp> {
        laravel::now()
            .checked_sub(max_age_in_days.days())
            .map(|cut_off_date| cut_off_date.timestamp())
            .map_err(|error| laravel::Error::msg(error.to_string()))
    }

    /// Deletes the activities created before `cut_off_date`, only in `log_name` when given.
    fn delete_old_activities<'a>(
        &'a self,
        cut_off_date: Timestamp,
        log_name: Option<&'a str>,
    ) -> BoxFuture<'a, laravel::Result<u64>> {
        Box::pin(async move {
            let mut query = Activity::query().filter(Activity::created_at.lt(cut_off_date));

            if let Some(log_name) = log_name {
                query = query.filter(Activity::in_log([log_name]));
            }

            query.delete().await
        })
    }
}

/// The PHP package's `CleanActivityLogAction`, unchanged.
#[derive(Debug, Clone, Copy, Default)]
pub struct DefaultCleanActivityLogAction;

impl CleanActivityLogAction for DefaultCleanActivityLogAction {}

/// Inserts `activity` into the `activity_log` table.
pub(crate) async fn save_activity(activity: &PendingActivity) -> laravel::Result<Activity> {
    let mut create = Activity::create()
        .log_name(activity.log_name.clone())
        .description(activity.description.clone().unwrap_or_default())
        .subject_type(activity.subject_type().map(str::to_owned))
        .subject_id(subject_key(activity.subject.as_ref())?)
        .event(activity.event.clone())
        .causer_type(activity.causer_type().map(str::to_owned))
        .causer_id(subject_key(activity.causer.as_ref())?)
        .attribute_changes(Some(stored(&activity.attribute_changes)))
        .properties(Some(stored(&activity.properties)));

    if let Some(created_at) = activity.created_at {
        create = create.created_at(created_at);
    }

    if let Some(updated_at) = activity.updated_at {
        create = create.updated_at(updated_at);
    }

    create.await
}

pub(crate) fn subject_key(model: Option<&crate::ModelRef>) -> laravel::Result<Option<i64>> {
    model.map_or(Ok(None), crate::ModelRef::key)
}

/// `preg_replace_callback('/:[a-z0-9._-]+(?<![.])/i', ..)` of the PHP package.
pub(crate) fn replace_placeholders(description: &str, activity: &PendingActivity) -> String {
    let mut output = String::with_capacity(description.len());
    let mut rest = description;

    while let Some(colon) = rest.find(':') {
        output.push_str(&rest[..colon]);
        let after = &rest[colon + 1..];
        let run = after
            .find(|character: char| !(character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-')))
            .unwrap_or(after.len());
        let name = after[..run].trim_end_matches('.');

        if name.is_empty() {
            output.push(':');
            rest = after;
            continue;
        }

        let placeholder = &rest[colon..colon + 1 + name.len()];
        output.push_str(&replacement(placeholder, name, activity));
        rest = &after[name.len()..];
    }

    output.push_str(rest);
    output
}

fn replacement(placeholder: &str, name: &str, activity: &PendingActivity) -> String {
    let attribute = name.split('.').next().unwrap_or(name);
    let property = name.split_once('.').map_or(name, |(_, property)| property);

    let value = match attribute {
        "subject" | "causer" => {
            let model = if attribute == "subject" {
                &activity.subject
            } else {
                &activity.causer
            };

            match model.as_ref().and_then(|model| model.get(property)) {
                None | Some(Json::Null) => return placeholder.to_owned(),
                Some(value) => value,
            }
        }
        "properties" => {
            if activity.properties.is_null() {
                return placeholder.to_owned();
            }

            match data_get(&activity.properties, property) {
                None => return placeholder.to_owned(),
                Some(value) => value.clone(),
            }
        }
        _ => return placeholder.to_owned(),
    };

    match value {
        Json::String(text) => text,
        Json::Null => String::new(),
        Json::Bool(true) => "1".to_owned(),
        Json::Bool(false) => String::new(),
        other => other.to_string(),
    }
}
