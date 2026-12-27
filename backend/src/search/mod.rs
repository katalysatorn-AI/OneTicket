//! Global search: one fuzzy search over tickets, notes, contacts, users and,
//! for admins, groups, health checks and settings pages. See `query` for the
//! syntax (inline `key:value` filters) and `fuzzy` for how words match.
//!
//! Everything a search could match is loaded and scored in memory. That is
//! simple and fast for the size of database OneTicket is meant for (tens of
//! thousands of tickets and notes); past that this would want SQLite FTS.

mod fuzzy;
mod query;

use std::collections::{BTreeMap, HashMap, HashSet};

use axum::{
    extract::{Query as QueryParams, State},
    routing::get,
    Json, Router,
};
use serde::{Deserialize, Serialize};

use crate::{auth::CurrentUser, error::AppResult, tickets::format_id, users::User, AppState};
use query::{Is, Key, Kind, Value};

/// A ticket_notes row: id, ticket_id, body, is_public, author_id,
/// author_label, created_at.
type NoteRow = (i64, i64, String, bool, Option<i64>, Option<String>, String);

#[derive(Deserialize)]
pub struct Params {
    #[serde(default)]
    q: String,
    limit: Option<usize>,
    #[serde(default)]
    offset: usize,
}

#[derive(Serialize)]
pub struct Hit {
    pub kind: Kind,
    /// Unique within its kind: "TICK00001", or a number.
    pub id: String,
    pub title: String,
    /// Short context: a ticket's assignee, a note's author and date, ...
    pub subtitle: Option<String>,
    /// Where in a long text the words matched.
    pub snippet: Option<String>,
    /// The ticket status, for tickets and notes.
    pub status: Option<String>,
    /// Where to go in the app.
    pub url: String,
    pub score: u32,
}

#[derive(Serialize)]
pub struct FilterView {
    pub key: Key,
    pub value: String,
    pub negate: bool,
}

#[derive(Serialize)]
pub struct Results {
    pub hits: Vec<Hit>,
    /// How many matched in all (hits is one page of them).
    pub total: usize,
    /// Matches per kind, before the page is cut.
    pub counts: BTreeMap<Kind, usize>,
    /// The filters understood, so the page can show them.
    pub filters: Vec<FilterView>,
    pub warnings: Vec<String>,
}

/// One thing that might be found.
struct Candidate {
    kind: Kind,
    id: String,
    title: String,
    subtitle: Option<String>,
    status: Option<String>,
    url: String,
    created_at: Option<String>,
    /// For ordering equal scores: newest first.
    sort_time: String,
    /// Searchable text, lowercase, with its weight and how it may match.
    fields: Vec<(String, u32, Field)>,
    /// The original long text, for the snippet.
    long_text: Option<String>,
    /// A ticket number; searching for it exactly is the best match there is.
    ticket_number: Option<i64>,
    /// A CI number, likewise ("273" finds CI00273).
    ci_number: Option<i64>,
    /// Ticket context, for ticket filters (a note's is its ticket's).
    ticket: Option<TicketCtx>,
    /// Who wrote it (ticket creator, note author).
    author_id: Option<i64>,
    is_public: Option<bool>,
}

#[derive(Clone)]
struct TicketCtx {
    parent_id: Option<i64>,
    status: String,
    priority: i64,
    assignee_id: Option<i64>,
    assignment_group_id: Option<i64>,
    contact_ids: Vec<i64>,
    ci_ids: Vec<i64>,
    /// The SLA state (sla.rs): on_track, due_soon, overdue, met, missed.
    sla: Option<String>,
}

/// How loosely a field may match.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Field {
    /// An identifier like TICK00001: only the whole thing or its start, since
    /// ids a typo apart are different things.
    Id,
    /// Names and titles: everything, including letters-in-order.
    Short,
    /// Descriptions and note bodies: no letters-in-order, which would match
    /// almost anything in long text.
    Long,
}

/// A filter with names looked up: the ids a user or contact filter means.
enum Resolved {
    Plain(query::Filter),
    /// assigned/by/contact/group: any of these ids; `none` allowed for
    /// assigned and group.
    Ids {
        key: Key,
        ids: HashSet<i64>,
        none: bool,
        negate: bool,
        raw: String,
    },
}

const DONE: [&str; 2] = ["resolved", "closed"];

impl Resolved {
    fn negate(&self) -> bool {
        match self {
            Resolved::Plain(f) => f.negate,
            Resolved::Ids { negate, .. } => *negate,
        }
    }

    fn key(&self) -> Key {
        match self {
            Resolved::Plain(f) => f.key,
            Resolved::Ids { key, .. } => *key,
        }
    }

    /// Whether this filter can say anything about this kind of thing. A
    /// search with a filter that can't is a search for the kinds it can.
    fn applies_to(&self, kind: Kind) -> bool {
        let ticketish = matches!(kind, Kind::Ticket | Kind::Note);
        match self.key() {
            Key::Type => true,
            Key::Status
            | Key::Priority
            | Key::Assigned
            | Key::Contact
            | Key::Group
            | Key::Parent
            | Key::By
            | Key::Ci
            | Key::CiKind => {
                ticketish
            }
            Key::Is => match self {
                Resolved::Plain(f) => f.values.iter().all(|v| match v {
                    Value::Is(Is::Public | Is::Internal) => kind == Kind::Note,
                    _ => ticketish,
                }),
                _ => ticketish,
            },
            Key::After | Key::Before => kind != Kind::Page,
        }
    }

