//! The activity log's configuration section: `config/activitylog.php` in the PHP package.

use laravel::config::Section;

/// The activity log's settings, read like `config/activitylog.php`.
///
/// Only `enabled` and `buffer_enabled` read the environment, as in the PHP package. Change any
/// field in your application's `with_config` callback:
///
/// ```ignore
/// use laravel_activitylog::ActivitylogConfig;
///
/// Application::configure()
///     .with_config(|config, _| {
///         let activitylog = config.section_mut::<ActivitylogConfig>();
///         activitylog.clean_after_days = 90;
///         activitylog.default_except_attributes = vec!["password".to_owned()];
///     })
/// ```
#[derive(Debug, Clone, Section)]
pub struct ActivitylogConfig {
    /// If set to `false`, no activities will be saved to the database. `activitylog.enabled`.
    #[env("ACTIVITYLOG_ENABLED", default = true)]
    pub enabled: bool,

    /// When the clean command is executed, all recorded activities older than the number of days
    /// specified here will be deleted. `activitylog.clean_after_days`.
    #[section(default = 365)]
    pub clean_after_days: i64,

    /// The log name to use when none is passed to `activity()`. `activitylog.default_log_name`.
    #[section(default = "default")]
    pub default_log_name: Option<String>,

    /// These attributes are excluded from logging for all models. Model-specific exclusions via
    /// `log_except` are merged with these. `activitylog.default_except_attributes`.
    #[section(default = Vec::new())]
    pub default_except_attributes: Vec<String>,

    /// When enabled, activities are buffered in memory and inserted in bulk at the end of the
    /// request or job. Buffered activities have no ID until the buffer is flushed.
    /// `activitylog.buffer.enabled`.
    #[env("ACTIVITYLOG_BUFFER_ENABLED", default = false)]
    pub buffer_enabled: bool,
}

/// Returns the activity log section of the application handling the current request, job, or
/// command.
pub(crate) fn current() -> ActivitylogConfig {
    laravel::config().section::<ActivitylogConfig>().clone()
}
