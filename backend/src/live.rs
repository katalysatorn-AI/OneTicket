//! Live updates. Browsers keep `GET /api/events` open (server-sent events)
//! and get a `tickets` event whenever tickets may have changed; they then
//! reload what they show through the normal API. Events carry no data, so
//! they can't leak anything a user couldn't already fetch.
//!
//! Changes are announced by a middleware on the API (any successful write)
//! and by background jobs that change tickets (health checks).

use std::{convert::Infallible, time::Duration};

use axum::{
    extract::{Request, State},
    http::{header, HeaderValue, Method},
    middleware::Next,
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Response,
    },
    routing::get,
    Router,
};
use tokio::sync::broadcast;
use tokio_stream::{wrappers::BroadcastStream, Stream, StreamExt};

use crate::{auth::CurrentUser, AppState};

#[derive(Clone)]
pub struct Live {
    tx: broadcast::Sender<()>,
}

impl Live {
    pub fn new() -> Self {
        // Small: a lagging listener just gets one event for many changes.
        let (tx, _) = broadcast::channel(16);
        Self { tx }
    }

    /// Tell every open browser that tickets may have changed.
    pub fn tickets_changed(&self) {
        // Err only means nobody is listening.
        let _ = self.tx.send(());
    }

    fn stream(&self) -> impl Stream<Item = Result<Event, Infallible>> {
        // Lagged receivers still get an event: they missed something. The
        // data must not be empty: browsers silently drop events without data.
        BroadcastStream::new(self.tx.subscribe()).map(|_| Ok(Event::default().event("tickets").data("changed")))
    }
}

/// GET /api/events: the event stream for a signed-in user.
async fn events(State(state): State<AppState>, _u: CurrentUser) -> Response {
    let sse = Sse::new(state.live.stream()).keep_alive(KeepAlive::new().interval(Duration::from_secs(20)));
    let mut res = sse.into_response();
    // Ask reverse proxies (nginx and friends) not to buffer the stream.
    res.headers_mut().insert("x-accel-buffering", HeaderValue::from_static("no"));
    res.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    res
}

pub fn router() -> Router<AppState> {
    Router::new().route("/", get(events))
}

/// Paths (under /api) whose writes never change tickets.
const QUIET: &[&str] = &["/auth", "/preferences", "/events"];

/// Middleware for the API: after any successful write that could touch
/// tickets, announce it. Cheap and hard to forget when adding endpoints.
pub async fn announce_writes(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let write = !matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS);
    let path = req.uri().path().trim_start_matches("/api").to_string();
    let res = next.run(req).await;
    if write && res.status().is_success() && !QUIET.iter().any(|q| path.starts_with(q)) {
        state.live.tickets_changed();
    }
    res
}