    fn matches(&self, c: &Candidate, me: i64) -> bool {
        let hit = match self {
            Resolved::Ids { key, ids, none, .. } => {
                // A ticket can have several contacts: any of them matches.
                let found: Vec<i64> = match key {
                    Key::Assigned => c.ticket.as_ref().and_then(|t| t.assignee_id).into_iter().collect(),
                    Key::Contact => c.ticket.as_ref().map(|t| t.contact_ids.clone()).unwrap_or_default(),
                    // ci: and cikind: both resolve to CI ids.
                    Key::Ci | Key::CiKind => c.ticket.as_ref().map(|t| t.ci_ids.clone()).unwrap_or_default(),
                    Key::Group => c.ticket.as_ref().and_then(|t| t.assignment_group_id).into_iter().collect(),
                    _ => c.author_id.into_iter().collect(),
                };
                if found.is_empty() {
                    *none
                } else {
                    found.iter().any(|id| ids.contains(id))
                }
            }
            Resolved::Plain(f) => f.values.iter().any(|v| value_matches(v, c, me)),
        };
        hit != self.negate()
    }
}

fn value_matches(v: &Value, c: &Candidate, me: i64) -> bool {
    let t = c.ticket.as_ref();
    match v {
        Value::Kind(k) => c.kind == *k,
        Value::Status(s) => t.is_some_and(|t| t.status == *s),
        Value::Priority(p) => t.is_some_and(|t| t.priority == *p),
        Value::Is(Is::Open) => t.is_some_and(|t| !DONE.contains(&t.status.as_str())),
        Value::Is(Is::Done) => t.is_some_and(|t| DONE.contains(&t.status.as_str())),
        Value::Is(Is::Unassigned) => t.is_some_and(|t| t.assignee_id.is_none()),
        Value::Is(Is::Mine) => t.is_some_and(|t| t.assignee_id == Some(me)),
        Value::Is(Is::Public) => c.is_public == Some(true),
        Value::Is(Is::Internal) => c.is_public == Some(false),
        Value::Is(Is::Overdue) => t.is_some_and(|t| t.sla.as_deref() == Some("overdue")),
        Value::Is(Is::DueSoon) => t.is_some_and(|t| matches!(t.sla.as_deref(), Some("due_soon" | "overdue"))),
        // Children of the ticket, and for notes, notes on its children.
        Value::Ticket(p) => t.is_some_and(|t| t.parent_id == Some(*p)),
        Value::NoParent => t.is_some_and(|t| t.parent_id.is_none()),
        Value::Time(_) | Value::Name(_) => unreachable!("handled by the filter"),
    }
}

fn time_matches(f: &query::Filter, c: &Candidate) -> bool {
    let Some(at) = c.created_at.as_deref() else { return false };
    let hit = f.values.iter().any(|v| match v {
        Value::Time(t) if f.key == Key::After => at >= t.as_str(),
        Value::Time(t) => at < t.as_str(),
        _ => false,
    });
    hit != f.negate
}

/// Whether `name` (lowercase) picks out a person or contact with these names.
fn name_matches(name: &str, texts: &[&str]) -> bool {
    texts.iter().any(|t| {
        let t = t.to_lowercase();
        t.contains(name) || fuzzy::score(&t, name, false).is_some_and(|s| s >= 25)
    })
}

fn user_label(u: &User) -> String {
    u.display_name.clone().filter(|d| !d.is_empty()).unwrap_or_else(|| u.username.clone())
}

/// About `len` characters of `text` around the first place a term appears,
/// on one line.
fn snippet(text: &str, terms: &[&query::Term]) -> String {
    const LEN: usize = 140;
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let chars: Vec<char> = flat.chars().collect();
    let lower: Vec<char> = flat.to_lowercase().chars().collect();
    // Lowercasing can change the number of characters (rare); then just
    // show the start.
    let at = if lower.len() == chars.len() {
        let hay: String = lower.iter().collect();
        terms.iter().filter_map(|t| hay.find(&t.text).map(|b| hay[..b].chars().count())).min().unwrap_or(0)
    } else {
        0
    };
    let start = at.saturating_sub(40);
    let end = (start + LEN).min(chars.len());
    let mut out: String = chars[start..end].iter().collect();
    if start > 0 {
        out.insert(0, '…');
    }
    if end < chars.len() {
        out.push('…');
    }
    out
}

