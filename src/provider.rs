//! The activity log's service provider: `ActivitylogServiceProvider`.

use std::any::TypeId;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use futures_util::future::BoxFuture;
use laravel::auth::Authenticatable;
use laravel::config::{Config, Env};
use laravel::container::{Inject, Registrar};
use laravel::event::{Dispatcher, Event};
use laravel::foundation::ServiceProvider;
use laravel::model::Model;
use laravel::queue::events::{JobFailed, JobProcessed};
use laravel::time::ToSpan;
use serde::Serialize;
use serde_json::Value as Json;

use crate::actions::{
    CleanActivityLogAction, DefaultCleanActivityLogAction, DefaultLogActivityAction, LogActivityAction,
};
use crate::buffer::ActivityBuffer;
use crate::config::ActivitylogConfig;
use crate::logs_activity::{LogsActivity, on_created, on_deleted, on_updated, subject_hook};
use crate::middleware::{ActivitylogMiddleware, RememberUser, flush_buffer, remember_user};
use crate::model_ref::ModelRef;
use crate::pending::PendingActivity;
use crate::registry::{BeforeLogging, FindUser, Registry, SubjectHook};
use crate::state::CauserId;

type Listen = fn(&mut Dispatcher);

/// Registers the activity log's configuration, migration, commands, model listeners, and
/// middleware.
///
/// ```ignore
/// use laravel_activitylog::ActivitylogServiceProvider;
///
/// use crate::models::{Article, User};
///
/// Application::configure()
///     .with_providers(|providers| {
///         providers.add(
///             ActivitylogServiceProvider::new()
///                 .user::<User>()
///                 .logs_activity::<Article>(),
///         );
///     })
/// ```
#[derive(Clone)]
pub struct ActivitylogServiceProvider {
    listeners: Vec<Listen>,
    subject_hooks: HashMap<TypeId, SubjectHook>,
    find_user: Option<FindUser>,
    remember_user: Option<RememberUser>,
    before_logging: Vec<BeforeLogging>,
    log_activity_action: Arc<dyn LogActivityAction>,
    clean_activity_log_action: Arc<dyn CleanActivityLogAction>,
    registers_migrations: bool,
}

impl Default for ActivitylogServiceProvider {
    fn default() -> Self {
        Self {
            listeners: Vec::new(),
            subject_hooks: HashMap::new(),
            find_user: None,
            remember_user: None,
            before_logging: Vec::new(),
            log_activity_action: Arc::new(DefaultLogActivityAction),
            clean_activity_log_action: Arc::new(DefaultCleanActivityLogAction),
            registers_migrations: true,
        }
    }
}

impl ActivitylogServiceProvider {
    /// Creates the provider, without models.
    pub fn new() -> Self {
        Self::default()
    }

    /// Logs the creates, updates, and deletes of `M`, which uses the `LogsActivity` trait.
    #[must_use]
    pub fn logs_activity<M: LogsActivity>(mut self) -> Self {
        self.listeners.push(listen::<M>);
        self.subject_hooks.insert(TypeId::of::<M>(), subject_hook::<M>);
        self
    }

    /// Names the application's user type: the default causer of an activity is the logged-in `U`
    /// of the current request, and `caused_by_id` loads a `U`. This is the auth guard and its
    /// user provider in the PHP package.
    #[must_use]
    pub fn user<U>(mut self) -> Self
    where
        U: Authenticatable + Model + Serialize,
    {
        self.find_user = Some(find_user::<U>);
        self.remember_user = Some(remember_user::<U>);
        self
    }

    /// Runs `callback` on every activity before it's saved: `Activity::beforeLogging($callback)`.
    #[must_use]
    pub fn before_logging(mut self, callback: impl Fn(&mut PendingActivity) + Send + Sync + 'static) -> Self {
        self.before_logging.push(Arc::new(callback));
        self
    }

    /// Logs activities with `action` instead of [`DefaultLogActivityAction`]:
    /// `activitylog.actions.log_activity`.
    #[must_use]
    pub fn log_activity_action(mut self, action: impl LogActivityAction) -> Self {
        self.log_activity_action = Arc::new(action);
        self
    }

    /// Cleans the log with `action` instead of [`DefaultCleanActivityLogAction`]:
    /// `activitylog.actions.clean_log`.
    #[must_use]
    pub fn clean_activity_log_action(mut self, action: impl CleanActivityLogAction) -> Self {
        self.clean_activity_log_action = Arc::new(action);
        self
    }

    /// Doesn't register the activity log's migration, for an application that runs its own copy
    /// from `activitylog:publish`.
    #[must_use]
    pub fn ignore_migrations(mut self) -> Self {
        self.registers_migrations = false;
        self
    }
}

fn listen<M: LogsActivity>(events: &mut Dispatcher) {
    events
        .listen_at_dispatch(on_created::<M>)
        .listen_at_dispatch(on_updated::<M>)
        .listen_at_dispatch(on_deleted::<M>);
}

fn find_user<U: Model + Serialize>(id: CauserId) -> BoxFuture<'static, laravel::Result<Option<ModelRef>>> {
    Box::pin(async move {
        let key = match &id {
            CauserId::Int(id) => serde_json::from_value::<U::Key>(Json::from(*id)).ok(),
            CauserId::String(id) => serde_json::from_value::<U::Key>(Json::from(id.as_str()))
                .ok()
                .or_else(|| {
                    id.parse::<i64>()
                        .ok()
                        .and_then(|id| serde_json::from_value::<U::Key>(Json::from(id)).ok())
                }),
        };

        let Some(key) = key else {
            return Ok(None);
        };

        Ok(laravel::model::__query::<U>()
            .find(key)
            .await?
            .as_ref()
            .map(ModelRef::of))
    })
}

async fn flush_buffered(buffer: Inject<ActivityBuffer>) -> laravel::Result<()> {
    buffer.flush().await
}

laravel::db::migrations!(fn migrations = "database/migrations");

impl ServiceProvider for ActivitylogServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        app.instance(Registry {
            find_user: self.find_user,
            subject_hooks: self.subject_hooks.clone(),
            before_logging: Mutex::new(self.before_logging.clone()),
            log_activity_action: Arc::clone(&self.log_activity_action),
            clean_activity_log_action: Arc::clone(&self.clean_activity_log_action),
        });
        app.instance(ActivityBuffer::default());

        if self.registers_migrations {
            app.migrations().add(migrations());
        }

        app.discover(env!("CARGO_CRATE_NAME"));

        for listen in &self.listeners {
            listen(app.events());
        }

        let buffer_enabled = app.config().section::<ActivitylogConfig>().buffer_enabled;
        let middleware = ActivitylogMiddleware {
            remember_user: self.remember_user,
            flush_buffer: buffer_enabled,
        };

        if middleware.remember_user.is_some() || buffer_enabled {
            app.middleware().web(|web| {
                web.append(middleware);
            });
            app.middleware().api(|api| {
                api.append(middleware);
            });
        }

        if buffer_enabled {
            app.events()
                .listen(async |_: Event<JobProcessed>| flush_buffer().await)
                .listen(async |_: Event<JobFailed>| flush_buffer().await);

            app.ticks()
                .every(1.hour(), flush_buffered)
                .name("activitylog-flush-buffer")
                .run_on_shutdown();
        }
    }
}
