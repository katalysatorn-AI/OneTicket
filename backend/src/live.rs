//! Live updates. Browsers keep `GET /api/events` open (server-sent events)
//! and get a `tickets` event whenever tickets may have changed, and a
//! `presence` event naming a ticket whenever who is viewing or writing on it
//! changes; they then reload what they show through the normal API. Events
//! carry nothing else, so they can't leak anything a user couldn't already
//! fetch.
//!
//! Ticket changes are announced by a middleware on the API (any successful
//! write) and by background jobs that change tickets (health checks).
//! Presence changes are announced by `presence`.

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

use crate::{auth::CurrentUser, tickets::format_id, AppState};

#[derive(Clone, Copy)]
enum Change {
    Tickets,
    /// Who is on this ticket (database id) changed.
    Presence(i64),
    /// This user's notifications changed: sent to that user's tabs only.
    Notifications(i64),
}

#[derive(Clone)]
pub struct Live {
    tx: broadcast::Sender<Change>,
}

impl Live {
    pub fn new() -> Self {
        // A lagging listener gets one `tickets` event for whatever it missed.
        let (tx, _) = broadcast::channel(64);
        Self { tx }
    }

    /// Tell every open browser that tickets may have changed.
    pub fn tickets_changed(&self) {
        // Err only means nobody is listening.
        let _ = self.tx.send(Change::Tickets);
    }

    /// Tell a user's open tabs that their notifications changed.
    pub fn notifications_changed(&self, user: i64) {
        let _ = self.tx.send(Change::Notifications(user));
    }

    /// Tell every open browser that who is on a ticket changed.
    pub fn presence_changed(&self, ticket: i64) {
        let _ = self.tx.send(Change::Presence(ticket));
    }

    /// The events for `user`'s tab.
    fn stream(&self, user: i64) -> impl Stream<Item = Result<Event, Infallible>> {
        // Lagged receivers get a `tickets` event: they missed something (a
        // missed presence change heals at the next heartbeat, a missed
        // notification when the bell is next opened). The data must not be
        // empty: browsers silently drop events without data.
        BroadcastStream::new(self.tx.subscribe()).filter_map(move |change| {
            Some(Ok(match change {
                Ok(Change::Presence(id)) => Event::default().event("presence").data(format_id(id)),
                Ok(Change::Notifications(u)) if u == user => Event::default().event("notifications").data("changed"),
                Ok(Change::Notifications(_)) => return None,
                Ok(Change::Tickets) | Err(_) => Event::default().event("tickets").data("changed"),
            }))
        })
    }
}

/// GET /api/events: the event stream for a signed-in user.
async fn events(State(state): State<AppState>, CurrentUser(me): CurrentUser) -> Response {
    let sse = Sse::new(state.live.stream(me.id)).keep_alive(KeepAlive::new().interval(Duration::from_secs(20)));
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
const QUIET: &[&str] = &["/auth", "/preferences", "/events", "/presence", "/notifications"];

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
