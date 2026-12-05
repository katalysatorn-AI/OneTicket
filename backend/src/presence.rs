//! Who is looking at a ticket right now. Each open ticket page reports
//! `viewing` or `writing` (with the field) every few seconds and `gone` when
//! it closes; the others on the page see "Blair is writing a note".
//!
//! Kept in memory only: it is about the last few seconds, and after a restart
//! the pages report in again within one heartbeat. Entries that stop
//! reporting expire. A change is announced as a `presence` event naming the
//! ticket, and pages then fetch the list.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::get,
    Json, Router,
};
use serde::{Deserialize, Serialize};

use crate::{auth::CurrentUser, error::AppResult, notes::ticket_id, users::User, AppState};

/// Pages report every 15 s; an entry missing two reports is dropped.
pub const EXPIRES_AFTER: Duration = Duration::from_secs(40);

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Activity {
    Viewing,
    Writing,
    Gone,
}

/// The part of the ticket someone is writing in.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Field {
    /// The short or long description.
    Description,
    /// A new note.
    Note,
}

struct Entry {
    name: String,
    activity: Activity,
    field: Option<Field>,
    seen: Instant,
}

/// One person on a ticket. Several tabs of theirs count once: writing beats
/// viewing.
#[derive(Serialize, Clone, PartialEq, Eq, Debug)]
pub struct Viewer {
    pub user_id: i64,
    pub name: String,
    pub activity: Activity,
    pub field: Option<Field>,
}

/// (user id, tab id) -> entry, for one ticket.
type Entries = HashMap<(i64, String), Entry>;

/// Ticket id -> its entries.
#[derive(Clone, Default)]
pub struct Presence {
    tickets: Arc<Mutex<HashMap<i64, Entries>>>,
}

fn summarize(entries: &Entries) -> Vec<Viewer> {
    let mut by_user: HashMap<i64, Viewer> = HashMap::new();
    for ((user_id, _), e) in entries {
        let v = Viewer { user_id: *user_id, name: e.name.clone(), activity: e.activity, field: e.field };
        by_user
            .entry(*user_id)
            .and_modify(|cur| {
                if (v.activity, v.field) > (cur.activity, cur.field) {
                    *cur = v.clone();
                }
            })
            .or_insert(v);
    }
    let mut out: Vec<Viewer> = by_user.into_values().collect();
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.user_id.cmp(&b.user_id)));
    out
}

impl Presence {
    /// Records a report. Returns true if what others see changed.
    pub fn report(&self, ticket: i64, user: &User, tab: &str, activity: Activity, field: Option<Field>) -> bool {
        let mut tickets = self.tickets.lock().unwrap();
        let entries = tickets.entry(ticket).or_default();
        let before = summarize(entries);
        let key = (user.id, tab.to_string());
        if activity == Activity::Gone {
            entries.remove(&key);
        } else {
            let field = if activity == Activity::Writing { field } else { None };
            entries.insert(key, Entry { name: label(user), activity, field, seen: Instant::now() });
        }
        let changed = summarize(entries) != before;
        if entries.is_empty() {
            tickets.remove(&ticket);
        }
        changed
    }

    /// Everyone on a ticket.
    pub fn viewers(&self, ticket: i64) -> Vec<Viewer> {
        self.tickets.lock().unwrap().get(&ticket).map(summarize).unwrap_or_default()
    }

    /// Drops entries not reported for `EXPIRES_AFTER`. Returns the tickets
    /// whose viewers changed.
    pub fn expire(&self, now: Instant) -> Vec<i64> {
        let mut tickets = self.tickets.lock().unwrap();
        let mut changed = Vec::new();
        tickets.retain(|ticket, entries| {
            let before = entries.len();
            entries.retain(|_, e| now.duration_since(e.seen) < EXPIRES_AFTER);
            if entries.len() != before {
                changed.push(*ticket);
            }
            !entries.is_empty()
        });
        changed
    }
}