/// How well the words match, or None if they don't all match (or an
/// excluded word appears).
fn score(c: &Candidate, terms: &[query::Term]) -> Option<u32> {
    let mut total = 0;
    for term in terms {
        if term.negate {
            if c.fields.iter().any(|(text, _, _)| text.contains(&term.text)) {
                return None;
            }
            continue;
        }
        if !term.phrase && c.ticket_number.is_some() && crate::tickets::parse_id(&term.text) == c.ticket_number {
            total += 1000;
            continue;
        }
        if !term.phrase && c.ci_number.is_some() && crate::cis::parse_id(&term.text) == c.ci_number {
            total += 1000;
            continue;
        }
        let best = c
            .fields
            .iter()
            .filter_map(|(text, weight, field)| {
                let s = match field {
                    Field::Id => (text.starts_with(&term.text)).then_some(if *text == term.text { 100 } else { 90 }),
                    _ if term.phrase => fuzzy::score_exact(text, &term.text),
                    Field::Short => fuzzy::score(text, &term.text, true),
                    Field::Long => fuzzy::score(text, &term.text, false),
                };
                s.map(|s| s * weight)
            })
            .max()?;
        total += best;
    }
    Some(total)
}

const PAGES: &[(&str, &str, &str, bool)] = &[
    ("Tickets", "/tickets", "list all tickets", false),
    ("Contacts", "/contacts", "callers affected users people", false),
    ("Configuration Items", "/cis", "configuration items assets servers services applications", false),
    ("My profile", "/settings/profile", "settings account name email password", false),
    ("Preferences", "/settings/preferences", "settings theme dark light", false),
    ("Users", "/settings/users", "settings accounts people", true),
    ("Groups", "/settings/groups", "settings permissions admin", true),
    ("OIDC providers", "/settings/oidc", "settings sso single sign-on login pocketid", true),
    ("Email (SMTP)", "/settings/email", "settings mail server", true),
    ("Public note email", "/settings/note-email", "settings greeting signature", true),
    ("Personalisation", "/settings/personalisation", "settings title name branding environment", true),
    ("Ticket settings", "/settings/tickets", "settings close closed resolved days auto default group", true),
    ("Recurring tickets", "/settings/recurring-tickets", "settings schedule repeat template monthly weekly", true),
    ("Configuration Item settings", "/settings/ci-kinds", "settings configuration items kinds asset types", true),
    ("Health checks", "/settings/health-checks", "settings monitors uptime urls webhooks pangolin", true),
];

