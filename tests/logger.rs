//! A port of the PHP package's `tests/Support/ActivityLoggerTest.php`.

mod common;

use common::{Article, User, first_article, first_user, last_activity, seed};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use laravel_activitylog::{
    Activity, ActivityLogger, ActivitylogConfig, CauserResolver, CouldNotLogActivity, PendingActivity, activity,
    activity_in,
};
use serde::Serialize;
use serde_json::{Value as Json, json};

const DESCRIPTION: &str = "My activity";

#[laravel::test(app = common::create)]
async fn it_can_log_an_activity(_app: Application) -> laravel::Result<()> {
    activity().log(DESCRIPTION).await?;

    assert_eq!(last_activity().await?.unwrap().description, DESCRIPTION);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_returns_a_new_activity_for_each_log(_app: Application) -> laravel::Result<()> {
    let first = activity().log(DESCRIPTION).await?.unwrap();
    let second = activity().log(DESCRIPTION).await?.unwrap();

    assert_ne!(first.id, second.id);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_log_multiple_consecutive_activities(_app: Application) -> laravel::Result<()> {
    activity().log(DESCRIPTION).await?;
    activity()
        .caused_by_anonymous()
        .event("created")
        .log(DESCRIPTION)
        .await?;

    let last = last_activity().await?.unwrap();
    assert_eq!(last.description, DESCRIPTION);
    assert_eq!(last.event.as_deref(), Some("created"));
    assert_eq!(last.causer_id, None);
    assert_eq!(last.causer_type, None);
    Ok(())
}

fn disabled() -> Application {
    common::configure()
        .with_envs([("ACTIVITYLOG_ENABLED", "false")])
        .create()
}

#[laravel::test(app = disabled)]
async fn it_will_not_log_an_activity_when_the_log_is_not_enabled(_app: Application) -> laravel::Result<()> {
    activity().log(DESCRIPTION).await?;

    assert!(last_activity().await?.is_none());
    Ok(())
}

fn without_default_log_name() -> Application {
    common::configure()
        .with_config(|config, _| config.section_mut::<ActivitylogConfig>().default_log_name = None)
        .create()
}

#[laravel::test(app = without_default_log_name)]
async fn it_will_log_activity_with_a_null_log_name(_app: Application) -> laravel::Result<()> {
    activity().log(DESCRIPTION).await?;

    assert_eq!(last_activity().await?.unwrap().log_name, None);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_will_log_to_the_default_log_by_default(_app: Application) -> laravel::Result<()> {
    activity().log(DESCRIPTION).await?;

    assert_eq!(last_activity().await?.unwrap().log_name.as_deref(), Some("default"));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_log_an_activity_to_a_specific_log(_app: Application) -> laravel::Result<()> {
    activity_in("secondLog").log(DESCRIPTION).await?;
    assert_eq!(last_activity().await?.unwrap().log_name.as_deref(), Some("secondLog"));

    activity().use_log("secondLog").log(DESCRIPTION).await?;
    assert_eq!(last_activity().await?.unwrap().log_name.as_deref(), Some("secondLog"));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_log_an_activity_with_a_subject(_app: Application) -> laravel::Result<()> {
    seed().await?;
    let subject = first_article().await?;

    activity().performed_on(&subject).log(DESCRIPTION).await?;

    let activity = Activity::query().first_or_fail().await?;
    assert_eq!(activity.subject_type.as_deref(), Some("article"));
    assert_eq!(activity.subject::<Article>().await?.unwrap().id, subject.id);
    assert!(activity.subject::<User>().await?.is_none());
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_log_an_activity_with_a_causer(_app: Application) -> laravel::Result<()> {
    seed().await?;
    let user = first_user().await?;

    activity().caused_by(&user).log(DESCRIPTION).await?;

    let activity = Activity::query().first_or_fail().await?;
    assert_eq!(activity.causer::<User>().await?.unwrap().id, user.id);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_log_an_activity_with_a_causer_other_than_user_model(_app: Application) -> laravel::Result<()> {
    seed().await?;
    let article = first_article().await?;

    activity().caused_by(&article).log(DESCRIPTION).await?;

    let activity = Activity::query().first_or_fail().await?;
    assert_eq!(activity.causer::<Article>().await?.unwrap().id, article.id);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_log_an_activity_with_a_causer_set_from_other_context(_app: Application) -> laravel::Result<()> {
    seed().await?;
    let causer = first_article().await?;
    CauserResolver::current().set_causer(Some(&causer));

    activity().log(DESCRIPTION).await?;

    let activity = Activity::query().first_or_fail().await?;
    assert_eq!(activity.causer::<Article>().await?.unwrap().id, causer.id);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_log_activity_with_properties(_app: Application) -> laravel::Result<()> {
    activity()
        .with_properties(json!({ "property": { "subProperty": "value" } }))
        .log(DESCRIPTION)
        .await?;

    let activity = Activity::query().first_or_fail().await?;
    assert_eq!(activity.get_property("property.subProperty", Json::Null), "value");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_log_activity_with_null_properties(_app: Application) -> laravel::Result<()> {
    activity()
        .with_properties(json!({ "property": null }))
        .log(DESCRIPTION)
        .await?;

    let activity = Activity::query().first_or_fail().await?;
    assert_eq!(activity.get_property("property", json!("missing")), Json::Null);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_log_activity_with_a_single_property(_app: Application) -> laravel::Result<()> {
    activity().with_property("key", "value").log(DESCRIPTION).await?;

    let activity = Activity::query().first_or_fail().await?;
    assert_eq!(activity.get_property("key", Json::Null), "value");
    assert_eq!(
        activity.get_property("non_existant", json!("default value")),
        "default value"
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_stores_empty_properties_and_changes_as_an_empty_list(_app: Application) -> laravel::Result<()> {
    activity().log(DESCRIPTION).await?;

    let activity = Activity::query().first_or_fail().await?;
    assert_eq!(activity.properties, Some(json!([])));
    assert_eq!(activity.attribute_changes, Some(json!([])));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_translate_a_given_causer_id_to_an_object(_app: Application) -> laravel::Result<()> {
    seed().await?;
    let user_id = first_user().await?.id;

    activity().caused_by_id(user_id).log(DESCRIPTION).await?;

    let activity = Activity::query().first_or_fail().await?;
    assert_eq!(activity.causer::<User>().await?.unwrap().id, user_id);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_will_fail_if_it_cannot_translate_a_causer_id(_app: Application) -> laravel::Result<()> {
    let error = activity().caused_by_id(999).log(DESCRIPTION).await.unwrap_err();

    assert_eq!(
        error.downcast_ref::<CouldNotLogActivity>(),
        Some(&CouldNotLogActivity::could_not_determine_user(999))
    );
    Ok(())
}

fn with_log_route() -> Application {
    common::configure()
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get("/log", async || -> laravel::Result<String> {
                    let activity = activity().log("hello poetsvrouwman").await?.unwrap();
                    Ok(activity.causer_id.map(|id| id.to_string()).unwrap_or_default())
                });
                route.get("/anonymous", async || -> laravel::Result<String> {
                    let activity = activity().by_anonymous().log("hello").await?.unwrap();
                    Ok(format!("{:?}", activity.causer_id))
                });
            });
        })
        .create()
}

#[laravel::test(app = with_log_route)]
async fn it_will_use_the_logged_in_user_as_the_causer_by_default(app: Application) -> laravel::Result<()> {
    seed().await?;
    let user = first_user().await?;

    app.get("/log")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_see(&user.id.to_string());

    let activity = last_activity().await?.unwrap();
    assert_eq!(activity.causer_type.as_deref(), Some("user"));
    assert_eq!(activity.causer_id, Some(user.id));
    Ok(())
}

#[laravel::test(app = with_log_route)]
async fn it_logs_without_a_causer_for_guests(app: Application) -> laravel::Result<()> {
    app.get("/log").await.assert_ok();

    assert_eq!(last_activity().await?.unwrap().causer_id, None);
    Ok(())
}

#[laravel::test(app = with_log_route)]
async fn it_overrides_the_logged_in_user_when_an_anonymous_causer_is_specified(
    app: Application,
) -> laravel::Result<()> {
    seed().await?;
    let user = first_user().await?;

    app.get("/anonymous")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_see("None");

    let activity = last_activity().await?.unwrap();
    assert_eq!(activity.causer_id, None);
    assert_eq!(activity.causer_type, None);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_resolves_the_default_causer_when_the_activity_is_logged(_app: Application) -> laravel::Result<()> {
    seed().await?;
    let mut logger = activity();

    CauserResolver::current().set_causer(Some(&first_user().await?));

    let activity = logger.log("hello").await?.unwrap();
    assert_eq!(activity.causer_id, Some(first_user().await?.id));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_preserves_an_explicitly_resolved_anonymous_causer(_app: Application) -> laravel::Result<()> {
    seed().await?;
    let default_causer = first_user().await?;
    let second = User::query().order_by(User::id.desc()).first_or_fail().await?;
    let second_id = second.id;

    CauserResolver::current().resolve_using(move |input| {
        let default_causer = laravel_activitylog::ModelRef::of(&default_causer);
        async move {
            let anonymous = matches!(
                &input,
                Some(laravel_activitylog::CauserInput::Model(model)) if model.key()? == Some(second_id)
            );
            Ok(if anonymous { None } else { Some(default_causer) })
        }
    });

    activity().caused_by(&second).log("anonymous").await?;

    let activity = last_activity().await?.unwrap();
    assert_eq!(activity.causer_id, None);
    assert_eq!(activity.causer_type, None);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_resolves_a_fresh_default_causer_when_reusing_a_logger(_app: Application) -> laravel::Result<()> {
    seed().await?;
    let mut logger = activity().caused_by_anonymous();

    CauserResolver::current().set_causer(Some(&first_user().await?));
    assert_eq!(logger.log("anonymous").await?.unwrap().causer_id, None);

    let second = User::query().order_by(User::id.desc()).first_or_fail().await?;
    CauserResolver::current().set_causer(Some(&second));
    assert_eq!(logger.log("authenticated").await?.unwrap().causer_id, Some(second.id));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_preserves_a_causer_associated_through_tap(_app: Application) -> laravel::Result<()> {
    seed().await?;
    let first = first_user().await?;
    let second = User::query().order_by(User::id.desc()).first_or_fail().await?;
    CauserResolver::current().set_causer(Some(&first));

    let associated = second.clone();
    activity()
        .tap(move |activity, _| activity.associate_causer(&associated))
        .log("explicit causer")
        .await?;

    assert_eq!(last_activity().await?.unwrap().causer_id, Some(second.id));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_makes_the_default_causer_available_to_tap_and_preserves_its_changes(
    _app: Application,
) -> laravel::Result<()> {
    seed().await?;
    CauserResolver::current().set_causer(Some(&first_user().await?));

    activity()
        .tap(|activity, _| {
            let name = activity.causer.as_ref().and_then(|causer| causer.get("name"));
            activity.properties = json!({ "causer_name": name });
            activity.causer = None;
        })
        .log("anonymous after tap")
        .await?;

    let last = last_activity().await?.unwrap();
    assert_eq!(last.get_property("causer_name", Json::Null), "name 1");
    assert_eq!(last.causer_id, None);
    assert_eq!(last.causer_type, None);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_makes_the_default_causer_available_to_placeholders_and_before_logging(
    _app: Application,
) -> laravel::Result<()> {
    seed().await?;
    let mut logger = activity();

    Activity::before_logging(|activity: &mut PendingActivity| {
        let name = activity.causer.as_ref().and_then(|causer| causer.get("name"));
        activity.properties = json!({ "causer_name": name });
    })
    .await?;

    let second = User::query().order_by(User::id.desc()).first_or_fail().await?;
    CauserResolver::current().set_causer(Some(&second));

    logger.log("Logged by :causer.name").await?;

    let last = last_activity().await?.unwrap();
    assert_eq!(last.description, "Logged by name 0");
    assert_eq!(last.get_property("causer_name", Json::Null), "name 0");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_log_activity_using_an_anonymous_causer(_app: Application) -> laravel::Result<()> {
    seed().await?;

    let activity = activity()
        .caused_by(&first_user().await?)
        .caused_by_anonymous()
        .log("hello poetsvrouwman")
        .await?
        .unwrap();

    assert_eq!(activity.causer_id, None);
    assert_eq!(last_activity().await?.unwrap().causer_type, None);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_replace_the_placeholders(_app: Application) -> laravel::Result<()> {
    let article = create!(Article { name: "article name" }).await?;
    let user = create!(Article { name: "user name" }).await?;

    activity()
        .performed_on(&article)
        .caused_by(&user)
        .with_properties(json!({ "key": "value", "key2": { "subkey": "subvalue" } }))
        .log(
            "Subject name is :subject.name, causer name is :causer.name and property key is :properties.key and sub key \
             :properties.key2.subkey",
        )
        .await?;

    assert_eq!(
        last_activity().await?.unwrap().description,
        "Subject name is article name, causer name is user name and property key is value and sub key subvalue"
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_will_not_replace_non_placeholders(_app: Application) -> laravel::Result<()> {
    let description = "hello: :hello";

    activity().log(description).await?;

    assert_eq!(last_activity().await?.unwrap().description, description);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_keeps_unknown_placeholders_and_trailing_dots(_app: Application) -> laravel::Result<()> {
    let article = create!(Article { name: "article name" }).await?;

    activity()
        .performed_on(&article)
        .log("Named :subject.name. Missing :subject.missing and :causer.name.")
        .await?;

    assert_eq!(
        last_activity().await?.unwrap().description,
        "Named article name. Missing :subject.missing and :causer.name."
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_log_an_activity_with_event(_app: Application) -> laravel::Result<()> {
    let article = create!(Article { name: "article name" }).await?;

    activity()
        .performed_on(&article)
        .event("create")
        .log("test event")
        .await?;

    assert_eq!(last_activity().await?.unwrap().event.as_deref(), Some("create"));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_will_not_log_an_activity_when_the_log_is_manually_disabled(_app: Application) -> laravel::Result<()> {
    let _ = activity().disable_logging();

    activity().log(DESCRIPTION).await?;

    assert!(last_activity().await?.is_none());
    Ok(())
}

#[laravel::test(app = disabled)]
async fn it_will_log_an_activity_when_the_log_is_manually_enabled(_app: Application) -> laravel::Result<()> {
    let _ = activity().enable_logging();

    activity().log(DESCRIPTION).await?;

    assert_eq!(last_activity().await?.unwrap().description, DESCRIPTION);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_accepts_null_for_caused_by(_app: Application) -> laravel::Result<()> {
    activity().caused_by_option(None::<&User>).log("nothing").await?;

    assert_eq!(last_activity().await?.unwrap().causer_id, None);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_log_activity_when_attributes_are_changed_with_tap(_app: Application) -> laravel::Result<()> {
    let yesterday = laravel::now().checked_sub(1.day()).unwrap().timestamp();

    activity()
        .tap(move |activity, _| {
            activity.properties = json!({ "property": { "subProperty": "value" } });
            activity.created_at = Some(yesterday);
        })
        .log(DESCRIPTION)
        .await?;

    let activity = Activity::query().first_or_fail().await?;
    assert_eq!(activity.get_property("property.subProperty", Json::Null), "value");
    assert_eq!(activity.created_at.unwrap().as_second(), yesterday.as_second());
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_will_tap_a_subject(_app: Application) -> laravel::Result<()> {
    common::options(common::Options {
        tap_description: true,
        ..Default::default()
    });
    let article = laravel::model::without_events(async { create!(Article { name: "a" }).await }).await?;

    activity().on(&article).log(DESCRIPTION).await?;

    assert_eq!(
        Activity::query().first_or_fail().await?.description,
        "my custom description for "
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_will_log_a_custom_created_at_date_time(_app: Application) -> laravel::Result<()> {
    let date_time = laravel::now().checked_sub(10.days()).unwrap().timestamp();

    activity().created_at(date_time).log("created").await?;

    let activity = Activity::query().first_or_fail().await?;
    assert_eq!(activity.created_at.unwrap().as_second(), date_time.as_second());
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_will_disable_logs_for_a_callback(_app: Application) -> laravel::Result<()> {
    let result = activity()
        .without_logging(async {
            activity().log("created").await?;
            Ok::<_, laravel::Error>("hello")
        })
        .await?;

    assert!(last_activity().await?.is_none());
    assert_eq!(result, "hello");

    activity().log("outer").await?;
    assert_eq!(last_activity().await?.unwrap().description, "outer");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_keeps_logging_disabled_after_a_callback_when_already_disabled(_app: Application) -> laravel::Result<()> {
    let logger = activity().disable_logging();

    let failed = logger
        .without_logging(async {
            activity().log("created").await?;
            Err::<(), _>(laravel::Error::msg("OH NO"))
        })
        .await;
    assert!(failed.is_err());

    activity().log("outer").await?;
    assert!(last_activity().await?.is_none());
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_restores_logging_after_a_failing_callback(_app: Application) -> laravel::Result<()> {
    let failed = activity()
        .without_logging(async { Err::<(), _>(laravel::Error::msg("OH NO")) })
        .await;
    assert!(failed.is_err());

    activity().log("outer").await?;
    assert_eq!(last_activity().await?.unwrap().description, "outer");
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    Published,
}

#[laravel::test(app = common::create)]
async fn it_logs_enums_in_properties_by_their_serialized_value(_app: Application) -> laravel::Result<()> {
    activity()
        .with_properties(json!({ "int_backed_enum": 0 }))
        .with_property("string_backed_enum", Status::Published)
        .log(DESCRIPTION)
        .await?;

    let last = last_activity().await?.unwrap();
    assert_eq!(last.get_property("int_backed_enum", Json::Null), 0);
    assert_eq!(last.get_property("string_backed_enum", Json::Null), "published");
    Ok(())
}

struct NotSerializable;

impl Serialize for NotSerializable {
    fn serialize<S: serde::Serializer>(&self, _: S) -> Result<S::Ok, S::Error> {
        Err(serde::ser::Error::custom("this value can't be encoded"))
    }
}

#[laravel::test(app = common::create)]
async fn it_fails_for_properties_that_cannot_be_encoded(_app: Application) -> laravel::Result<()> {
    let error = activity()
        .with_property("non_backed_enum", NotSerializable)
        .log(DESCRIPTION)
        .await
        .unwrap_err();

    assert!(error.to_string().contains("can't be encoded"));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_modify_an_activity_using_before_logging(_app: Application) -> laravel::Result<()> {
    Activity::before_logging(|activity| activity.description = Some("modified by beforeLogging".to_owned())).await?;

    activity().log("original description").await?;

    assert_eq!(last_activity().await?.unwrap().description, "modified by beforeLogging");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_register_multiple_before_logging_callbacks(_app: Application) -> laravel::Result<()> {
    Activity::before_logging(|activity| activity.put_property("first", json!(true))).await?;
    Activity::before_logging(|activity| activity.put_property("second", json!(true))).await?;

    activity().log("test").await?;

    let last = last_activity().await?.unwrap();
    assert_eq!(last.get_property("first", Json::Null), true);
    assert_eq!(last.get_property("second", Json::Null), true);
    Ok(())
}

fn with_provider_callback() -> Application {
    common::configure_with(
        common::provider().before_logging(|activity| activity.put_property("from_provider", json!(true))),
    )
    .create()
}

#[laravel::test(app = with_provider_callback)]
async fn it_runs_before_logging_callbacks_registered_on_the_provider(_app: Application) -> laravel::Result<()> {
    activity().log("test").await?;

    assert_eq!(
        last_activity()
            .await?
            .unwrap()
            .get_property("from_provider", Json::Null),
        true
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_runs_before_logging_callbacks_for_model_event_activities(_app: Application) -> laravel::Result<()> {
    Activity::before_logging(|activity| activity.put_property("hook_ran", json!(true))).await?;

    create!(Article { name: "test" }).await?;

    assert_eq!(
        last_activity().await?.unwrap().get_property("hook_ran", Json::Null),
        true
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_clear_before_logging_callbacks(_app: Application) -> laravel::Result<()> {
    Activity::before_logging(|activity| activity.description = Some("changed".to_owned())).await?;
    Activity::clear_before_logging_callbacks().await?;

    activity().log("original").await?;

    assert_eq!(last_activity().await?.unwrap().description, "original");
    Ok(())
}

struct LogName;

impl laravel_activitylog::IntoLogName for LogName {
    fn into_log_name(self) -> Option<String> {
        Some("published".to_owned())
    }
}

#[laravel::test(app = common::create)]
async fn it_can_use_an_enum_as_log_name_and_query_by_it(_app: Application) -> laravel::Result<()> {
    activity_in(LogName).log("Published").await?;
    activity_in("draft").log("Draft").await?;
    activity_in("other-log").log("Other").await?;

    let published = Activity::query().filter(Activity::in_log([LogName])).get().await?;
    assert_eq!(published.len(), 1);
    assert_eq!(published[0].description, "Published");

    assert_eq!(
        Activity::query()
            .filter(Activity::in_log(["published", "draft"]))
            .count()
            .await?,
        2
    );
    assert_eq!(
        Activity::query()
            .filter(Activity::in_log(["published", "other-log"]))
            .count()
            .await?,
        2
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_supports_when_and_unless(_app: Application) -> laravel::Result<()> {
    activity()
        .when(true, |logger| logger.with_property("when", true))
        .unless(true, |logger| logger.with_property("unless", true))
        .log("conditional")
        .await?;

    let last = last_activity().await?.unwrap();
    assert_eq!(last.get_property("when", Json::Null), true);
    assert_eq!(last.get_property("unless", Json::Null), Json::Null);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_logger_can_be_built_with_new(_app: Application) -> laravel::Result<()> {
    ActivityLogger::new().log("built").await?;

    assert_eq!(last_activity().await?.unwrap().description, "built");
    Ok(())
}
