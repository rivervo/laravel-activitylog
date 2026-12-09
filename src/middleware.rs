//! The middleware that gives the activity log the request's user and flushes the buffer when the
//! request ends.

use std::sync::{Arc, PoisonError};

use futures_util::future::BoxFuture;
use http::request::Parts;
use laravel::auth::{Auth, Authenticatable};
use laravel::axum::extract::FromRequestParts;
use laravel::http::{Middleware, Next, Request, Response};
use laravel::model::Model;
use serde::Serialize;

use crate::buffer::ActivityBuffer;
use crate::model_ref::ModelRef;
use crate::state::{DefaultCauser, state};

/// Finds the default causer of a request.
pub(crate) type RememberUser = fn(&mut Parts) -> BoxFuture<'_, laravel::Result<DefaultCauser>>;

/// The default causer of a request: its logged-in `U`, loaded when an activity first needs it.
pub(crate) fn remember_user<U>(parts: &mut Parts) -> BoxFuture<'_, laravel::Result<DefaultCauser>>
where
    U: Authenticatable + Model + Serialize,
{
    Box::pin(async move {
        let auth = Auth::<U>::from_request_parts(parts, &()).await?;
        let causer: DefaultCauser = Arc::new(move || {
            let auth = auth.clone();
            Box::pin(async move { Ok(auth.user().await?.as_ref().map(ModelRef::of)) })
        });

        Ok(causer)
    })
}

/// Lets the activity log resolve the request's logged-in user as the default causer, and flushes
/// buffered activities after the request, as the PHP package's `terminating` callback does.
#[derive(Clone, Copy)]
pub struct ActivitylogMiddleware {
    pub(crate) remember_user: Option<RememberUser>,
    pub(crate) flush_buffer: bool,
}

impl Middleware for ActivitylogMiddleware {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        let request = match self.remember_user {
            Some(remember_user) => {
                let (mut parts, body) = request.into_http().into_parts();

                if let Ok(causer) = remember_user(&mut parts).await {
                    *state().default_causer.lock().unwrap_or_else(PoisonError::into_inner) = Some(causer);
                }

                Request::from_http(http::Request::from_parts(parts, body))
            }
            None => request,
        };

        let response = next.run(request).await;

        if self.flush_buffer {
            flush_buffer().await;
        }

        Ok(response)
    }
}

/// Flushes the buffer, reporting a failure instead of returning it.
pub(crate) async fn flush_buffer() {
    let flushed = async { laravel::resolve::<ActivityBuffer>().await?.flush().await };

    if let Err(error) = flushed.await {
        laravel::report(error);
    }
}