async fn load(
    state: &AppState,
    kinds: &HashSet<Kind>,
    me: &User,
    users: &HashMap<i64, User>,
) -> AppResult<Vec<Candidate>> {
    let mut out = Vec::new();
    let low = |s: &str| s.to_lowercase();
    let name_of = |id: Option<i64>| id.and_then(|id| users.get(&id)).map(user_label);

    let need_tickets = kinds.contains(&Kind::Ticket) || kinds.contains(&Kind::Note);
    let mut tickets: HashMap<i64, (TicketCtx, String)> = HashMap::new();
    let contacts: Vec<(i64, String, Option<String>, String, String)> =
        sqlx::query_as("SELECT id, name, email, created_at, updated_at FROM contacts").fetch_all(&state.db).await?;
    let contact_names: HashMap<i64, &str> = contacts.iter().map(|c| (c.0, c.1.as_str())).collect();
    type CiRow = (i64, String, Option<String>, String, String, String, String);
    let cis: Vec<CiRow> = sqlx::query_as(
        "SELECT c.id, c.name, k.name, c.status, c.description, c.created_at, c.updated_at
         FROM cis c LEFT JOIN ci_kinds k ON k.id = c.kind_id",
    )
    .fetch_all(&state.db)
    .await?;
    let ci_names: HashMap<i64, &str> = cis.iter().map(|c| (c.0, c.1.as_str())).collect();

    if need_tickets {
        let mut ticket_contacts: HashMap<i64, Vec<i64>> = HashMap::new();
        let links: Vec<(i64, i64)> = sqlx::query_as(
            "SELECT ticket_id, contact_id FROM ticket_contacts ORDER BY ticket_id, position, contact_id",
        )
        .fetch_all(&state.db)
        .await?;
        for (t, c) in links {
            ticket_contacts.entry(t).or_default().push(c);
        }
        let mut ticket_cis: HashMap<i64, Vec<i64>> = HashMap::new();
        let links: Vec<(i64, i64)> =
            sqlx::query_as("SELECT ticket_id, ci_id FROM ticket_cis ORDER BY ticket_id, position, ci_id")
                .fetch_all(&state.db)
                .await?;
        for (t, c) in links {
            ticket_cis.entry(t).or_default().push(c);
        }
        type Row =
            (i64, Option<i64>, String, String, String, i64, Option<i64>, Option<i64>, Option<i64>, String, String, Option<String>);
        let rows: Vec<Row> = sqlx::query_as(concat!(
            "SELECT id, parent_id, title, description, status, priority, created_by, assignee_id, assignment_group_id,
                    created_at, updated_at, ",
            crate::sla::sla_state_sql!(),
            " FROM tickets t"
        ))
        .fetch_all(&state.db)
        .await?;
        for (
            id,
            parent_id,
            title,
            description,
            status,
            priority,
            created_by,
            assignee_id,
            assignment_group_id,
            created_at,
            updated_at,
            sla,
        ) in rows
        {
            let description = plain_text(&description);
            let contact_ids = ticket_contacts.remove(&id).unwrap_or_default();
            let contact_list: Vec<&str> = contact_ids.iter().filter_map(|c| contact_names.get(c).copied()).collect();
            let ci_ids = ticket_cis.remove(&id).unwrap_or_default();
            let ci_list: Vec<&str> = ci_ids.iter().filter_map(|c| ci_names.get(c).copied()).collect();
            let ctx =
                TicketCtx {
                parent_id,
                status: status.clone(),
                priority,
                assignee_id,
                assignment_group_id,
                contact_ids,
                ci_ids,
                sla,
            };
            tickets.insert(id, (ctx.clone(), title.clone()));
            if !kinds.contains(&Kind::Ticket) {
                continue;
            }
            let tid = format_id(id);
            let assignee = name_of(assignee_id);
            let contact = (!contact_list.is_empty()).then(|| contact_list.join(", "));
            let mut fields =
                vec![(low(&tid), 5, Field::Id), (low(&title), 3, Field::Short), (low(&description), 1, Field::Long)];
            fields.extend(assignee.iter().map(|a| (low(a), 1, Field::Short)));
            fields.extend(contact_list.iter().map(|c| (low(c), 1, Field::Short)));
            fields.extend(ci_list.iter().map(|c| (low(c), 1, Field::Short)));
            let subtitle = match (&assignee, &contact) {
                (Some(a), Some(c)) => format!("Assigned to {a} · contact {c}"),
                (Some(a), None) => format!("Assigned to {a}"),
                (None, Some(c)) => format!("Unassigned · contact {c}"),
                (None, None) => "Unassigned".into(),
            };
            out.push(Candidate {
                kind: Kind::Ticket,
                url: format!("/tickets/{tid}"),
                id: tid,
                title,
                subtitle: Some(subtitle),
                status: Some(status),
                created_at: Some(created_at),
                sort_time: updated_at,
                fields,
                long_text: Some(description),
                ticket_number: Some(id),
                ci_number: None,
                ticket: Some(ctx),
                author_id: created_by,
                is_public: None,
            });
        }
    }

    if kinds.contains(&Kind::Note) {
        let rows: Vec<NoteRow> = sqlx::query_as(
            "SELECT id, ticket_id, body, is_public, author_id, author_label, created_at FROM ticket_notes",
        )
        .fetch_all(&state.db)
        .await?;
        for (id, ticket_id, body, is_public, author_id, author_label, created_at) in rows {
            let body = plain_text(&body);
            let Some((ctx, ticket_title)) = tickets.get(&ticket_id) else { continue };
            let tid = format_id(ticket_id);
            let author = name_of(author_id).or(author_label).unwrap_or_else(|| "Deleted user".into());
            out.push(Candidate {
                kind: Kind::Note,
                id: id.to_string(),
                title: format!("{tid} · {ticket_title}"),
                subtitle: Some(format!(
                    "{} note by {author} · {}",
                    if is_public { "Public" } else { "Internal" },
                    &created_at[..10]
                )),
                status: Some(ctx.status.clone()),
                url: format!("/tickets/{tid}#note-{id}"),
                sort_time: created_at.clone(),
                created_at: Some(created_at),
                fields: vec![(low(&body), 1, Field::Long), (low(&author), 1, Field::Short)],
                long_text: Some(body),
                ticket_number: None,
                ci_number: None,
                ticket: Some(ctx.clone()),
                author_id,
                is_public: Some(is_public),
            });
        }
    }

    if kinds.contains(&Kind::Contact) {
        for (id, name, email, created_at, updated_at) in &contacts {
            let mut fields = vec![(low(name), 3, Field::Short)];
            fields.extend(email.iter().map(|e| (low(e), 2, Field::Short)));
            let filter = if name.contains(' ') { format!("contact:\"{name}\"") } else { format!("contact:{name}") };
            out.push(Candidate {
                kind: Kind::Contact,
                id: id.to_string(),
                title: name.clone(),
                subtitle: email.clone(),
                status: None,
                url: format!("/search?q={}", urlencode(&filter)),
                created_at: Some(created_at.clone()),
                sort_time: updated_at.clone(),
                fields,
                long_text: None,
                ticket_number: None,
                ci_number: None,
                ticket: None,
                author_id: None,
                is_public: None,
            });
        }
    }

    if kinds.contains(&Kind::Ci) {
        for (id, name, kind, status, description, created_at, updated_at) in &cis {
            let cid = crate::cis::format_id(*id);
            let description = plain_text(description);
            let mut fields =
                vec![(low(&cid), 5, Field::Id), (low(name), 3, Field::Short), (low(&description), 1, Field::Long)];
            fields.extend(kind.iter().map(|k| (low(k), 1, Field::Short)));
            out.push(Candidate {
                kind: Kind::Ci,
                url: format!("/cis/{cid}"),
                id: cid,
                title: name.clone(),
                subtitle: kind.clone(),
                status: Some(status.clone()),
                created_at: Some(created_at.clone()),
                sort_time: updated_at.clone(),
                fields,
                long_text: Some(description),
                ticket_number: None,
                ci_number: Some(*id),
                ticket: None,
                author_id: None,
                is_public: None,
            });
        }
    }

    if kinds.contains(&Kind::User) {
        for u in users.values() {
            let mut fields = vec![(low(&u.username), 3, Field::Short)];
            for (text, w) in [(&u.display_name, 3), (&u.email, 2), (&u.job_title, 1), (&u.department, 1)] {
                fields.extend(text.iter().map(|t| (low(t), w, Field::Short)));
            }
            let mut sub = vec![format!("@{}", u.username)];
            sub.extend(u.job_title.clone());
            if !u.is_active {
                sub.push("inactive".into());
            }
            out.push(Candidate {
                kind: Kind::User,
                id: u.id.to_string(),
                title: user_label(u),
                subtitle: Some(sub.join(" · ")),
                status: None,
                // Only admins can open a user; everyone else gets their tickets.
                url: if me.is_admin {
                    format!("/settings/users/{}", u.id)
                } else {
                    format!("/search?q={}", urlencode(&format!("assigned:{}", u.username)))
                },
                created_at: Some(u.created_at.clone()),
                sort_time: u.created_at.clone(),
                fields,
                long_text: None,
                ticket_number: None,
                ci_number: None,
                ticket: None,
                author_id: None,
                is_public: None,
            });
        }
    }

    if me.is_admin && kinds.contains(&Kind::Group) {
        let rows: Vec<(i64, String, String, String)> =
            sqlx::query_as("SELECT id, name, description, created_at FROM groups").fetch_all(&state.db).await?;
        for (id, name, description, created_at) in rows {
            out.push(Candidate {
                kind: Kind::Group,
                id: id.to_string(),
                fields: vec![(low(&name), 3, Field::Short), (low(&description), 1, Field::Short)],
                title: name,
                subtitle: Some(description).filter(|d| !d.is_empty()),
                status: None,
                url: format!("/settings/groups/{id}"),
                created_at: Some(created_at.clone()),
                sort_time: created_at,
                long_text: None,
                ticket_number: None,
                ci_number: None,
                ticket: None,
                author_id: None,
                is_public: None,
            });
        }
    }

    if me.is_admin && kinds.contains(&Kind::Monitor) {
        let rows: Vec<(i64, String, String, String, String, String)> =
            sqlx::query_as("SELECT id, name, url, state, created_at, updated_at FROM monitors")
                .fetch_all(&state.db)
                .await?;
        for (id, name, url, mstate, created_at, updated_at) in rows {
            out.push(Candidate {
                kind: Kind::Monitor,
                id: id.to_string(),
                fields: vec![(low(&name), 3, Field::Short), (low(&url), 2, Field::Short)],
                title: name,
                subtitle: Some(format!("{url} · {mstate}")),
                status: None,
                url: "/settings/health-checks".into(),
                created_at: Some(created_at),
                sort_time: updated_at,
                long_text: None,
                ticket_number: None,
                ci_number: None,
                ticket: None,
                author_id: None,
                is_public: None,
            });
        }
    }

    // Services reported by webhook checks are health checks too.
    if me.is_admin && kinds.contains(&Kind::Monitor) {
        let rows: Vec<(i64, String, String, Option<String>, String, String)> = sqlx::query_as(
            "SELECT s.id, s.name, w.name, s.last_status, s.state_changed_at, s.last_event_at
             FROM webhook_services s JOIN webhooks w ON w.id = s.webhook_id",
        )
        .fetch_all(&state.db)
        .await?;
        for (id, name, hook, status, changed_at, event_at) in rows {
            out.push(Candidate {
                kind: Kind::Monitor,
                id: format!("w{id}"),
                fields: vec![(low(&name), 3, Field::Short), (low(&hook), 1, Field::Short)],
                title: name,
                subtitle: Some(format!("via webhook {hook} · {}", status.as_deref().unwrap_or("unknown"))),
                status: None,
                url: "/settings/health-checks".into(),
                created_at: Some(changed_at),
                sort_time: event_at,
                long_text: None,
                ticket_number: None,
                ci_number: None,
                ticket: None,
                author_id: None,
                is_public: None,
            });
        }
    }

    if kinds.contains(&Kind::Page) {
        for (i, (title, url, words, admin)) in PAGES.iter().enumerate() {
            if *admin && !me.is_admin {
                continue;
            }
            out.push(Candidate {
                kind: Kind::Page,
                id: i.to_string(),
                title: title.to_string(),
                subtitle: Some("Page".into()),
                status: None,
                url: url.to_string(),
                created_at: None,
                sort_time: String::new(),
                fields: vec![(low(title), 3, Field::Short), (words.to_string(), 1, Field::Short)],
                long_text: None,
                ticket_number: None,
                ci_number: None,
                ticket: None,
                author_id: None,
                is_public: None,
            });
        }
    }
    Ok(out)
}

