//! The activity log's console commands.

use std::path::Path;

use laravel::console::{Console, command};

use crate::registry::Registry;

/// The activity log's migrations, by file name.
pub const MIGRATIONS: &[(&str, &str)] = &[(
    "2026_01_01_000000_create_activity_log_table.rs",
    include_str!("../database/migrations/2026_01_01_000000_create_activity_log_table.rs"),
)];

/// Clean up old records from the activity log.
#[command("activitylog:clean")]
pub async fn clean(
    /// (optional) The log name that will be cleaned.
    log: Option<String>,
    /// (optional) Records older than this number of days will be cleaned.
    #[arg(long)]
    days: Option<String>,
    /// (optional) Force the operation to run when in production.
    #[arg(long)]
    force: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    if !confirm_to_proceed(force, console).await? {
        return Ok(1);
    }

    console.info("Cleaning activity log...");

    let max_age_in_days = match days {
        Some(days) => parse_positive_int(&days),
        None => Some(crate::config::current().clean_after_days).filter(|days| *days >= 1),
    };

    let Some(max_age_in_days) = max_age_in_days else {
        console.error("The days option must be a positive integer.");

        return Ok(1);
    };

    let registry = laravel::resolve::<Registry>().await?;
    let amount_deleted = registry
        .clean_activity_log_action
        .execute(max_age_in_days, log.as_deref())
        .await?;

    console.info(format!("Deleted {amount_deleted} record(s) from the activity log."));

    console.info("All done!");

    Ok(0)
}

/// Copy the activity log's migration into the application, so you can customize it:
/// `vendor:publish --tag=activitylog-migrations` in the PHP package.
#[command("activitylog:publish")]
pub async fn publish(
    /// Overwrite files that already exist.
    #[arg(long)]
    force: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    let directory = laravel::config().app.base_path.join("database/migrations");
    copy(console, &directory, MIGRATIONS, force)?;
    console.info(
        "Register your copy instead of the activity log's: `ActivitylogServiceProvider::new().ignore_migrations()`, \
         and touch `build.rs` or rebuild so `migrations!` sees the new file.",
    );

    Ok(())
}

fn copy(console: &mut Console, directory: &Path, files: &[(&str, &str)], force: bool) -> laravel::Result<()> {
    for (name, contents) in files {
        let path = directory.join(name);

        if path.exists() && !force {
            console.warn(format!(
                "{} already exists; pass --force to overwrite it.",
                path.display()
            ));
            continue;
        }

        std::fs::create_dir_all(directory)?;
        std::fs::write(&path, contents)?;
        console.success(format!("Copied {}", path.display()));
    }

    Ok(())
}

/// `ConfirmableTrait::confirmToProceed()`: asks before running in production, unless `--force`.
async fn confirm_to_proceed(force: bool, console: &mut Console) -> laravel::Result<bool> {
    if force || !laravel::config().app.env.is_production() {
        return Ok(true);
    }

    console.warn("The application is in production.");
    let confirmed = console
        .confirm("Are you sure you want to run this command?")
        .default(false)
        .await?;

    if !confirmed {
        console.info("Command cancelled.");
    }

    Ok(confirmed)
}

/// `filter_var($days, FILTER_VALIDATE_INT)` and `>= 1`: an integer without a fraction, leading
/// zeros, or other characters, around which whitespace is allowed.
pub(crate) fn parse_positive_int(value: &str) -> Option<i64> {
    let value = value.trim();
    let digits = value.strip_prefix(['+', '-']).unwrap_or(value);

    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }

    if digits.len() > 1 && digits.starts_with('0') {
        return None;
    }

    value.parse::<i64>().ok().filter(|days| *days >= 1)
}
