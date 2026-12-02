//! A port of the PHP package's `tests/Traits/LogsActivityTest.php` and
//! `tests/Traits/DetectsChangesTest.php`.

mod common;

use common::{Article, GuardedArticle, Options, User, activity_count, last_activity, options};
use laravel::db;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel_activitylog::{Activity, ActivitylogConfig, HasActivity, LogsActivity, activity};
use serde_json::{Value as Json, json};

fn log_only(attributes: &[&str]) -> Options {
    Options {
        log_only: attributes.iter().map(|name| (*name).to_owned()).collect(),
        ..Default::default()
    }
}

async fn changes() -> laravel::Result<Json> {
    Ok(last_activity().await?.unwrap().attribute_changes.unwrap())
}

#[laravel::test(app = common::create)]
async fn it_will_log_the_creation_of_the_model(_app: Application) -> laravel::Result<()> {
    let article = create!(Article { name: "my name" }).await?;

    let activity = last_activity().await?.unwrap();
    assert_eq!(activity_count().await?, 1);
    assert_eq!(activity.subject::<Article>().await?.unwrap().id, article.id);
    assert_eq!(activity.description, "created");
    assert_eq!(activity.event.as_deref(), Some("created"));
    assert_eq!(activity.log_name.as_deref(), Some("default"));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_skip_logging_model_events_if_asked_to(_app: Application) -> laravel::Result<()> {
    let mut article = create!(Article { name: "my name" }).await?;
    article.disable_logging();

    update!(article { name: "my new name" }).await?;

    assert_eq!(activity_count().await?, 1);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_switch_on_activity_logging_after_disabling_it(_app: Application) -> laravel::Result<()> {
    let mut article = create!(Article { name: "my name" }).await?;
    article.disable_logging();
    update!(article { name: "my new name" }).await?;

    article.enable_logging();
    update!(article { name: "my newer name" }).await?;

    assert_eq!(activity_count().await?, 2);
    assert_eq!(last_activity().await?.unwrap().description, "updated");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_does_not_log_when_logging_is_disabled(_app: Application) -> laravel::Result<()> {
    activity()
        .without_logging(async { create!(Article { name: "my name" }).await })
        .await?;

    assert_eq!(activity_count().await?, 0);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_exclude_specific_events_from_being_logged(_app: Application) -> laravel::Result<()> {
    let mut article = create!(GuardedArticle { name: "my name" }).await?;
    update!(article { name: "my new name" }).await?;
    article.delete().await?;

    let descriptions: Vec<String> = Activity::query()
        .order_by(Activity::id.asc())
        .get()
        .await?
        .into_iter()
        .map(|activity| activity.description)
        .collect();
    assert_eq!(descriptions, ["created", "updated"]);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_will_log_an_update_of_the_model(_app: Application) -> laravel::Result<()> {
    let mut article = create!(Article { name: "my name" }).await?;

    update!(article { name: "changed name" }).await?;

    let activity = last_activity().await?.unwrap();
    assert_eq!(activity_count().await?, 2);
    assert_eq!(activity.subject_id, Some(article.id));
    assert_eq!(activity.description, "updated");
    assert_eq!(activity.event.as_deref(), Some("updated"));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_will_log_the_deletion_of_a_model(_app: Application) -> laravel::Result<()> {
    let article = create!(Article { name: "my name" }).await?;
    let id = article.id;

    article.delete().await?;

    let activity = last_activity().await?.unwrap();
    assert_eq!(activity_count().await?, 2);
    assert_eq!(activity.subject_type.as_deref(), Some("article"));
    assert_eq!(activity.subject_id, Some(id));
    assert_eq!(activity.description, "deleted");
    assert!(activity.subject::<Article>().await?.is_none());
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_does_not_log_an_update_that_restores_a_model(_app: Application) -> laravel::Result<()> {
    let mut article = create!(Article {
        name: "my name",
        deleted_at: laravel::now()
    })
    .await?;

    update!(article {
        deleted_at: None::<laravel::time::Timestamp>
    })
    .await?;

    assert_eq!(activity_count().await?, 1);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_fetch_all_activity_for_a_model(_app: Application) -> laravel::Result<()> {
    let mut article = create!(Article { name: "my name" }).await?;
    update!(article { name: "changed name" }).await?;

    assert_eq!(article.activities_as_subject().count().await?, 2);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn has_activity_combines_logging_and_causing(_app: Application) -> laravel::Result<()> {
    let user = create!(User { name: "user" }).quietly().await?;
    activity().performed_on(&user).log("subject").await?;
    activity().caused_by(&user).log("causer").await?;

    assert_eq!(user.activities().count().await?, 1);
    assert_eq!(user.activities().first_or_fail().await?.description, "subject");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_log_activity_to_log_named_in_the_model(_app: Application) -> laravel::Result<()> {
    options(Options {
        log_name: Some("custom_log".to_owned()),
        ..Default::default()
    });

    let article = create!(Article { name: "my name" }).await?;

    assert_eq!(
        article
            .activities_as_subject()
            .first_or_fail()
            .await?
            .log_name
            .as_deref(),
        Some("custom_log")
    );
    assert_eq!(
        Activity::query()
            .filter(Activity::in_log(["custom_log"]))
            .count()
            .await?,
        1
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_will_not_log_an_update_if_only_ignored_attributes_are_changed(_app: Application) -> laravel::Result<()> {
    options(Options {
        ignored: vec!["text".to_owned(), "updated_at".to_owned()],
        ..Default::default()
    });

    let mut article = create!(Article { name: "my name" }).await?;
    update!(article { text: "ignore me" }).await?;

    assert_eq!(activity_count().await?, 1);
    assert_eq!(last_activity().await?.unwrap().description, "created");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_uses_the_description_for_event(_app: Application) -> laravel::Result<()> {
    options(Options {
        describe: true,
        ..Default::default()
    });

    create!(Article { name: "my name" }).await?;

    assert_eq!(
        last_activity().await?.unwrap().description,
        "The article has been created"
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_will_only_call_before_activity_logged_once(_app: Application) -> laravel::Result<()> {
    options(Options {
        tap_description: true,
        ..Default::default()
    });

    create!(Article { name: "my name" }).await?;

    let activity = last_activity().await?.unwrap();
    assert_eq!(activity.description, "my custom description for created");
    assert_eq!(activity.get_property("tapped", Json::Null), 1);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_log_activity_on_subject_by_same_causer(_app: Application) -> laravel::Result<()> {
    let user = create!(User { name: "user" }).quietly().await?;
    laravel_activitylog::CauserResolver::current().set_causer(Some(&user));

    create!(Article { name: "my name" }).await?;

    let activity = last_activity().await?.unwrap();
    assert_eq!(activity.causer_id, Some(user.id));
    assert_eq!(Activity::query().filter(Activity::caused_by(&user)).count().await?, 1);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_will_not_submit_log_when_there_is_no_changes(_app: Application) -> laravel::Result<()> {
    options(Options {
        log_only: vec!["text".to_owned()],
        dont_log_empty_changes: true,
        log_only_dirty: true,
        ..Default::default()
    });

    let mut article = create!(Article {
        name: "my name",
        text: "my text"
    })
    .await?;
    update!(article { name: "my new name" }).await?;

    assert_eq!(activity_count().await?, 1);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_logs_activity_in_the_writes_transaction(_app: Application) -> laravel::Result<()> {
    let result = db::transaction(async |_| {
        create!(Article { name: "rolled back" }).await?;
        Err::<(), _>(laravel::Error::msg("roll back"))
    })
    .await;

    assert!(result.is_err());
    assert_eq!(activity_count().await?, 0);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_store_the_values_when_creating_a_model(_app: Application) -> laravel::Result<()> {
    options(log_only(&["name", "text"]));

    create!(Article { name: "my name" }).await?;

    assert_eq!(
        changes().await?,
        json!({ "attributes": { "name": "my name", "text": null } })
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_store_the_changes_when_updating_a_model(_app: Application) -> laravel::Result<()> {
    options(log_only(&["name", "text"]));
    let mut article = create!(Article { name: "my name" }).await?;

    update!(article {
        name: "updated name",
        text: "updated text"
    })
    .await?;

    assert_eq!(
        changes().await?,
        json!({
            "attributes": { "name": "updated name", "text": "updated text" },
            "old": { "name": "my name", "text": null },
        })
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_store_dirty_changes_only(_app: Application) -> laravel::Result<()> {
    options(Options {
        log_only_dirty: true,
        ..log_only(&["name", "text"])
    });
    let mut article = create!(Article { name: "my name" }).await?;

    update!(article { name: "updated name" }).await?;

    assert_eq!(
        changes().await?,
        json!({ "attributes": { "name": "updated name" }, "old": { "name": "my name" } })
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_store_dirty_changes_for_swapping_values(_app: Application) -> laravel::Result<()> {
    options(Options {
        log_only_dirty: true,
        ..log_only(&["name", "text"])
    });
    let mut article = create!(Article {
        name: "my name",
        text: "my text"
    })
    .await?;

    update!(article {
        name: "my text",
        text: "my name"
    })
    .await?;

    assert_eq!(
        changes().await?,
        json!({
            "attributes": { "name": "my text", "text": "my name" },
            "old": { "name": "my name", "text": "my text" },
        })
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_store_the_relation_values(_app: Application) -> laravel::Result<()> {
    options(log_only(&["name", "text", "user.name"]));
    let user = create!(User { name: "user name" }).quietly().await?;
    let mut article = create!(Article {
        name: "original name",
        text: "original text",
        user_id: user.id
    })
    .await?;

    update!(article {
        name: "updated name",
        text: "updated text"
    })
    .await?;

    assert_eq!(
        changes().await?,
        json!({
            "attributes": { "name": "updated name", "text": "updated text", "user.name": "user name" },
            "old": { "name": "original name", "text": "original text", "user.name": "user name" },
        })
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_store_empty_relation_values(_app: Application) -> laravel::Result<()> {
    options(log_only(&["name", "text", "user.name"]));
    let mut article = create!(Article {
        name: "original name",
        text: "original text"
    })
    .await?;

    update!(article {
        name: "updated name",
        text: "updated text"
    })
    .await?;

    assert_eq!(
        changes().await?,
        json!({
            "attributes": { "name": "updated name", "text": "updated text", "user.name": null },
            "old": { "name": "original name", "text": "original text", "user.name": null },
        })
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_store_the_changes_when_updating_a_related_model(_app: Application) -> laravel::Result<()> {
    options(log_only(&["name", "text", "user.name"]));
    let user = create!(User { name: "a name" }).quietly().await?;
    let another = create!(User { name: "another name" }).quietly().await?;
    let mut article = create!(Article {
        name: "name",
        text: "text",
        user_id: user.id
    })
    .await?;

    update!(article { user_id: another.id }).await?;

    assert_eq!(
        changes().await?,
        json!({
            "attributes": { "name": "name", "text": "text", "user.name": "another name" },
            "old": { "name": "name", "text": "text", "user.name": "a name" },
        })
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_will_store_no_changes_when_not_logging_attributes(_app: Application) -> laravel::Result<()> {
    options(log_only(&[]));

    create!(Article { name: "updated name" }).await?;

    assert_eq!(changes().await?, json!([]));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_will_store_the_values_when_deleting_the_model(_app: Application) -> laravel::Result<()> {
    options(log_only(&["name", "text"]));
    let article = create!(Article { name: "my name" }).await?;

    article.delete().await?;

    let activity = last_activity().await?.unwrap();
    assert_eq!(activity.description, "deleted");
    assert_eq!(
        activity.attribute_changes.unwrap(),
        json!({ "old": { "name": "my name", "text": null } })
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_use_fillable_as_loggable_attributes(_app: Application) -> laravel::Result<()> {
    options(Options {
        log_fillable: true,
        ..Default::default()
    });

    create!(Article { name: "my name" }).await?;

    assert_eq!(
        changes().await?,
        json!({ "attributes": { "name": "my name", "text": null } })
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_use_both_fillable_and_log_attributes(_app: Application) -> laravel::Result<()> {
    options(Options {
        log_fillable: true,
        ..log_only(&["name", "status"])
    });

    create!(Article {
        name: "my name",
        status: "draft"
    })
    .await?;

    assert_eq!(
        changes().await?,
        json!({ "attributes": { "name": "my name", "text": null, "status": "draft" } })
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_use_unguarded_as_loggable_attributes(_app: Application) -> laravel::Result<()> {
    create!(GuardedArticle {
        name: "my name",
        text: "my text"
    })
    .await?;

    assert_eq!(changes().await?, json!({ "attributes": { "name": "my name" } }));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_will_store_no_changes_when_all_attributes_are_guarded(_app: Application) -> laravel::Result<()> {
    options(Options {
        log_unguarded: true,
        ..Default::default()
    });

    create!(Article { name: "my name" }).await?;

    assert_eq!(changes().await?, json!([]));
    Ok(())
}

fn is_serialized_date(value: &Json) -> bool {
    value
        .as_str()
        .is_some_and(|value| value.len() == 27 && value.ends_with('Z') && value.as_bytes()[19] == b'.')
}

#[laravel::test(app = common::create)]
async fn it_can_use_wildcard_for_loggable_attributes(_app: Application) -> laravel::Result<()> {
    options(log_only(&["*"]));

    let article = create!(Article { name: "my name" }).await?;

    let changes = changes().await?;
    let attributes = changes["attributes"].as_object().unwrap();
    let keys: Vec<&str> = attributes.keys().map(String::as_str).collect();
    assert_eq!(
        keys,
        [
            "id",
            "name",
            "text",
            "created_at",
            "updated_at",
            "deleted_at",
            "user_id",
            "json",
            "status",
            "published_at"
        ]
    );
    assert_eq!(attributes["id"], article.id);
    assert_eq!(attributes["name"], "my name");
    assert_eq!(attributes["deleted_at"], Json::Null);
    assert!(is_serialized_date(&attributes["created_at"]));
    assert!(is_serialized_date(&attributes["updated_at"]));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_use_wildcard_with_relation(_app: Application) -> laravel::Result<()> {
    options(log_only(&["*", "user.name"]));
    let user = create!(User { name: "user name" }).quietly().await?;

    create!(Article {
        name: "article name",
        user_id: user.id
    })
    .await?;

    let changes = changes().await?;
    assert_eq!(changes["attributes"]["user.name"], "user name");
    assert_eq!(changes["attributes"]["user_id"], user.id);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_use_ignored_attributes_while_updating(_app: Application) -> laravel::Result<()> {
    options(Options {
        log_except: vec!["name".to_owned(), "updated_at".to_owned()],
        ..log_only(&["*"])
    });

    create!(Article { name: "my name" }).await?;

    let changes = changes().await?;
    let attributes = changes["attributes"].as_object().unwrap();
    assert!(!attributes.contains_key("name"));
    assert!(!attributes.contains_key("updated_at"));
    assert!(attributes.contains_key("created_at"));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_logs_raw_values_when_asked_to(_app: Application) -> laravel::Result<()> {
    options(Options {
        raw: vec!["published_at".to_owned()],
        ..log_only(&["published_at", "created_at"])
    });
    let published_at: laravel::time::Timestamp = "2024-02-29T15:30:00Z".parse().unwrap();

    create!(Article {
        published_at: published_at
    })
    .await?;

    let changes = changes().await?;
    assert_eq!(changes["attributes"]["published_at"], "2024-02-29 15:30:00");
    assert!(is_serialized_date(&changes["attributes"]["created_at"]));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_store_the_changes_of_json_attributes(_app: Application) -> laravel::Result<()> {
    options(Options {
        log_only_dirty: true,
        ..log_only(&["name", "json->data"])
    });

    create!(Article {
        name: "I am JSON",
        json: json!({ "data": "test" })
    })
    .await?;

    assert_eq!(
        changes().await?,
        json!({ "attributes": { "name": "I am JSON", "json": { "data": "test" } } })
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_will_not_store_changes_to_untracked_json(_app: Application) -> laravel::Result<()> {
    options(Options {
        log_only_dirty: true,
        ..log_only(&["name", "json->data"])
    });
    let mut article = create!(Article {
        name: "a name",
        json: json!({ "unTracked": "test" })
    })
    .await?;

    update!(article {
        name: "I am JSON",
        json: json!({ "unTracked": "different string" })
    })
    .await?;

    assert_eq!(
        changes().await?,
        json!({ "attributes": { "name": "I am JSON" }, "old": { "name": "a name" } })
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_will_access_further_than_level_one_json_attribute(_app: Application) -> laravel::Result<()> {
    options(log_only(&["json->data->missing", "json->data->level"]));

    create!(Article {
        json: json!({ "data": { "level": "deep" } })
    })
    .await?;

    assert_eq!(
        changes().await?,
        json!({ "attributes": { "json": { "data": { "missing": null, "level": "deep" } } } })
    );
    Ok(())
}

fn except_text_globally() -> Application {
    common::configure()
        .with_config(|config, _| {
            config.section_mut::<ActivitylogConfig>().default_except_attributes = vec!["text".to_owned()];
        })
        .create()
}

#[laravel::test(app = except_text_globally)]
async fn it_can_exclude_attributes_globally(_app: Application) -> laravel::Result<()> {
    options(log_only(&["name", "text"]));

    create!(Article {
        name: "my name",
        text: "my text"
    })
    .await?;

    assert_eq!(changes().await?, json!({ "attributes": { "name": "my name" } }));
    Ok(())
}

#[laravel::test(app = except_text_globally)]
async fn it_merges_default_except_attributes_with_log_except(_app: Application) -> laravel::Result<()> {
    options(Options {
        log_except: vec!["name".to_owned()],
        ..log_only(&["*"])
    });

    create!(Article {
        name: "my name",
        text: "my text"
    })
    .await?;

    let changes = changes().await?;
    let attributes = changes["attributes"].as_object().unwrap();
    assert!(!attributes.contains_key("name"));
    assert!(!attributes.contains_key("text"));
    assert!(attributes.contains_key("id"));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn attributes_to_be_logged_reads_the_options(_app: Application) -> laravel::Result<()> {
    options(Options {
        log_fillable: true,
        ..log_only(&["name", "status"])
    });

    let article = laravel::model::without_events(async { create!(Article { name: "x" }).await }).await?;

    assert_eq!(article.attributes_to_be_logged(), ["name", "text", "status"]);
    Ok(())
}
