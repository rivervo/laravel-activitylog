//! A port of the PHP package's `tests/Models/ActivityModelTest.php` and
//! `tests/Traits/CausesActivityTest.php`.

mod common;

use common::{Article, User, first_article, first_user, seed};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel_activitylog::{Activity, ActivityEvent, CausesActivity, activity, activity_in};

async fn log_names() -> laravel::Result<()> {
    for index in 1..=5 {
        activity_in("first-log").log(&format!("item {index}")).await?;
    }
    for index in 1..=5 {
        activity_in("second-log").log(&format!("item {index}")).await?;
    }
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_provides_a_scope_to_get_activities_from_a_specific_log(_app: Application) -> laravel::Result<()> {
    log_names().await?;

    let activities = Activity::query().filter(Activity::in_log(["first-log"])).get().await?;

    assert_eq!(activities.len(), 5);
    assert!(
        activities
            .iter()
            .all(|activity| activity.log_name.as_deref() == Some("first-log"))
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_provides_a_scope_to_get_log_items_from_multiple_logs(_app: Application) -> laravel::Result<()> {
    log_names().await?;
    activity_in("third-log").log("third").await?;

    let count = Activity::query()
        .filter(Activity::in_log(["first-log", "second-log"]))
        .count()
        .await?;

    assert_eq!(count, 10);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_provides_a_scope_to_get_log_items_for_a_specific_causer(_app: Application) -> laravel::Result<()> {
    seed().await?;
    let causer = first_user().await?;
    let other = User::query().order_by(User::id.desc()).first_or_fail().await?;

    activity().caused_by(&causer).log("Foo").await?;
    activity().caused_by(&other).log("Bar").await?;

    let activities = Activity::query().filter(Activity::caused_by(&causer)).get().await?;
    assert_eq!(activities.len(), 1);
    assert_eq!(activities[0].causer_id, Some(causer.id));
    assert_eq!(activities[0].causer_type.as_deref(), Some("user"));
    assert_eq!(activities[0].description, "Foo");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_provides_a_scope_to_get_log_items_for_a_specific_event(_app: Application) -> laravel::Result<()> {
    activity().event("create").log("Foo").await?;
    activity().event(ActivityEvent::Created).log("Bar").await?;

    let activities = Activity::query().filter(Activity::for_event("create")).get().await?;
    assert_eq!(activities.len(), 1);
    assert_eq!(activities[0].description, "Foo");

    assert_eq!(
        Activity::query()
            .filter(Activity::for_event(ActivityEvent::Created))
            .count()
            .await?,
        1
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_provides_a_scope_to_get_log_items_for_a_specific_subject(_app: Application) -> laravel::Result<()> {
    seed().await?;
    let subject = first_article().await?;
    let other = Article::query().order_by(Article::id.desc()).first_or_fail().await?;

    activity().performed_on(&subject).log("Foo").await?;
    activity().performed_on(&other).log("Bar").await?;

    let activities = Activity::query().filter(Activity::for_subject(&subject)).get().await?;
    assert_eq!(activities.len(), 1);
    assert_eq!(activities[0].subject_id, Some(subject.id));
    assert_eq!(activities[0].subject_type.as_deref(), Some("article"));
    assert_eq!(activities[0].description, "Foo");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_get_all_activity_for_the_causer(_app: Application) -> laravel::Result<()> {
    let causer = create!(User { name: "name" }).quietly().await?;

    activity().caused_by(&causer).log("perform activity").await?;
    activity().caused_by(&causer).log("perform another activity").await?;

    assert_eq!(causer.activities_as_causer().count().await?, 2);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn activities_can_be_created_directly(_app: Application) -> laravel::Result<()> {
    let activity = create!(Activity {
        description: "direct",
        log_name: "default"
    })
    .await?;

    assert_eq!(activity.subject_type, None);
    assert!(!activity.subject_is::<Article>());
    assert_eq!(activity.properties_map().len(), 0);
    Ok(())
}
