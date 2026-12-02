//! What the activity log keeps for one request, job, or command: the `scoped` services
//! `ActivityLogStatus` and `CauserResolver` of the PHP package.

use std::any::TypeId;
use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use laravel::model::Model;
use serde::Serialize;

use crate::error::CouldNotLogActivity;
use crate::model_ref::ModelRef;
use crate::registry::Registry;

/// A callback that resolves causers instead of the default resolution, set with
/// [`CauserResolver::resolve_using`].
pub type ResolveCauser =
    Arc<dyn Fn(Option<CauserInput>) -> BoxFuture<'static, laravel::Result<Option<ModelRef>>> + Send + Sync>;

/// Loads the logged-in user of the current request.
pub(crate) type DefaultCauser = Arc<dyn Fn() -> BoxFuture<'static, laravel::Result<Option<ModelRef>>> + Send + Sync>;

#[derive(Default)]
pub(crate) struct ContextState {
    enabled: Mutex<Option<bool>>,
    causer_override: Mutex<Option<ModelRef>>,
    resolver_override: Mutex<Option<ResolveCauser>>,
    pub(crate) default_causer: Mutex<Option<DefaultCauser>>,
    disabled_records: Mutex<HashSet<(TypeId, String)>>,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The activity log's state in the current request, job, or command.
///
/// # Panics
///
/// Panics outside the application, as `laravel::once` does.
pub(crate) fn state() -> Arc<ContextState> {
    laravel::once(|| async { Arc::new(ContextState::default()) })
        .now_or_never()
        .expect("the activity log's state is created without waiting")
}

/// Whether activities are logged in the current request, job, or command:
/// `Spatie\Activitylog\Support\ActivityLogStatus`.
///
/// It starts from the `enabled` setting of [`ActivitylogConfig`](crate::ActivitylogConfig).
#[derive(Clone)]
pub struct ActivityLogStatus(Arc<ContextState>);

impl ActivityLogStatus {
    /// The status of the current request, job, or command.
    ///
    /// # Panics
    ///
    /// Panics outside the application.
    pub fn current() -> Self {
        Self(state())
    }

    /// Log activities again.
    pub fn enable(&self) -> bool {
        *lock(&self.0.enabled) = Some(true);
        true
    }

    /// Stop logging activities.
    pub fn disable(&self) -> bool {
        *lock(&self.0.enabled) = Some(false);
        false
    }

    /// Whether logging is disabled.
    pub fn disabled(&self) -> bool {
        let mut enabled = lock(&self.0.enabled);
        !*enabled.get_or_insert_with(|| crate::config::current().enabled)
    }
}

/// The causer of an activity as `causedBy` receives it: a model, an ID, or nothing.
#[derive(Debug, Clone)]
pub enum CauserInput {
    /// A model.
    Model(ModelRef),
    /// The ID of a user, which the user type the provider names loads.
    Id(CauserId),
}

/// The ID of a causer: `int|string` in the PHP package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CauserId {
    /// An integer ID.
    Int(i64),
    /// A string ID.
    String(String),
}

impl std::fmt::Display for CauserId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Int(id) => write!(formatter, "{id}"),
            Self::String(id) => formatter.write_str(id),
        }
    }
}

macro_rules! int_ids {
    ($($type:ty),*) => { $(
        impl From<$type> for CauserId {
            fn from(id: $type) -> Self {
                Self::Int(i64::from(id))
            }
        }
    )* };
}

int_ids!(i64, i32, i16, u32, u16);

impl From<&str> for CauserId {
    fn from(id: &str) -> Self {
        Self::String(id.to_owned())
    }
}

impl From<String> for CauserId {
    fn from(id: String) -> Self {
        Self::String(id)
    }
}

/// Resolves the causer of activities: `Spatie\Activitylog\Support\CauserResolver`.
///
/// Without an override, the causer of an activity is the logged-in user of the current request,
/// when the provider names the user type with
/// [`user`](crate::ActivitylogServiceProvider::user).
#[derive(Clone)]
pub struct CauserResolver(Arc<ContextState>);

impl CauserResolver {
    /// The resolver of the current request, job, or command.
    ///
    /// # Panics
    ///
    /// Panics outside the application.
    pub fn current() -> Self {
        Self(state())
    }

