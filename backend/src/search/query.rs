//! Parsing a search query. Words are fuzzy-matched; `"quoted phrases"` must
//! appear as written; `-word` excludes. `key:value` is a filter, written
//! inline: `assigned:blair`, `status:open,blocked` (a comma means "or"),
//! `contact:"Ann Lee"`, `ci:CI00001`, `cikind:server`, `priority:1,2`, `-is:done`. Words that look like filters but use an
//! unknown key (a URL's `https:`) are searched as text.

use std::fmt;

use chrono::{Duration, Utc};
use serde::Serialize;

use crate::tickets::{parse_id, STATUSES};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Key {
    Type,
    Status,
    /// P1 to P4.
    Priority,
    Is,
    Assigned,
    By,
    Contact,
    /// The ticket's assignment group.
    Group,
    /// A CI linked to the ticket (by ID or name).
    Ci,
    /// The kind of a CI linked to the ticket. (`kind:` is taken: it is an
    /// alias of `type:`, the kind of result.)
    CiKind,
    Parent,
    After,
    Before,
}

impl Key {
    fn from_name(s: &str) -> Option<Key> {
        Some(match s {
            "type" | "kind" | "in" => Key::Type,
            "status" | "state" => Key::Status,
            "priority" | "prio" => Key::Priority,
            "is" => Key::Is,
            "assigned" | "assignee" | "assigned_to" | "to" => Key::Assigned,
            "by" | "author" | "creator" | "created_by" => Key::By,
            "contact" | "caller" => Key::Contact,
            "group" | "team" | "assignment_group" => Key::Group,
            "ci" | "asset" | "cis" => Key::Ci,
            "cikind" | "ci_kind" | "assetkind" | "asset_kind" => Key::CiKind,
            "parent" | "under" => Key::Parent,
            "after" | "since" => Key::After,
            "before" | "until" => Key::Before,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Key::Type => "type",
            Key::Status => "status",
            Key::Priority => "priority",
            Key::Is => "is",
            Key::Assigned => "assigned",
            Key::By => "by",
            Key::Contact => "contact",
            Key::Group => "group",
            Key::Ci => "ci",
            Key::CiKind => "cikind",
            Key::Parent => "parent",
            Key::After => "after",
            Key::Before => "before",
        }
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// What can be searched.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Ticket,
    Note,
    Contact,
    User,
    Group,
    Monitor,
    /// A configuration item.
    Ci,
    Page,
}

impl Kind {
    pub const ALL: [Kind; 8] =
        [Kind::Ticket, Kind::Note, Kind::Contact, Kind::User, Kind::Group, Kind::Monitor, Kind::Ci, Kind::Page];

    fn from_name(s: &str) -> Option<Kind> {
        Some(match s.trim_end_matches('s') {
            "ticket" => Kind::Ticket,
            "note" | "comment" => Kind::Note,
            "contact" | "caller" => Kind::Contact,
            "user" | "people" | "person" => Kind::User,
            "group" => Kind::Group,
            "monitor" | "health" | "check" | "health-check" | "healthcheck" => Kind::Monitor,
            "page" | "setting" => Kind::Page,
            "ci" | "asset" | "configuration-item" | "configuration_item" => Kind::Ci,
            _ => return None,
        })
    }
}

/// `is:` values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Is {
    /// Not resolved or closed.
    Open,
    /// Resolved or closed.
    Done,
    Unassigned,
    /// Assigned to the person searching.
    Mine,
    Public,
    Internal,
    /// Past its due date (SLA), not done.
    Overdue,
    /// Close to its due date, or past it; not done.
    DueSoon,
}

/// A parsed filter value, checked where it can be without the database.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Kind(Kind),
    Status(&'static str),
    /// 1 to 4.
    Priority(i64),
    Is(Is),
    /// A user, contact or the like, looked up by the search.
    Name(String),
    Ticket(i64),
    /// `parent:none`: top-level tickets.
    NoParent,
    /// A timestamp prefix to compare `created_at` with, e.g. "2026-12-01".
    Time(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Filter {
    pub key: Key,
    /// Any of these (a comma in the query).
    pub values: Vec<Value>,
    pub negate: bool,
    /// The values as written, for showing the filter back.
    pub raw: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Term {
    /// Lowercase.
    pub text: String,
    /// Written in quotes: must appear as written.
    pub phrase: bool,
    /// Written with a leading `-`: must not appear.
    pub negate: bool,
}

#[derive(Debug, Default)]
pub struct Query {
    pub terms: Vec<Term>,
    pub filters: Vec<Filter>,
    /// Problems with the query worth showing (an unknown status, a bad date).
    pub warnings: Vec<String>,
}

/// Splits on whitespace outside double quotes. Returns each token with its
/// quotes removed, and whether it started with a quote.
fn tokenize(q: &str) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut started_quoted = false;
    let mut in_quotes = false;
    let mut any = false;
    for c in q.chars() {
        if c == '"' {
            if !any || (cur == "-" && !in_quotes) {
                started_quoted = true;
            }
            in_quotes = !in_quotes;
            any = true;
        } else if c.is_whitespace() && !in_quotes {
            if any {
                out.push((std::mem::take(&mut cur), started_quoted));
            }
            any = false;
            started_quoted = false;
        } else {
            cur.push(c);
            any = true;
        }
    }
    if any {
        out.push((cur, started_quoted));
    }
    out
}

fn status_value(v: &str) -> Option<&'static str> {
    let v = v.replace([' ', '-'], "_");
    let v = match v.as_str() {
        "inprogress" | "progress" | "in_progres" | "wip" | "working" => "in_progress",
        "new" => "open",
        "done" | "fixed" => "resolved",
        other => other,
    };
    STATUSES.iter().copied().find(|s| *s == v)
}

fn is_value(v: &str) -> Option<Is> {
    Some(match v {
        "open" | "active" | "todo" => Is::Open,
        "done" | "finished" | "complete" | "completed" => Is::Done,
        "unassigned" => Is::Unassigned,
        "mine" | "me" | "assigned" => Is::Mine,
        "public" => Is::Public,
        "internal" | "private" => Is::Internal,
        "overdue" | "late" | "breached" => Is::Overdue,
        "due_soon" | "duesoon" | "due-soon" | "due" => Is::DueSoon,
        _ => return None,
    })
}

/// A date for after:/before:, as a prefix of an ISO timestamp. Accepts
/// 2026-12-01, 2026-12, 2026, today, yesterday, and ages like 7d, 2w, 3m.
fn time_value(v: &str) -> Option<String> {
    let today = Utc::now().date_naive();
    let days = |n: i64| Some((today - Duration::days(n)).format("%Y-%m-%d").to_string());
    match v {
        "today" => return days(0),
        "yesterday" => return days(1),
        _ => {}
    }
    // An age: a number and a unit, e.g. 7d.
    if let Some((i, unit)) = v.char_indices().last() {
        let per = match unit {
            'd' => Some(1),
            'w' => Some(7),
            'm' => Some(30),
            'y' => Some(365),
            _ => None,
        };
        if let (Some(per), Ok(n)) = (per, v[..i].parse::<i64>()) {
            return days(n.checked_mul(per)?.min(365 * 200));
        }
    }
    let ok = match v.len() {
        4 => chrono::NaiveDate::parse_from_str(&format!("{v}-01-01"), "%Y-%m-%d").is_ok(),
        7 => chrono::NaiveDate::parse_from_str(&format!("{v}-01"), "%Y-%m-%d").is_ok(),
        10 => chrono::NaiveDate::parse_from_str(v, "%Y-%m-%d").is_ok(),
        _ => false,
    };
    ok.then(|| v.to_string())
}

fn parse_value(key: Key, v: &str) -> Result<Value, String> {
    let lower = v.to_lowercase();
    let need = |value: Option<Value>, what: &str| value.ok_or_else(|| format!("'{v}' isn't {what}"));
    match key {
        Key::Type => {
            need(Kind::from_name(&lower).map(Value::Kind), "a type (ticket, note, contact, user, group, monitor, page)")
        }
        Key::Status => {
            need(status_value(&lower).map(Value::Status), "a status (open, in_progress, blocked, resolved, closed)")
        }
        Key::Priority => need(
            lower.strip_prefix('p').unwrap_or(&lower).parse::<i64>().ok().filter(|p| (1..=4).contains(p)).map(Value::Priority),
            "a priority (1 to 4, or P1 to P4)",
        ),
        Key::Is => need(is_value(&lower).map(Value::Is), "one of open, done, unassigned, mine, overdue, due_soon, public, internal"),
        Key::Parent => match lower.as_str() {
            "none" | "top" => Ok(Value::NoParent),
            _ => need(parse_id(v).map(Value::Ticket), "a ticket id or none"),
        },
        Key::After | Key::Before => need(time_value(&lower).map(Value::Time), "a date (2026-12-01, today, 7d, 2w)"),
        Key::Assigned | Key::By | Key::Contact | Key::Group | Key::Ci | Key::CiKind => Ok(Value::Name(lower)),
    }
}

pub fn parse(q: &str) -> Query {
    let mut query = Query::default();
    for (token, quoted) in tokenize(q) {
        let (negate, body) = match token.strip_prefix('-') {
            Some(rest) if !rest.is_empty() => (true, rest),
            _ => (false, token.as_str()),
        };
        let filter = if quoted {
            None
        } else {
            body.split_once(':').and_then(|(k, v)| Key::from_name(&k.to_lowercase()).map(|k| (k, v)))
        };
        let Some((key, raw)) = filter else {
            let text = body.trim().to_lowercase();
            if !text.is_empty() {
                query.terms.push(Term { text, phrase: quoted, negate });
            }
            continue;
        };
        let mut values = Vec::new();
        for v in raw.split(',').map(str::trim).filter(|v| !v.is_empty()) {
            match parse_value(key, v) {
                Ok(value) => values.push(value),
                Err(why) => query.warnings.push(format!("{key}: {why}, so it was left out")),
            }
        }
        if values.is_empty() {
            // Still being typed ("assigned:") or nothing valid in it.
            continue;
        }
        // The same filter twice means either value, like a comma.
        match query.filters.iter_mut().find(|f| f.key == key && f.negate == negate) {
            Some(f) => {
                f.values.extend(values);
                f.raw = format!("{},{raw}", f.raw);
            }
            None => query.filters.push(Filter { key, values, negate, raw: raw.to_string() }),
        }
    }
    query
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn group_and_top_level_filters() {
        let q = parse(r#"group:"Service desk" parent:none -group:none team:ops"#);
        assert_eq!(q.filters[0].key, Key::Group);
        assert_eq!(q.filters[0].values, vec![Value::Name("service desk".into()), Value::Name("ops".into())]);
        assert_eq!(q.filters[1].values, vec![Value::NoParent]);
        assert!(q.filters[2].negate);
        assert!(q.warnings.is_empty());
    }

    #[test]
    fn splits_words_phrases_and_filters() {
        let q = parse(r#"printer "paper jam" -toner assigned:Blair status:open,in-progress"#);
        let terms: Vec<_> = q.terms.iter().map(|t| (t.text.as_str(), t.phrase, t.negate)).collect();
        assert_eq!(terms, vec![("printer", false, false), ("paper jam", true, false), ("toner", false, true)]);
        assert_eq!(q.filters.len(), 2);
        assert_eq!(q.filters[0].key, Key::Assigned);
        assert_eq!(q.filters[0].values, vec![Value::Name("blair".into())]);
        assert_eq!(q.filters[1].values, vec![Value::Status("open"), Value::Status("in_progress")]);
        assert!(q.warnings.is_empty());
    }

    #[test]
    fn quoted_filter_values_and_negation() {
        let q = parse(r#"contact:"Ann Lee" -is:done"#);
        assert_eq!(q.filters[0].values, vec![Value::Name("ann lee".into())]);
        assert_eq!(q.filters[0].raw, "Ann Lee");
        assert!(q.filters[1].negate);
        assert_eq!(q.filters[1].values, vec![Value::Is(Is::Done)]);
        assert!(q.terms.is_empty());
    }

    #[test]
    fn priority_filter() {
        let q = parse("priority:P1,2 prio:5");
        assert_eq!(q.filters[0].key, Key::Priority);
        assert_eq!(q.filters[0].values, vec![Value::Priority(1), Value::Priority(2)]);
        assert_eq!(q.warnings.len(), 1);
        assert!(q.warnings[0].contains("priority"));
    }

    #[test]
    fn unknown_keys_are_text_and_bad_values_warn() {
        let q = parse("https://example.com status:nope assigned:");
        assert_eq!(q.terms[0].text, "https://example.com");
        assert!(q.filters.is_empty());
        assert_eq!(q.warnings.len(), 1);
        assert!(q.warnings[0].contains("nope"));
    }

    #[test]
    fn repeated_filters_combine() {
        let q = parse("type:tickets type:note parent:TICK00007");
        assert_eq!(q.filters[0].values, vec![Value::Kind(Kind::Ticket), Value::Kind(Kind::Note)]);
        assert_eq!(q.filters[1].values, vec![Value::Ticket(7)]);
    }

    #[test]
    fn dates() {
        assert_eq!(time_value("2026-12-01").as_deref(), Some("2026-12-01"));
        assert_eq!(time_value("2026-12").as_deref(), Some("2026-12"));
        assert!(time_value("7d").is_some());
        assert!(time_value("2026-13-01").is_none());
        assert!(time_value("soon").is_none());
    }

    #[test]
    fn parses_ci_filters() {
        let q = parse("ci:CI00001 cikind:\"Network device\" -asset:none type:ci");
        assert_eq!(q.filters[0].key, Key::Ci);
        assert_eq!(q.filters[0].values, vec![Value::Name("ci00001".into())]);
        assert_eq!(q.filters[1].key, Key::CiKind);
        assert_eq!(q.filters[1].values, vec![Value::Name("network device".into())]);
        assert_eq!(q.filters[2].key, Key::Ci);
        assert!(q.filters[2].negate);
        assert_eq!(q.filters[3].values, vec![Value::Kind(Kind::Ci)]);
    }
}
