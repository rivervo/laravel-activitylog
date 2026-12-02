//! A port of the PHP package's `tests/Commands/CleanActivitylogCommandTest.php`.

mod common;

use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, ToSpan};
use laravel_activitylog::{Activity, ActivitylogConfig};

fn create_app() -> Application {
    common::configure()
        .with_config(|config, _| config.section_mut::<ActivitylogConfig>().clean_after_days = 31)
        .create()
}

fn with_invalid_days() -> Application {
    common::configure()
        .with_config(|config, _| config.section_mut::<ActivitylogConfig>().clean_after_days = 0)
        .create()
}

async fn seed_activities(app: &Application, log_name: Option<&str>) -> laravel::Result<()> {
    app.travel_to("2016-01-01T00:00:00Z".parse::<Timestamp>().unwrap());

    for index in 1..=60 {
        let created_at = laravel::now().checked_sub(index.days()).unwrap().timestamp();
        create!(Activity {
            description: format!("item {index}"),
            log_name: log_name.map(str::to_owned),
            created_at: created_at,
        })
        .await?;
    }

    Ok(())
}

#[laravel::test(app = create_app)]
async fn it_can_clean_the_activity_log(app: Application) -> laravel::Result<()> {
    seed_activities(&app, None).await?;
    assert_eq!(Activity::query().count().await?, 60);

    app.command("activitylog:clean")
        .await
        .assert_successful()
        .assert_error_output_contains("Deleted 29 record(s) from the activity log.");

    assert_eq!(Activity::query().count().await?, 31);

    let cut_off_date = laravel::now().checked_sub(31.days()).unwrap().timestamp();
    assert_eq!(
        Activity::query()
            .filter(Activity::created_at.lt(cut_off_date))
            .count()
            .await?,
        0
    );
    Ok(())
}

#[laravel::test(app = create_app)]
async fn it_can_accept_days_as_option_to_override_config_setting(app: Application) -> laravel::Result<()> {
    seed_activities(&app, None).await?;

    app.command("activitylog:clean --days=7").await.assert_successful();

    assert_eq!(Activity::query().count().await?, 7);
    Ok(())
}

#[laravel::test(app = with_invalid_days)]
async fn it_does_not_clean_the_activity_log_when_days_config_value_is_invalid(app: Application) -> laravel::Result<()> {
    seed_activities(&app, None).await?;

    app.command("activitylog:clean")
        .await
        .assert_exit_code(1)
        .assert_error_output_contains("The days option must be a positive integer.");

    assert_eq!(Activity::query().count().await?, 60);
    Ok(())
}

#[laravel::test(app = create_app)]
async fn it_can_clean_only_a_specific_log(app: Application) -> laravel::Result<()> {
    seed_activities(&app, Some("my-log")).await?;
    seed_activities(&app, Some("other-log")).await?;
    assert_eq!(Activity::query().count().await?, 120);

    app.command("activitylog:clean my-log").await.assert_successful();

    assert_eq!(
        Activity::query().filter(Activity::in_log(["my-log"])).count().await?,
        31
    );
    assert_eq!(
        Activity::query()
            .filter(Activity::in_log(["other-log"]))
            .count()
            .await?,
        60
    );
    Ok(())
}

#[laravel::test(app = create_app)]
async fn it_does_not_clean_the_activity_log_when_days_option_value_is_invalid(app: Application) -> laravel::Result<()> {
    seed_activities(&app, None).await?;

    for days in ["false", "abc", "7.5", "", "0", "-1", "007"] {
        app.command_args(["activitylog:clean".to_owned(), format!("--days={days}")])
            .await
            .assert_exit_code(1);
    }

    assert_eq!(Activity::query().count().await?, 60);
    Ok(())
}
