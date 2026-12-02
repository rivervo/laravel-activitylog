//! What the service provider registers for the activity log to find at runtime.

use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use futures_util::future::BoxFuture;

use crate::actions::{CleanActivityLogAction, LogActivityAction};
use crate::model_ref::ModelRef;
use crate::pending::PendingActivity;
use crate::state::CauserId;

/// Loads the user with an ID.
pub(crate) type FindUser = fn(CauserId) -> BoxFuture<'static, laravel::Result<Option<ModelRef>>>;

/// Calls a model's `before_activity_logged`.
pub(crate) type SubjectHook = fn(&(dyn Any + Send + Sync), &mut PendingActivity, &str);

/// A callback that `before_logging` registers.
pub type BeforeLogging = Arc<dyn Fn(&mut PendingActivity) + Send + Sync>;

/// What the service provider registers for the activity log to find at runtime.
#[doc(hidden)]
pub struct Registry {
    pub(crate) find_user: Option<FindUser>,
    pub(crate) subject_hooks: HashMap<TypeId, SubjectHook>,
    pub(crate) before_logging: Mutex<Vec<BeforeLogging>>,
    pub(crate) log_activity_action: Arc<dyn LogActivityAction>,
    pub(crate) clean_activity_log_action: Arc<dyn CleanActivityLogAction>,
}

impl Registry {
    pub(crate) fn before_logging_callbacks(&self) -> Vec<BeforeLogging> {
        self.before_logging
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub(crate) fn add_before_logging(&self, callback: BeforeLogging) {
        self.before_logging
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(callback);
    }

    pub(crate) fn clear_before_logging(&self) {
        self.before_logging
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }
}
