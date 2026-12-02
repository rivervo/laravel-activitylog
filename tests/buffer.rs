//! A port of the PHP package's `tests/Support/ActivityBufferTest.php`.

mod common;

use common::{Article, User, activity_count, last_activity};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use laravel_activitylog::{Activity, ActivityBuffer, activity};
use serde_json::{Value as Json, json};

fn buffered() -> Application {
    common::configure()
        .with_envs([("ACTIVITYLOG_BUFFER_ENABLED", "true")])
        .create()
}

async fn buffer() -> laravel::Result<laravel::container::Inject<ActivityBuffer>> {
    laravel::resolve::<ActivityBuffer>().await
}

#[laravel::test(app = buffered)]
async fn it_buffers_activities_instead_of_saving_them_immediately(_app: Application) -> laravel::Result<()> {
    let logged = activity().log("buffered").await?;

    assert!(logged.is_none());
    assert_eq!(activity_count().await?, 0);
    assert!(buffer().await?.has_pending());
    assert_eq!(buffer().await?.count(), 1);
    Ok(())
}

#[laravel::test(app = buffered)]
async fn it_flushes_buffered_activities_to_the_database(_app: Application) -> laravel::Result<()> {
    activity().log("first").await?;
    activity().log("second").await?;
    activity().log("third").await?;

    buffer().await?.flush().await?;

    assert_eq!(activity_count().await?, 3);
    assert!(!buffer().await?.has_pending());
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_saves_activities_immediately_when_buffer_is_disabled(_app: Application) -> laravel::Result<()> {
    activity().log("immediate").await?;

    assert_eq!(activity_count().await?, 1);
    assert!(!buffer().await?.has_pending());
    Ok(())
}

#[laravel::test(app = buffered)]
async fn it_flushes_with_correct_values(_app: Application) -> laravel::Result<()> {
    let user = create!(User { name: "user" }).quietly().await?;
    let article = create!(Article { name: "article" }).quietly().await?;

    activity()
        .performed_on(&article)
        .caused_by(&user)
        .use_log("custom-log")
        .event("created")
        .with_properties(json!({ "key": "value" }))
        .with_changes(json!({ "attributes": { "name": "new" }, "old": { "name": "old" } }))
        .log("Subject :subject.name")
        .await?;

    buffer().await?.flush().await?;

    let activity = last_activity().await?.unwrap();
    assert_eq!(activity.description, "Subject article");
    assert_eq!(activity.log_name.as_deref(), Some("custom-log"));
    assert_eq!(activity.event.as_deref(), Some("created"));
    assert_eq!(activity.subject_type.as_deref(), Some("article"));
    assert_eq!(activity.subject_id, Some(article.id));
    assert_eq!(activity.causer_type.as_deref(), Some("user"));
    assert_eq!(activity.causer_id, Some(user.id));
    assert_eq!(activity.get_property("key", Json::Null), "value");
    assert_eq!(
        activity.attribute_changes,
        Some(json!({ "attributes": { "name": "new" }, "old": { "name": "old" } }))
    );
    assert!(activity.created_at.is_some());
    assert!(activity.updated_at.is_some());
    Ok(())
}

#[laravel::test(app = buffered)]
async fn it_preserves_a_custom_created_at_timestamp(_app: Application) -> laravel::Result<()> {
    let date_time = laravel::now().checked_sub(5.days()).unwrap().timestamp();

    activity().created_at(date_time).log("old").await?;
    buffer().await?.flush().await?;

    let activity = last_activity().await?.unwrap();
    assert_eq!(activity.created_at.unwrap().as_second(), date_time.as_second());
    Ok(())
}

#[laravel::test(app = buffered)]
async fn it_is_a_no_op_when_flushing_an_empty_buffer(_app: Application) -> laravel::Result<()> {
    buffer().await?.flush().await?;
    buffer().await?.flush().await?;

    assert_eq!(activity_count().await?, 0);
    Ok(())
}

#[laravel::test(app = buffered)]
async fn it_buffers_model_event_activities(_app: Application) -> laravel::Result<()> {
    create!(Article { name: "buffered" }).await?;

    assert_eq!(activity_count().await?, 0);
    buffer().await?.flush().await?;

    assert_eq!(Activity::query().first_or_fail().await?.description, "created");
    Ok(())
}

fn buffered_with_route() -> Application {
    common::configure()
        .with_envs([("ACTIVITYLOG_BUFFER_ENABLED", "true")])
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get("/log", async || -> laravel::Result<String> {
                    activity().log("in a request").await?;
                    Ok(laravel::resolve::<ActivityBuffer>().await?.count().to_string())
                });
            });
        })
        .create()
}

#[laravel::test(app = buffered_with_route)]
async fn it_flushes_the_buffer_when_the_request_ends(app: Application) -> laravel::Result<()> {
    app.get("/log").await.assert_ok().assert_see("1");

    assert_eq!(activity_count().await?, 1);
    assert!(!buffer().await?.has_pending());
    Ok(())
}

#[laravel::test(app = buffered)]
async fn the_shutdown_tick_flushes_the_buffer(app: Application) -> laravel::Result<()> {
    activity().log("pending").await?;

    app.tick("activitylog-flush-buffer").await?;

    assert_eq!(activity_count().await?, 1);
    Ok(())
}