/// The readable text of markdown (descriptions and notes), so searches and
/// snippets see words, not `**`, link URLs or pasted-image addresses. A link
/// keeps its text and an image its alt text, unless that is just "image",
/// which the editor writes for every pasted image.
fn plain_text(markdown: &str) -> String {
    use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

    let mut out = String::with_capacity(markdown.len());
    // Alt text is collected separately so the default can be dropped.
    let mut alt: Option<String> = None;
    let opts = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    for ev in Parser::new_ext(markdown, opts) {
        match ev {
            Event::Start(Tag::Image { .. }) => alt = Some(String::new()),
            Event::End(TagEnd::Image) => {
                let text = alt.take().unwrap_or_default();
                if !text.trim().eq_ignore_ascii_case("image") {
                    out.push_str(&text);
                }
            }
            Event::Text(t) | Event::Code(t) | Event::Html(t) | Event::InlineHtml(t) => match &mut alt {
                Some(a) => a.push_str(&t),
                None => out.push_str(&t),
            },
            Event::SoftBreak | Event::HardBreak | Event::Rule => out.push('\n'),
            Event::End(
                TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::Item | TagEnd::CodeBlock | TagEnd::TableCell,
            ) => out.push('\n'),
            _ => {}
        }
    }
    out.trim().to_string()
}

