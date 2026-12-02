# Laravel Activitylog for Laravel Rust

`laravel-activitylog` is a port of [spatie/laravel-activitylog](https://github.com/spatie/laravel-activitylog) to [Laravel Rust](https://crates.io/crates/laravel-rust). It logs what the users of your application do, and the creates, updates, and deletes of your models, in an `activity_log` table:

```rust
activity().log("Look, I logged something").await?;

let last = Activity::query().order_by(Activity::id.desc()).first().await?;
```

> [!NOTE]
> This is a community port maintained by [Rivervo](https://github.com/rivervo). It is not an official package of [Spatie](https://spatie.be), who wrote and maintain the original. It follows **spatie/laravel-activitylog 5.1.6**: the same `activity_log` table, the same configuration, and the same behavior, with Rust naming.

- [Installation](#installation)
- [Configuration](#configuration)
- [Logging activity](#logging-activity)
- [Logging model events](#logging-model-events)
- [Log options](#log-options)
- [Disabling logging](#disabling-logging)
- [Using multiple logs](#using-multiple-logs)
- [Using placeholders](#using-placeholders)
- [The causer](#the-causer)
- [The before logging hook](#the-before-logging-hook)
- [Customizing actions](#customizing-actions)
- [Buffering](#buffering)
- [Cleaning up the log](#cleaning-up-the-log)
- [Testing](#testing)
- [Differences from the PHP package](#differences-from-the-php-package)
- [License](#license)

## Installation

Add the crate to your application:

```shell
cargo add laravel-activitylog
```

Register the service provider in `src/app.rs`. Name your user type, so the logged-in user becomes the causer of activities, and each model whose events you log:

```rust
use laravel::Application;
use laravel_activitylog::ActivitylogServiceProvider;

use crate::models::{NewsItem, User};

Application::configure()
    .with_providers(|providers| {
        providers.add(
            ActivitylogServiceProvider::new()
                .user::<User>()
                .logs_activity::<NewsItem>(),
        );
    })
```

The provider registers the migration of the `activity_log` table, with the same columns as the PHP package (`log_name`, `description`, `subject_type`/`subject_id`, `event`, `causer_type`/`causer_id`, `attribute_changes`, `properties`, and the timestamps), so run it with the rest of your migrations:

```shell
laravel migrate
```

To customize the migration, copy it into your application's `database/migrations` (the PHP package's `vendor:publish --tag=activitylog-migrations`) and stop the provider from registering its own:

```shell
laravel activitylog:publish
```

```rust
providers.add(ActivitylogServiceProvider::new().ignore_migrations());
```

The crate works with the SQLite, PostgreSQL, and MySQL drivers of `laravel-rust`. Applications enable their driver on `laravel-rust`; the crate's `sqlite`, `postgres`, and `mysql` features only matter when nothing else does.

## Configuration

The settings of `config/activitylog.php` live in the `ActivitylogConfig` section:

| Setting | Environment | Default | Meaning |
| --- | --- | --- | --- |
| `enabled` | `ACTIVITYLOG_ENABLED` | `true` | If `false`, no activities are saved |
| `clean_after_days` | none | `365` | `activitylog:clean` deletes the activities older than this |
| `default_log_name` | none | `Some("default")` | The log name when none is given |
| `default_except_attributes` | none | empty | Attributes never logged, for every model |
| `buffer_enabled` | `ACTIVITYLOG_BUFFER_ENABLED` | `false` | Insert activities in bulk at the end of the request or job |

Change any of them in `with_config`:

```rust
use laravel_activitylog::ActivitylogConfig;

Application::configure()
    .with_config(|config, _| {
        let activitylog = config.section_mut::<ActivitylogConfig>();

        activitylog.clean_after_days = 90;
        activitylog.default_except_attributes = vec!["password".to_owned()];
    })
```

`default_auth_driver`, `include_soft_deleted_subjects`, `activity_model`, and `actions` have no setting; see [Differences from the PHP package](#differences-from-the-php-package).

## Logging activity

The `activity()` function starts logging an activity:

```rust
use laravel_activitylog::activity;

activity().log("Look, I logged something").await?;
```

Every activity is an `Activity` model, a row of `activity_log`:

```rust
use laravel_activitylog::Activity;

let last = Activity::query().order_by(Activity::id.desc()).first_or_fail().await?;

last.description; // "Look, I logged something"
```

### Setting a subject

Specify the model the activity was performed on with `performed_on` (or `on`):

```rust
activity()
    .performed_on(&some_content_model)
    .log("edited")
    .await?;

let last = Activity::query().order_by(Activity::id.desc()).first_or_fail().await?;

last.subject_type;                      // Some("news_item"), the model's morph name
last.subject::<NewsItem>().await?;      // Some(NewsItem { .. })
```

### Setting a causer

Specify who caused the activity with `caused_by` (or `by`):

```rust
activity()
    .caused_by(&user)
    .performed_on(&some_content_model)
    .log("edited")
    .await?;

last.causer::<User>().await?; // Some(user)
```

Any model can be a causer. `caused_by_id(id)` loads the user with the ID, and `caused_by_anonymous()` (or `by_anonymous()`) logs the activity without a causer, even when a user is logged in. Without a causer, the [default causer](#the-causer) is used: the logged-in user.

### Setting custom properties

```rust
use serde_json::json;

activity()
    .caused_by(&user)
    .performed_on(&some_content_model)
    .with_properties(json!({ "key": "value" }))
    .with_property("other", 42)
    .log("edited")
    .await?;

last.get_property("key", json!(null)); // "value"
```

`with_properties` and `with_property` take anything that implements `Serialize`, such as an enum with Serde names.

### Setting the event, the date, and more

```rust
use laravel_activitylog::ActivityEvent;

activity()
    .event(ActivityEvent::Updated) // or .event("verified")
    .created_at(laravel::now().checked_sub(10.days())?.timestamp())
    .with_changes(json!({ "attributes": { "name": "new" }, "old": { "name": "old" } }))
    .log("edited")
    .await?;
```

### Tapping the activity

`tap` changes the activity before it's saved. The callback receives a `PendingActivity`, which has the default causer set:

```rust
activity()
    .tap(|activity, _event_name| {
        activity.properties = json!({ "ip": "127.0.0.1" });
    })
    .log("edited")
    .await?;
```

`when(condition, |logger| ...)` and `unless` build the activity conditionally.

## Logging model events

Implement `LogsActivity` for a model and register it with `logs_activity::<M>()` on the provider. Its creates, updates, and deletes are then logged, with the events `created`, `updated`, and `deleted` as descriptions:

```rust
use laravel_activitylog::{LogOptions, LogsActivity};

impl LogsActivity for NewsItem {
    fn activitylog_options(&self) -> LogOptions {
        LogOptions::defaults().log_only(["name", "text"])
    }
}
```

```rust
let mut news_item = create!(NewsItem { name: "original name", text: "Lorum" }).await?;
update!(news_item { name: "updated name" }).await?;

let last = Activity::query().order_by(Activity::id.desc()).first_or_fail().await?;

last.description;        // "updated"
last.event;              // Some("updated")
last.attribute_changes;  // {"attributes": {"name": "updated name", "text": "Lorum"},
                         //  "old": {"name": "original name", "text": "Lorum"}}
```

A delete logs the model's attributes under `old`. The model's activities are `news_item.activities_as_subject()`, a query.

The activity is logged inside the write's database transaction, as the PHP package logs it from the model event, so a rolled back write leaves no activity behind. Writes through a query, such as `NewsItem::query().filter(..).delete()`, don't dispatch model events and aren't logged, as with mass updates in Eloquent.

### Customizing the events

```rust
impl LogsActivity for NewsItem {
    // Only these events (`$recordEvents`)...
    const RECORD_EVENTS: Option<&'static [&'static str]> = Some(&["deleted"]);

    // Or every event except these (`$doNotRecordEvents`)...
    const DO_NOT_RECORD_EVENTS: &'static [&'static str] = &["created"];
}
```

### Customizing the description, the log name, and the activity

```rust
impl LogsActivity for NewsItem {
    fn activitylog_options(&self) -> LogOptions {
        LogOptions::defaults()
            .use_log_name("news")
            .set_description_for_event(|event| format!("This model has been {event}"))
    }

    fn before_activity_logged(&self, activity: &mut PendingActivity, event_name: &str) {
        activity.description = Some(format!("activity.logs.message.{event_name}"));
    }
}
```

`before_activity_logged` also runs when you log an activity on the model yourself with `performed_on`. A description that is empty skips the activity.

### Relations and JSON columns

`log_only(["name", "user.name"])` logs an attribute of a related model under the key `user.name`. Implement `related_attribute` to load the relation; it receives the model's columns as they are for the values being logged, so the `old` values use the foreign key from before the update:

```rust
impl LogsActivity for NewsItem {
    async fn related_attribute(
        &self,
        attributes: &Map<String, Json>,
        relation: &str,
        attribute: &str,
    ) -> laravel::Result<Json> {
        let Some(user_id) = attributes.get("user_id").and_then(Json::as_i64) else {
            return Ok(Json::Null);
        };

        let user = User::find(user_id).await?;

        Ok(user.map_or(Json::Null, |user| serde_json::to_value(user).unwrap()[attribute].clone()))
    }
}
```

Without an override, the value comes from the relation when the model has it loaded, and is `null` otherwise.

`log_only(["json->data"])` logs a key of a JSON column, nested as `{"json": {"data": ..}}`.

### Fillable and guarded attributes

Eloquent's `$fillable` and `$guarded` are constants of `LogsActivity`, for `log_fillable()` and `log_unguarded()`:

```rust
impl LogsActivity for NewsItem {
    const FILLABLE: &'static [&'static str] = &["name", "text"];
    const GUARDED: &'static [&'static str] = &["id", "secret"];
}
```

`GUARDED` defaults to `["*"]`, which guards every attribute, as in Eloquent.

## Log options

| Method | Effect |
| --- | --- |
| `log_all()` | Log every column |
| `log_only([..])` | Log these attributes |
| `log_except([..])` | Never log these attributes (merged with `default_except_attributes`) |
| `log_fillable()` / `dont_log_fillable()` | Log the `FILLABLE` attributes |
| `log_unguarded()` | Log the attributes that aren't `GUARDED` |
| `log_only_dirty()` | Log only the attributes that changed |
| `dont_log_if_attributes_changed_only([..])` | Skip an update that changes only these attributes |
| `dont_log_empty_changes()` / `log_empty_changes()` | Skip activities without attribute changes |
| `use_log_name(..)` | The log name |
| `set_description_for_event(\|event\| ..)` | The description |
| `use_attribute_raw_values([..])` | Log these attributes as the database stores them |

Timestamps are logged as Laravel serializes dates, such as `2017-01-01T12:00:00.000000Z`; raw values keep the stored form, such as `2017-01-01 12:00:00`.

## Disabling logging

```rust
// For the rest of the request, job, or command...
let _ = activity().disable_logging();
let _ = activity().enable_logging();

// For some code...
activity().without_logging(async {
    update!(news_item { name: "silent" }).await
}).await?;

// For one record's model events...
news_item.disable_logging();
update!(news_item { name: "not logged" }).await?;
news_item.enable_logging();
```

`ActivityLogStatus::current()` holds whether logging is enabled in the current request, job, or command. It starts from the `enabled` setting.

## Using multiple logs

```rust
use laravel_activitylog::activity_in;

activity_in("other-log").log("hi").await?;
activity().use_log("other-log").log("hi").await?;

Activity::query().filter(Activity::in_log(["other-log", "default"])).get().await?;
```

Implement `IntoLogName` for an enum of your log names to pass it anywhere a log name goes.

The model's scopes are `Activity::in_log`, `Activity::caused_by(&model)`, `Activity::for_subject(&model)`, and `Activity::for_event(event)`, which you combine in `filter`.

## Using placeholders

`:subject.*`, `:causer.*`, and `:properties.*` in a description are replaced with the activity's values:

```rust
activity()
    .performed_on(&article)
    .caused_by(&user)
    .with_properties(json!({ "laravel": "awesome" }))
    .log("The subject name is :subject.name, the causer name is :causer.name and Laravel is :properties.laravel")
    .await?;
```

A placeholder without a value stays as it is.

## The causer

Without `caused_by`, an activity's causer is the default causer: the logged-in user of the request, when the provider names your user type with `user::<User>()`. The provider adds a middleware to the `web` and `api` groups that gives the activity log the request's user, loaded only when an activity needs it.

To set the causer for the rest of the request, job, or command, or for some code:

```rust
Activity::default_causer(Some(&admin));

Activity::default_causer_for(Some(&admin), async {
    activity().log("done by the admin").await
}).await?;
```

`CauserResolver::current()` resolves causers. `resolve_using` replaces its resolution:

```rust
use laravel_activitylog::{CauserResolver, ModelRef};

CauserResolver::current().resolve_using(|_input| async { Ok(Some(ModelRef::of(&system_user()))) });
```

A causer set with `default_causer` takes priority over `resolve_using`, and over `caused_by`, as in the PHP package. `User` models get `user.activities_as_causer()` from `CausesActivity`, and models that implement both traits get `activities()` from `HasActivity`.

## The before logging hook

`Activity::before_logging` runs a callback on every activity before it's saved, after the subject's `before_activity_logged`:

```rust
Activity::before_logging(|activity| {
    activity.put_property("request_id", json!(request_id()));
}).await?;
```

Register callbacks for the application's whole life on the provider: `ActivitylogServiceProvider::new().before_logging(|activity| ..)`.

## Customizing actions

The PHP package's `LogActivityAction` and `CleanActivityLogAction` are traits whose methods default to the PHP behavior. Implement the methods you change, and register the action:

```rust
use laravel_activitylog::{LogActivityAction, PendingActivity};

struct RedactPasswords;

impl LogActivityAction for RedactPasswords {
    fn transform_changes(&self, activity: &mut PendingActivity) {
        for key in ["attributes", "old"] {
            if let Some(values) = activity.attribute_changes[key].as_object_mut() {
                values.remove("password");
            }
        }
    }
}

ActivitylogServiceProvider::new().log_activity_action(RedactPasswords);
```

## Buffering

With `ACTIVITYLOG_BUFFER_ENABLED=true`, activities are kept in memory and inserted in bulk. The buffer is flushed when each web or API request ends, when a queued job is processed or fails, every hour, and when the server or worker shuts down. A console command that logs activities flushes it itself:

```rust
laravel::resolve::<ActivityBuffer>().await?.flush().await?;
```

Buffered activities have no ID until the buffer is flushed, and `log` returns `None` for them.

## Cleaning up the log

```shell
laravel activitylog:clean                # older than `clean_after_days`
laravel activitylog:clean --days=7
laravel activitylog:clean my-log         # only one log
laravel activitylog:clean --force        # without asking in production
```

Schedule it in `src/app.rs`:

```rust
.with_schedule(|schedule, _| {
    schedule.command("activitylog:clean").daily();
})
```

## Testing

The crate's tests port the PHP package's test suite to SQLite integration tests:

```shell
cargo test
```

## Differences from the PHP package

- **Version.** The port follows the 5.1.6 release. Saving activities after the subject's transaction commits (on another connection or with buffering) exists only on the PHP package's main branch after 5.1.6, and isn't ported.
- **Registration.** Models whose events are logged are registered with `logs_activity::<M>()`, and the user type with `user::<U>()`, instead of discovered by trait. `default_auth_driver` has no setting: the user type names the guard's users.
- **Soft deletes.** Laravel Rust has no soft deletes and no `restored` event, so restores aren't logged and `include_soft_deleted_subjects` has no setting. As in the PHP package, an update that sets `deleted_at` back to `NULL` isn't logged as an update.
- **Events.** Only `created`, `updated`, and `deleted` can be recorded; Eloquent's other events, such as `retrieved`, don't exist.
- **Keys.** `subject_id` and `causer_id` are integer columns, as `nullableMorphs` creates them, so subjects and causers need integer keys. The `*_type` columns store the model's morph name, such as `news_item`, rather than a PHP class name.
- **Model.** The activity model can't be swapped for your own (`activity_model`), and `subject` and `causer` are typed loaders (`activity.subject::<NewsItem>()`) rather than relations. `activities_as_subject`, `activities_as_causer`, and `activities` return queries.
- **Attribute values.** Without Eloquent casts, accessors, and mutators, an attribute's logged value is its column value: enums as stored, JSON columns as JSON, decimals as strings, timestamps formatted as `serializeDate` formats them. Related attributes come from `related_attribute`. `log_only_dirty` compares values as JSON, with numbers and numeric strings by value.
- **Dirty attributes on create.** For `dont_log_if_attributes_changed_only`, a create's changed attributes are its non-null columns.
- **Per-record switch.** `disable_logging` on a model applies to that record (by key) for the rest of the request, job, or command, rather than to one PHP object.
- **Errors.** `caused_by_id` with an unknown ID fails when the activity is logged, not when it's called. A property that can't be serialized fails `log`.
- **Buffering.** The buffer is shared by the process and flushed by the request's middleware before the response is returned, rather than after it's sent.
- **No equivalent.** `Model::unguard()` and the logger's macros (`Macroable`) have no equivalent; `when` and `unless` (`Conditionable`) do.
- **Facade.** `Activity::before_logging`, `Activity::default_causer`, and `Activity::default_causer_for` are the facade's methods. `before_logging` is `async` because it reaches the application's registry.

## License

Laravel Activitylog for Laravel Rust is open-sourced software licensed under the [MIT license](LICENSE.md). The original package is © Spatie bvba, and this port keeps its copyright notice.
