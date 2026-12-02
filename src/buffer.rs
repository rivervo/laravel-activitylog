//! Buffered logging: `Spatie\Activitylog\Support\ActivityBuffer`.

use std::sync::{Mutex, PoisonError};

use laravel::db::{self, Value, Values};
use serde_json::Value as Json;

use crate::actions::subject_key;
use crate::pending::{PendingActivity, stored};

/// The rows inserted by one statement, which keeps the statement under every database's
/// parameter limit.
const ROWS_PER_INSERT: usize = 1000;

/// Activities kept in memory and inserted together, when the `buffer_enabled` setting is on.
///
/// The provider flushes the buffer when a request ends, when a queued job is processed or fails,
/// and when the server or worker shuts down. Flush it yourself at the end of a console command
/// that logs activities, with `laravel::resolve::<ActivityBuffer>().await?.flush().await?`.
#[derive(Debug, Default)]
pub struct ActivityBuffer {
    pending: Mutex<Vec<Values>>,
}

impl ActivityBuffer {
    /// Adds `activity` to the buffer.
    ///
    /// The activity's timestamps are set now, as the PHP package's `updateTimestamps` does: a
    /// given `created_at` or `updated_at` is kept.
    pub fn add(&self, activity: &PendingActivity) {
        let row = prepare_for_insert(activity);
        self.lock().push(row);
    }

    /// Inserts the buffered activities in one transaction. When an insert fails, the whole buffer
    /// stays pending.
    ///
    /// # Errors
    ///
    /// Fails when the insert fails.
    pub async fn flush(&self) -> laravel::Result<()> {
        let rows = std::mem::take(&mut *self.lock());

        if rows.is_empty() {
            return Ok(());
        }

        let mut chunks: Vec<Vec<Values>> = Vec::new();
        let mut current = Vec::new();
        for row in rows.iter().cloned() {
            current.push(row);
            if current.len() == ROWS_PER_INSERT {
                chunks.push(std::mem::take(&mut current));
            }
        }
        if !current.is_empty() {
            chunks.push(current);
        }

        let result = db::transaction(async move |_| {
            for chunk in chunks {
                db::table("activity_log").insert(chunk).await?;
            }

            Ok(())
        })
        .await;

        if result.is_err() {
            let mut pending = self.lock();
            let newer = std::mem::take(&mut *pending);
            *pending = rows;
            pending.extend(newer);
        }

        result
    }

    /// Whether activities are waiting to be inserted.
    pub fn has_pending(&self) -> bool {
        !self.lock().is_empty()
    }

    /// How many activities are waiting to be inserted.
    pub fn count(&self) -> usize {
        self.lock().len()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Values>> {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn json(value: &Json) -> Value<'static> {
    Value::json(stored(value))
}

fn prepare_for_insert(activity: &PendingActivity) -> Values {
    let now = laravel::now().timestamp();

    Values::new()
        .set("attribute_changes", json(&activity.attribute_changes))
        .set("causer_id", subject_key(activity.causer.as_ref()).ok().flatten())
        .set("causer_type", activity.causer_type().map(str::to_owned))
        .set("created_at", activity.created_at.unwrap_or(now))
        .set("description", activity.description.clone().unwrap_or_default())
        .set("event", activity.event.clone())
        .set("log_name", activity.log_name.clone())
        .set("properties", json(&activity.properties))
        .set("subject_id", subject_key(activity.subject.as_ref()).ok().flatten())
        .set("subject_type", activity.subject_type().map(str::to_owned))
        .set("updated_at", activity.updated_at.unwrap_or(now))
}