fn urlencode(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

/// What filters can name: people, contacts and groups. Loaded once per
/// request, however many queries use it.
struct Lookup {
    users: Vec<User>,
    users_by_id: HashMap<i64, User>,
    contacts: Vec<(i64, String, Option<String>)>,
    groups: Vec<(i64, String)>,
    /// (id, name, kind name)
    cis: Vec<(i64, String, Option<String>)>,
}

impl Lookup {
    async fn load(state: &AppState) -> AppResult<Self> {
        let users: Vec<User> =
            sqlx::query_as(&format!("{} ORDER BY u.username", crate::users::USER_SELECT)).fetch_all(&state.db).await?;
        let users_by_id = users.iter().map(|u| (u.id, u.clone())).collect();
        let contacts = sqlx::query_as("SELECT id, name, email FROM contacts").fetch_all(&state.db).await?;
        let groups = sqlx::query_as("SELECT id, name FROM groups").fetch_all(&state.db).await?;
        let cis = sqlx::query_as("SELECT c.id, c.name, k.name FROM cis c LEFT JOIN ci_kinds k ON k.id = c.kind_id")
            .fetch_all(&state.db)
            .await?;
        Ok(Self { users, users_by_id, contacts, groups, cis })
    }
}

/// Looks up the people, contacts and groups that filters name. Names that
/// match nothing add a warning.
fn resolve(filters: Vec<query::Filter>, lk: &Lookup, me: &User, warnings: &mut Vec<String>) -> Vec<Resolved> {
    let mut resolved = Vec::new();
    for f in filters {
        if !matches!(f.key, Key::Assigned | Key::By | Key::Contact | Key::Group | Key::Ci | Key::CiKind) {
            resolved.push(Resolved::Plain(f));
            continue;
        }
        let mut ids = HashSet::new();
        let mut none = false;
        for v in &f.values {
            let Value::Name(name) = v else { continue };
            let before = ids.len();
            match (f.key, name.as_str()) {
                (Key::Assigned | Key::Group | Key::Ci, "none" | "nobody" | "unassigned") => none = true,
                (Key::Ci, _) => match crate::cis::parse_id(name).filter(|_| name.starts_with("ci")) {
                    // An ID, or an exact name, wins over names that merely contain it.
                    Some(id) => {
                        ids.insert(id);
                    }
                    None => match lk.cis.iter().find(|(_, n, _)| n.eq_ignore_ascii_case(name)) {
                        Some((id, _, _)) => {
                            ids.insert(*id);
                        }
                        None => ids.extend(
                            lk.cis.iter().filter(|(_, n, _)| name_matches(name, &[n.as_str()])).map(|(id, _, _)| *id),
                        ),
                    },
                },
                (Key::CiKind, _) => {
                    // Every CI of the kinds named (exact name, else containing it).
                    let exact =
                        lk.cis.iter().any(|(_, _, k)| k.as_deref().is_some_and(|k| k.eq_ignore_ascii_case(name)));
                    ids.extend(
                        lk.cis
                            .iter()
                            .filter(|(_, _, k)| {
                                k.as_deref().is_some_and(|k| {
                                    if exact {
                                        k.eq_ignore_ascii_case(name)
                                    } else {
                                        name_matches(name, &[k])
                                    }
                                })
                            })
                            .map(|(id, _, _)| *id),
                    );
                }
                (Key::Assigned | Key::By, "me") => {
                    ids.insert(me.id);
                }
                (Key::Assigned | Key::By, _) => {
                    // An exact username wins over names that merely contain it.
                    match lk.users.iter().find(|u| u.username.eq_ignore_ascii_case(name)) {
                        Some(u) => {
                            ids.insert(u.id);
                        }
                        None => ids.extend(
                            lk.users
                                .iter()
                                .filter(|u| {
                                    let texts =
                                        [Some(u.username.as_str()), u.display_name.as_deref(), u.email.as_deref()];
                                    name_matches(name, &texts.into_iter().flatten().collect::<Vec<_>>())
                                })
                                .map(|u| u.id),
                        ),
                    }
                }
                (Key::Group, _) => {
                    // An exact group name wins over names that merely contain it.
                    match lk.groups.iter().find(|(_, n)| n.eq_ignore_ascii_case(name)) {
                        Some((id, _)) => {
                            ids.insert(*id);
                        }
                        None => ids.extend(
                            lk.groups.iter().filter(|(_, n)| name_matches(name, &[n.as_str()])).map(|(id, _)| *id),
                        ),
                    }
                }
                _ => ids.extend(
                    lk.contacts
                        .iter()
                        .filter(|(_, n, e)| {
                            name_matches(
                                name,
                                &[Some(n.as_str()), e.as_deref()].into_iter().flatten().collect::<Vec<_>>(),
                            )
                        })
                        .map(|(id, _, _)| *id),
                ),
            }
            if ids.len() == before && !none && name != "me" {
                let what = match f.key {
                    Key::Contact => "contact",
                    Key::Group => "group",
                    Key::Ci => "Configuration Item",
                    Key::CiKind => "Configuration Item of that kind",
                    _ => "user",
                };
                warnings.push(format!("No {what} matches '{name}'"));
            }
        }
        resolved.push(Resolved::Ids { key: f.key, ids, none, negate: f.negate, raw: f.raw });
    }
    resolved
}

/// Whether a candidate passes every filter (words are scored separately).
fn passes(resolved: &[Resolved], c: &Candidate, me: i64) -> bool {
    resolved.iter().all(|f| match f {
        Resolved::Plain(pf) if matches!(pf.key, Key::After | Key::Before) => time_matches(pf, c),
        Resolved::Plain(pf) if pf.key == Key::Type => true,
        _ => f.matches(c, me),
    })
}

/// The tickets each query (search syntax, e.g. a queue's) matches for `me`:
/// ticket ids, most recently updated first, plus the query's warnings.
/// Tickets are loaded once for all the queries.
pub async fn ticket_queries(state: &AppState, me: &User, queries: &[&str]) -> AppResult<Vec<(Vec<i64>, Vec<String>)>> {
    let lk = Lookup::load(state).await?;
    let candidates = load(state, &HashSet::from([Kind::Ticket]), me, &lk.users_by_id).await?;
    let mut out = Vec::new();
    for text in queries {
        let mut q = query::parse(text);
        let resolved = resolve(std::mem::take(&mut q.filters), &lk, me, &mut q.warnings);
        // A filter that can't apply to tickets (is:public, type:note) means
        // no tickets, as it would in search.
        let for_tickets = resolved.iter().all(|f| f.applies_to(Kind::Ticket))
            && resolved.iter().all(|f| match f {
                Resolved::Plain(pf) if pf.key == Key::Type => {
                    pf.values.contains(&Value::Kind(Kind::Ticket)) != pf.negate
                }
                _ => true,
            });
        let mut hits: Vec<&Candidate> = if for_tickets {
            candidates.iter().filter(|c| passes(&resolved, c, me.id) && score(c, &q.terms).is_some()).collect()
        } else {
            Vec::new()
        };
        hits.sort_by(|a, b| b.sort_time.cmp(&a.sort_time).then(b.ticket_number.cmp(&a.ticket_number)));
        out.push((hits.iter().filter_map(|c| c.ticket_number).collect(), q.warnings));
    }
    Ok(out)
}

async fn search(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    QueryParams(p): QueryParams<Params>,
) -> AppResult<Json<Results>> {
    let limit = p.limit.unwrap_or(20).clamp(1, 100);
    let mut q = query::parse(&p.q);

    let lk = Lookup::load(&state).await?;
    let resolved = resolve(std::mem::take(&mut q.filters), &lk, &me, &mut q.warnings);

    // The kinds to search: those every filter can speak to, narrowed by type:.
    let mut kinds: HashSet<Kind> = Kind::ALL
        .into_iter()
        .filter(|k| match k {
            Kind::Group | Kind::Monitor => me.is_admin,
            _ => true,
        })
        .filter(|k| resolved.iter().all(|f| f.applies_to(*k)))
        .collect();
    for f in &resolved {
        if let Resolved::Plain(f) = f {
            if f.key == Key::Type {
                let named: HashSet<Kind> =
                    f.values.iter().filter_map(|v| if let Value::Kind(k) = v { Some(*k) } else { None }).collect();
                kinds.retain(|k| named.contains(k) != f.negate);
            }
        }
    }

    let candidates = load(&state, &kinds, &me, &lk.users_by_id).await?;
    let positive: Vec<&query::Term> = q.terms.iter().filter(|t| !t.negate).collect();
    let mut hits: Vec<(u32, Candidate)> = candidates
        .into_iter()
        .filter(|c| passes(&resolved, c, me.id))
        .filter_map(|c| score(&c, &q.terms).map(|s| (s, c)))
        .collect();
    hits.sort_by(|(sa, a), (sb, b)| sb.cmp(sa).then(a.kind.cmp(&b.kind)).then(b.sort_time.cmp(&a.sort_time)));

    let mut counts = BTreeMap::new();
    for (_, c) in &hits {
        *counts.entry(c.kind).or_insert(0) += 1;
    }
    let total = hits.len();
    let page = hits
        .into_iter()
        .skip(p.offset)
        .take(limit)
        .map(|(score, c)| {
            // Show where a long text matched, if that's where the words are.
            let in_long = !positive.is_empty()
                && c.long_text.as_deref().is_some_and(|t| {
                    let t = t.to_lowercase();
                    positive.iter().any(|w| t.contains(&w.text))
                });
            let snippet = match (&c.long_text, c.kind) {
                (Some(text), Kind::Note) => Some(snippet(text, &positive)),
                (Some(text), _) if in_long => Some(snippet(text, &positive)),
                _ => None,
            };
            Hit {
                kind: c.kind,
                id: c.id,
                title: c.title,
                subtitle: c.subtitle,
                snippet,
                status: c.status,
                url: c.url,
                score,
            }
        })
        .collect();

    let filters = resolved
        .iter()
        .map(|f| match f {
            Resolved::Plain(f) => FilterView { key: f.key, value: f.raw.clone(), negate: f.negate },
            Resolved::Ids { key, negate, raw, .. } => FilterView { key: *key, value: raw.clone(), negate: *negate },
        })
        .collect::<Vec<_>>();
    Ok(Json(Results { hits: page, total, counts, filters, warnings: q.warnings }))
}

/// Mounted at /api/search.
pub fn router() -> Router<AppState> {
    Router::new().route("/", get(search))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ticket(n: i64, title: &str, description: &str) -> Candidate {
        Candidate {
            kind: Kind::Ticket,
            id: format_id(n),
            title: title.into(),
            subtitle: None,
            status: Some("open".into()),
            url: String::new(),
            created_at: Some("2026-12-01T00:00:00Z".into()),
            sort_time: String::new(),
            fields: vec![
                (format_id(n).to_lowercase(), 5, Field::Id),
                (title.to_lowercase(), 3, Field::Short),
                (description.to_lowercase(), 1, Field::Long),
            ],
            long_text: Some(description.into()),
            ticket_number: Some(n),
            ci_number: None,
            ticket: Some(TicketCtx {
                parent_id: None,
                status: "open".into(),
                priority: 4,
                assignee_id: Some(2),
                assignment_group_id: None,
                contact_ids: vec![],
                ci_ids: vec![],
                sla: None,
            }),
            author_id: Some(1),
            is_public: None,
        }
    }

    #[test]
    fn title_beats_description_and_all_words_must_match() {
        let a = ticket(1, "Printer offline", "");
        let b = ticket(2, "Laptop", "the printer is offline");
        let q = query::parse("printer offline").terms;
        assert!(score(&a, &q).unwrap() > score(&b, &q).unwrap());
        assert!(score(&a, &query::parse("printer laptop").terms).is_none());
    }

    #[test]
    fn ticket_numbers_and_exclusions() {
        let t = ticket(42, "VPN", "");
        assert!(score(&t, &query::parse("42").terms).unwrap() >= 1000);
        assert!(score(&t, &query::parse("tick00042").terms).unwrap() >= 1000);
        assert!(score(&t, &query::parse("-vpn").terms).is_none());
        // Another ticket's id, a typo away, doesn't match.
        assert!(score(&t, &query::parse("tick00043").terms).is_none());
        // CIs by number too, bare or with their prefix.
        let ci = Candidate { kind: Kind::Ci, ticket_number: None, ci_number: Some(273), ..ticket(273, "Media server", "") };
        assert!(score(&ci, &query::parse("273").terms).unwrap() >= 1000);
        assert!(score(&ci, &query::parse("ci00273").terms).unwrap() >= 1000);
        assert!(score(&ci, &query::parse("274").terms).is_none());
    }

    #[test]
    fn filters_match_ticket_context() {
        let t = ticket(1, "x", "");
        let f = |q: &str| Resolved::Plain(query::parse(q).filters.remove(0));
        assert!(f("status:open").matches(&t, 9));
        assert!(!f("-status:open").matches(&t, 9));
        assert!(f("is:open").matches(&t, 9));
        assert!(f("is:mine").matches(&t, 2));
        assert!(!f("is:unassigned").matches(&t, 2));
        let ids = Resolved::Ids {
            key: Key::Assigned,
            ids: HashSet::from([2]),
            none: false,
            negate: false,
            raw: "blair".into(),
        };
        assert!(ids.matches(&t, 9));
    }

    #[test]
    fn markdown_is_searched_as_text() {
        let text = plain_text("## Fix\n\nRun **this** and see [the docs](https://x.example/very-long-url).\n\n![screenshot](/api/images/0123456789abcdef0123456789abcdef)\n\n- `cmd`\n\n![image](/api/images/fedcba9876543210fedcba9876543210)");
        assert_eq!(text, "Fix\nRun this and see the docs.\nscreenshot\ncmd");
    }

    #[test]
    fn snippets_centre_on_the_match() {
        let text = format!("{} needle here {}", "a ".repeat(100), "b ".repeat(100));
        let terms = query::parse("needle").terms;
        let s = snippet(&text, &terms.iter().collect::<Vec<_>>());
        assert!(s.starts_with('…') && s.ends_with('…'));
        assert!(s.contains("needle here"));
    }
}