    /// Resolves the causer for `subject`: the model itself, the user with the ID, or the
    /// logged-in user for `None`.
    ///
    /// # Errors
    ///
    /// Fails with [`CouldNotLogActivity`] when no user has the ID, and when loading the user fails.
    pub async fn resolve(&self, subject: Option<CauserInput>) -> laravel::Result<Option<ModelRef>> {
        if let Some(causer) = lock(&self.0.causer_override).clone() {
            return Ok(Some(causer));
        }

        let resolver = lock(&self.0.resolver_override).clone();
        if let Some(resolver) = resolver {
            return resolver(subject).await;
        }

        self.get_causer(subject).await
    }

    async fn get_causer(&self, subject: Option<CauserInput>) -> laravel::Result<Option<ModelRef>> {
        match subject {
            Some(CauserInput::Model(model)) => Ok(Some(model)),
            None => self.default_causer().await,
            Some(CauserInput::Id(id)) => resolve_using_id(id).await.map(Some),
        }
    }

    async fn default_causer(&self) -> laravel::Result<Option<ModelRef>> {
        let default = lock(&self.0.default_causer).clone();
        match default {
            Some(default) => default().await,
            None => Ok(None),
        }
    }

    /// Override the resolver using a callback, which receives what `caused_by` received, or
    /// `None` for the default causer.
    pub fn resolve_using<F, Fut>(&self, callback: F) -> &Self
    where
        F: Fn(Option<CauserInput>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = laravel::Result<Option<ModelRef>>> + Send + 'static,
    {
        *lock(&self.0.resolver_override) = Some(Arc::new(move |input| Box::pin(callback(input))));
        self
    }

    /// Override the default causer. `None` removes the override.
    pub fn set_causer<M: Model + Serialize>(&self, causer: Option<&M>) -> &Self {
        self.set_causer_ref(causer.map(ModelRef::of))
    }

    /// Override the default causer with a model of any type. `None` removes the override.
    pub fn set_causer_ref(&self, causer: Option<ModelRef>) -> &Self {
        *lock(&self.0.causer_override) = causer;
        self
    }

    /// Run `future` with a specific causer, then restore the previous causer, even when the
    /// future fails.
    pub async fn with_causer<M, F>(&self, causer: Option<&M>, future: F) -> F::Output
    where
        M: Model + Serialize,
        F: Future,
    {
        self.with_causer_ref(causer.map(ModelRef::of), future).await
    }

    /// [`with_causer`](Self::with_causer) for a model of any type.
    pub async fn with_causer_ref<F: Future>(&self, causer: Option<ModelRef>, future: F) -> F::Output {
        let previous = std::mem::replace(&mut *lock(&self.0.causer_override), causer);
        let _restore = Restore {
            state: &self.0,
            previous: Some(previous),
        };

        future.await
    }
}

/// Restores the previous causer override when dropped, as the PHP package's `finally` does.
struct Restore<'a> {
    state: &'a ContextState,
    previous: Option<Option<ModelRef>>,
}

impl Drop for Restore<'_> {
    fn drop(&mut self) {
        if let Some(previous) = self.previous.take() {
            *lock(&self.state.causer_override) = previous;
        }
    }
}

/// Loads the user with `id`, as the PHP package asks the auth guard's user provider.
async fn resolve_using_id(id: CauserId) -> laravel::Result<ModelRef> {
    let registry = laravel::resolve::<Registry>().await?;
    let Some(find) = registry.find_user else {
        return Err(CouldNotLogActivity::could_not_determine_user(&id).into());
    };

    match find(id.clone()).await? {
        Some(user) => Ok(user),
        None => Err(CouldNotLogActivity::could_not_determine_user(&id).into()),
    }
}

/// Marks the record of `type_id` with `key` as not logging its model events, or as logging them
/// again: the `enableLoggingModelsEvents` property of the PHP package.
pub(crate) fn set_record_logging(type_id: TypeId, key: String, enabled: bool) {
    let state = state();
    let mut disabled = lock(&state.disabled_records);
    if enabled {
        disabled.remove(&(type_id, key));
    } else {
        disabled.insert((type_id, key));
    }
}

pub(crate) fn record_logging_disabled(type_id: TypeId, key: &str) -> bool {
    lock(&state().disabled_records).contains(&(type_id, key.to_owned()))
}
