//! Activity logging for Laravel Rust: log what the users of your application do, and the changes
//! of your models.
//!
//! A community port of [spatie/laravel-activitylog](https://github.com/spatie/laravel-activitylog)
//! by Rivervo, following its version 5.1.6. See the README for installation and usage.

mod actions;
mod buffer;
pub mod commands;
mod config;
mod error;
mod event;
mod logger;
mod logs_activity;
mod middleware;
mod model_ref;
pub mod models;
mod options;
mod pending;
mod provider;
mod registry;
mod state;

pub use actions::{CleanActivityLogAction, DefaultCleanActivityLogAction, DefaultLogActivityAction, LogActivityAction};
pub use buffer::ActivityBuffer;
pub use config::ActivitylogConfig;
pub use error::CouldNotLogActivity;
pub use event::{ActivityEvent, IntoLogName};
pub use logger::{ActivityLogger, activity, activity_in};
pub use logs_activity::{CausesActivity, HasActivity, LogsActivity};
pub use middleware::ActivitylogMiddleware;
pub use model_ref::ModelRef;
pub use models::Activity;
pub use options::{DescriptionForEvent, LogOptions};
pub use pending::PendingActivity;
pub use provider::ActivitylogServiceProvider;
pub use registry::BeforeLogging;
#[doc(hidden)]
pub use registry::Registry;
pub use state::{ActivityLogStatus, CauserId, CauserInput, CauserResolver, ResolveCauser};
