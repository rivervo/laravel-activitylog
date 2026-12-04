#![allow(dead_code)]

use laravel::auth::{Authenticatable, RememberToken};
use laravel::foundation::ApplicationBuilder;
use laravel::hash::PasswordHash;
use laravel::model::{self, create, model};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel_activitylog::{
    Activity, ActivitylogServiceProvider, CausesActivity, LogOptions, LogsActivity, PendingActivity,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};

#[model]
#[derive(Authenticatable)]
pub struct User {
    pub id: i64,
    pub name: Option<String>,
    pub email: Option<String>,
    #[serde(skip)]
    pub password: Option<PasswordHash>,
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
    pub text: Option<String>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
    pub deleted_at: Option<Timestamp>,
}

impl CausesActivity for User {}

impl LogsActivity for User {}

/// The options an `Article` logs with in the current test, which a test sets with `options`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Options {
    pub log_only: Vec<String>,
    pub log_except: Vec<String>,
    pub log_fillable: bool,
    pub log_unguarded: bool,
    pub log_only_dirty: bool,
    pub dont_log_empty_changes: bool,
    pub log_name: Option<String>,
    pub ignored: Vec<String>,
    pub raw: Vec<String>,
    pub describe: bool,
    pub tap_description: bool,
}

pub fn options(options: Options) {
    laravel::context::add_hidden("article_options", options);
}

fn current_options() -> LogOptions {
    let options: Options = laravel::context::get_hidden("article_options").unwrap_or_default();
    let mut log = LogOptions::defaults();

    if !options.log_only.is_empty() {
        log = log.log_only(&options.log_only);
    }
    if !options.log_except.is_empty() {
        log = log.log_except(&options.log_except);
    }
    if options.log_fillable {
        log = log.log_fillable();
    }
    if options.log_unguarded {
        log = log.log_unguarded();
    }
    if options.log_only_dirty {
        log = log.log_only_dirty();
    }
    if options.dont_log_empty_changes {
        log = log.dont_log_empty_changes();
    }
    if options.log_name.is_some() {
        log = log.use_log_name(options.log_name.clone());
    }
    if !options.ignored.is_empty() {
        log = log.dont_log_if_attributes_changed_only(&options.ignored);
    }
    if !options.raw.is_empty() {
        log = log.use_attribute_raw_values(&options.raw);
    }
    if options.describe {
        log = log.set_description_for_event(|event| format!("The article has been {event}"));
    }

    log
}

#[model]
pub struct Article {
    pub id: i64,
    pub name: Option<String>,
    pub text: Option<String>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
    pub deleted_at: Option<Timestamp>,
    pub user_id: Option<i64>,
    pub json: Option<Json>,
    pub status: Option<String>,
    pub published_at: Option<Timestamp>,
}

impl LogsActivity for Article {
    const FILLABLE: &'static [&'static str] = &["name", "text"];

    fn activitylog_options(&self) -> LogOptions {
        current_options()
    }

    fn before_activity_logged(&self, activity: &mut PendingActivity, event_name: &str) {
        let options: Options = laravel::context::get_hidden("article_options").unwrap_or_default();

        if options.tap_description {
            activity.description = Some(format!("my custom description for {event_name}"));
            let count = activity.get_property("tapped", Json::from(0)).as_i64().unwrap_or(0);
            activity.put_property("tapped", Json::from(count + 1));
        }
    }

    async fn related_attribute(
        &self,
        attributes: &Map<String, Json>,
        relation: &str,
        attribute: &str,
    ) -> laravel::Result<Json> {
        if relation != "user" {
            return Ok(Json::Null);
        }

        let Some(user_id) = attributes.get("user_id").and_then(Json::as_i64) else {
            return Ok(Json::Null);
        };

        let user = User::find(user_id).await?;

        Ok(user
            .map(|user| serde_json::to_value(user).unwrap_or(Json::Null)[attribute].clone())
            .unwrap_or(Json::Null))
    }
}

/// An article that doesn't record deletes, logs its unguarded attributes, and guards `text`.
#[model(table = "articles")]
pub struct GuardedArticle {
    pub id: i64,
    pub name: Option<String>,
    pub text: Option<String>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
    pub deleted_at: Option<Timestamp>,
    pub user_id: Option<i64>,
    pub json: Option<Json>,
    pub status: Option<String>,
    pub published_at: Option<Timestamp>,
}

impl LogsActivity for GuardedArticle {
    const DO_NOT_RECORD_EVENTS: &'static [&'static str] = &["deleted"];
    const GUARDED: &'static [&'static str] = &[
        "text",
        "id",
        "created_at",
        "updated_at",
        "deleted_at",
        "user_id",
        "json",
        "status",
        "published_at",
    ];

    fn activitylog_options(&self) -> LogOptions {
        LogOptions::defaults().log_unguarded()
    }
}

pub fn provider() -> ActivitylogServiceProvider {
    ActivitylogServiceProvider::new()
        .user::<User>()
        .logs_activity::<Article>()
        .logs_activity::<GuardedArticle>()
}

pub fn configure() -> ApplicationBuilder {
    configure_with(provider())
}

laravel::db::migrations!(fn migrations = "tests/database/migrations");

pub fn configure_with(provider: ActivitylogServiceProvider) -> ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([("DATABASE_URL", "sqlite::memory:")])
        .with_providers(|providers| {
            providers.add(provider);
        })
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
        })
        .with_migrations(migrations())
        .refresh_database()
}

pub fn create() -> Application {
    configure().create()
}

/// Seeds the two users and two articles the PHP package's test case seeds.
pub async fn seed() -> laravel::Result<()> {
    for index in [1, 0] {
        create!(User {
            name: format!("name {index}"),
            email: format!("user{index}@example.com")
        })
        .quietly()
        .await?;
    }

    for index in [1, 0] {
        create!(Article {
            name: format!("name {index}")
        })
        .quietly()
        .await?;
    }

    Ok(())
}

pub async fn last_activity() -> laravel::Result<Option<Activity>> {
    Activity::query().order_by(Activity::id.desc()).first().await
}

pub async fn activity_count() -> laravel::Result<u64> {
    Activity::query().count().await
}

pub async fn first_user() -> laravel::Result<User> {
    User::query().order_by(User::id.asc()).first_or_fail().await
}

pub async fn first_article() -> laravel::Result<Article> {
    Article::query().order_by(Article::id.asc()).first_or_fail().await
}
