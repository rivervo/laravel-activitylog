//! A port of the PHP package's `tests/Support/CauserResolverTest.php`.

mod common;

use common::{Article, User, first_article, first_user, seed};
use laravel::testing::prelude::*;
use laravel_activitylog::{Activity, CauserInput, CauserResolver, CouldNotLogActivity, ModelRef, activity};

async fn second_user() -> laravel::Result<User> {
    User::query().order_by(User::id.desc()).first_or_fail().await
}

fn with_resolve_route() -> Application {
    common::configure()
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get("/resolve", async || -> laravel::Result<String> {
                    let causer = CauserResolver::current().resolve(None).await?.unwrap();
                    Ok(format!("{}:{}", causer.morph_type(), causer.key()?.unwrap()))
                });
            });
        })
        .create()
}

#[laravel::test(app = with_resolve_route)]
async fn it_can_resolve_current_logged_in_user(app: Application) -> laravel::Result<()> {
    seed().await?;
    let user = first_user().await?;

    app.get("/resolve")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_see(&format!("user:{}", user.id));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_will_fail_if_it_cannot_resolve_user_by_id(_app: Application) -> laravel::Result<()> {
    let error = CauserResolver::current()
        .resolve(Some(CauserInput::Id(9999.into())))
        .await
        .unwrap_err();

    assert!(error.downcast_ref::<CouldNotLogActivity>().is_some());
    assert_eq!(error.to_string(), "Could not determine a user with identifier `9999`.");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_resolve_user_from_passed_id(_app: Application) -> laravel::Result<()> {
    seed().await?;
    let id = first_user().await?.id;

    let causer = CauserResolver::current()
        .resolve(Some(CauserInput::Id(id.into())))
        .await?
        .unwrap();
    assert!(causer.is::<User>());
    assert_eq!(causer.key()?, Some(id));

    let causer = CauserResolver::current()
        .resolve(Some(CauserInput::Id(id.to_string().into())))
        .await?
        .unwrap();
    assert_eq!(causer.downcast::<User>().unwrap().id, id);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_will_resolve_the_provided_override_callback(_app: Application) -> laravel::Result<()> {
    seed().await?;
    let article = first_article().await?;
    let expected = article.id;

    CauserResolver::current().resolve_using(move |_| {
        let article = ModelRef::of(&article);
        async move { Ok(Some(article)) }
    });

    let causer = CauserResolver::current().resolve(None).await?.unwrap();
    assert!(causer.is::<Article>());
    assert_eq!(causer.key()?, Some(expected));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_will_resolve_any_model(_app: Application) -> laravel::Result<()> {
    seed().await?;
    let article = first_article().await?;

    let causer = CauserResolver::current()
        .resolve(Some(CauserInput::Model(ModelRef::of(&article))))
        .await?
        .unwrap();

    assert!(causer.is::<Article>());
    assert_eq!(causer.key()?, Some(article.id));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_scope_a_causer_using_with_causer(_app: Application) -> laravel::Result<()> {
    seed().await?;
    let user = first_user().await?;
    let resolver = CauserResolver::current();

    let result = resolver
        .with_causer(Some(&user), resolver.resolve(None))
        .await?
        .unwrap();

    assert_eq!(result.downcast::<User>().unwrap().id, user.id);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_restores_the_previous_causer_after_with_causer(_app: Application) -> laravel::Result<()> {
    seed().await?;
    let (first, second) = (first_user().await?, second_user().await?);
    let resolver = CauserResolver::current();
    resolver.set_causer(Some(&first));

    let inner = resolver
        .with_causer(Some(&second), resolver.resolve(None))
        .await?
        .unwrap();
    assert_eq!(inner.key()?, Some(second.id));

    let outer = resolver.resolve(None).await?.unwrap();
    assert_eq!(outer.key()?, Some(first.id));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_restores_the_previous_causer_even_when_the_future_fails(_app: Application) -> laravel::Result<()> {
    seed().await?;
    let (first, second) = (first_user().await?, second_user().await?);
    let resolver = CauserResolver::current();
    resolver.set_causer(Some(&first));

    let result = resolver
        .with_causer(Some(&second), async { Err::<(), _>(laravel::Error::msg("test")) })
        .await;
    assert!(result.is_err());

    assert_eq!(resolver.resolve(None).await?.unwrap().key()?, Some(first.id));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn set_causer_takes_priority_over_resolve_using(_app: Application) -> laravel::Result<()> {
    seed().await?;
    let user = first_user().await?;
    let article = first_article().await?;
    let resolver = CauserResolver::current();

    resolver.resolve_using(move |_| {
        let article = ModelRef::of(&article);
        async move { Ok(Some(article)) }
    });
    resolver.set_causer(Some(&user));

    let causer = resolver.resolve(None).await?.unwrap();
    assert!(causer.is::<User>());
    assert_eq!(causer.key()?, Some(user.id));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_set_a_default_causer_via_the_facade(_app: Application) -> laravel::Result<()> {
    seed().await?;
    let user = first_user().await?;

    Activity::default_causer(Some(&user));
    activity().log("test with default causer").await?;

    let activity = common::last_activity().await?.unwrap();
    assert_eq!(activity.causer::<User>().await?.unwrap().id, user.id);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_scope_a_default_causer_via_the_facade(_app: Application) -> laravel::Result<()> {
    seed().await?;
    let (first, second) = (first_user().await?, second_user().await?);

    Activity::default_causer(Some(&first));
    Activity::default_causer_for(Some(&second), async { activity().log("inner").await }).await?;
    activity().log("outer").await?;

    let activities = Activity::query().order_by(Activity::id.asc()).get().await?;
    assert_eq!(activities[0].causer_id, Some(second.id));
    assert_eq!(activities[1].causer_id, Some(first.id));
    Ok(())
}