fn label(u: &User) -> String {
    u.display_name.clone().filter(|d| !d.trim().is_empty()).unwrap_or_else(|| u.username.clone())
}

/// Expires stale entries every few seconds, announcing the changes.
pub fn spawn_sweeper(state: AppState) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(5));
        loop {
            tick.tick().await;
            for ticket in state.presence.expire(Instant::now()) {
                state.live.presence_changed(ticket);
            }
        }
    });
}

/// GET /api/presence/TICK00001: the other people on the ticket.
async fn list(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
) -> AppResult<Json<Vec<Viewer>>> {
    let id = ticket_id(&state, &id).await?;
    Ok(Json(state.presence.viewers(id).into_iter().filter(|v| v.user_id != me.id).collect()))
}

#[derive(Deserialize)]
pub struct Report {
    /// Random per page load, so two tabs of one person don't cancel out.
    pub tab: String,
    pub activity: Activity,
    pub field: Option<Field>,
}

/// POST /api/presence/TICK00001: report this tab's activity on a ticket.
async fn report(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
    Json(req): Json<Report>,
) -> AppResult<StatusCode> {
    let id = ticket_id(&state, &id).await?;
    // Tab ids come from the browser; keep them small.
    let tab: String = req.tab.chars().take(64).collect();
    if state.presence.report(id, &me, &tab, req.activity, req.field) {
        state.live.presence_changed(id);
    }
    Ok(StatusCode::NO_CONTENT)
}

pub fn router() -> Router<AppState> {
    Router::new().route("/{id}", get(list).post(report))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(id: i64, name: &str) -> User {
        User {
            id,
            username: name.to_lowercase(),
            display_name: Some(name.into()),
            email: None,
            job_title: None,
            department: None,
            phone: None,
            has_password: true,
            is_admin: false,
            is_active: true,
            created_at: String::new(),
            managed_by: None,
            managed_name: false,
            managed_email: false,
            email_self_set: false,
            is_service: false,
            can_create_tokens: false,
        }
    }

    #[test]
    fn reports_merge_tabs_and_only_changes_count() {
        let p = Presence::default();
        let blair = user(1, "Blair");
        assert!(p.report(7, &blair, "a", Activity::Viewing, None));
        // A heartbeat with nothing new changes nothing.
        assert!(!p.report(7, &blair, "a", Activity::Viewing, None));
        // A second tab viewing: still one viewer, nothing visible changes.
        assert!(!p.report(7, &blair, "b", Activity::Viewing, None));
        // Writing in one tab wins over viewing in the other.
        assert!(p.report(7, &blair, "b", Activity::Writing, Some(Field::Note)));
        assert_eq!(p.viewers(7)[0].activity, Activity::Writing);
        assert_eq!(p.viewers(7)[0].field, Some(Field::Note));
        // Closing the writing tab leaves the viewing one.
        assert!(p.report(7, &blair, "b", Activity::Gone, None));
        assert_eq!(p.viewers(7).len(), 1);
        assert_eq!(p.viewers(7)[0].activity, Activity::Viewing);
        assert!(p.report(7, &blair, "a", Activity::Gone, None));
        assert!(p.viewers(7).is_empty());
        assert!(p.tickets.lock().unwrap().is_empty());
    }

    #[test]
    fn viewing_never_carries_a_field_and_stale_entries_expire() {
        let p = Presence::default();
        p.report(3, &user(1, "Blair"), "a", Activity::Viewing, Some(Field::Note));
        p.report(3, &user(2, "Ann"), "x", Activity::Viewing, None);
        let v = p.viewers(3);
        assert_eq!(v.iter().map(|v| v.name.as_str()).collect::<Vec<_>>(), ["Ann", "Blair"]);
        assert!(v.iter().all(|v| v.field.is_none()));
        assert!(p.expire(Instant::now()).is_empty());
        assert_eq!(p.expire(Instant::now() + EXPIRES_AFTER), vec![3]);
        assert!(p.viewers(3).is_empty());
    }
}
