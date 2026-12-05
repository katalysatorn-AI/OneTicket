//! Emails to users about tickets: "a ticket was assigned to you", sent when
//! a ticket is created with an assignee or an existing ticket is given a new
//! one, and "a ticket was assigned to your group", sent to every member of
//! an assignment group when a ticket is given that group and no assignee.
//!
//! Like public notes, the email goes out in the background and never holds
//! up or fails the change that caused it; problems are only logged. Nothing
//! is sent when you assign a ticket to yourself, when the assignee has no
//! email address or is deactivated, when they've turned these emails off
//! (the `email.assigned` preference), or when SMTP isn't enabled.

use lettre::message::Mailbox;

use crate::{
    notes::{escape_html, inline_images, markdown_html},
    smtp,
    tickets::format_id,
    users::User,
    AppState,
};

/// The preference that turns these emails off when set to `false`.
pub const PREF_ASSIGNED: &str = "email.assigned";

/// Emails `assignee_id` that `by` assigned them ticket `ticket_id`, in the
/// background.
pub fn assigned(state: &AppState, ticket_id: i64, assignee_id: i64, by: &User) {
    if assignee_id == by.id {
        return;
    }
    let state = state.clone();
    let by = by.display_name.clone().filter(|d| !d.is_empty()).unwrap_or_else(|| by.username.clone());
    tokio::spawn(async move {
        match send(&state, ticket_id, assignee_id, &by, None).await {
            Ok(Some(to)) => tracing::info!("emailed {to} that {} was assigned to them", format_id(ticket_id)),
            Ok(None) => {}
            Err(e) => {
                tracing::warn!("couldn't email the assignee of {}: {}", format_id(ticket_id), smtp::error_chain(&e))
            }
        }
    });
}

/// Emails every member of assignment group `group_id` (except `by`) that `by`
/// assigned ticket `ticket_id` to the group, in the background.
pub fn assigned_group(state: &AppState, ticket_id: i64, group_id: i64, by: &User) {
    let state = state.clone();
    let by_id = by.id;
    let by = by.display_name.clone().filter(|d| !d.is_empty()).unwrap_or_else(|| by.username.clone());
    tokio::spawn(async move {
        let group: Option<String> = sqlx::query_scalar("SELECT name FROM groups WHERE id = ?")
            .bind(group_id)
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten();
        let Some(group) = group else { return };
        let members: Vec<i64> =
            match sqlx::query_scalar("SELECT user_id FROM group_members WHERE group_id = ? AND user_id != ?")
                .bind(group_id)
                .bind(by_id)
                .fetch_all(&state.db)
                .await
            {
                Ok(m) => m,
                Err(e) => return tracing::warn!("couldn't list the members of group {group_id}: {e}"),
            };
        for member in members {
            match send(&state, ticket_id, member, &by, Some(&group)).await {
                Ok(Some(to)) => tracing::info!("emailed {to} that {} was assigned to {group}", format_id(ticket_id)),
                Ok(None) => {}
                Err(e) => tracing::warn!(
                    "couldn't email user {member} about {} assigned to {group}: {}",
                    format_id(ticket_id),
                    smtp::error_chain(&e)
                ),
            }
        }
    });
}

/// What the email says about the ticket.
#[derive(sqlx::FromRow)]
struct TicketInfo {
    title: String,
    description: String,
    status: String,
    contact: Option<String>,
    assignment_group: Option<String>,
    parent_id: Option<i64>,
}

/// Sends the email to one user. `group` is the group the ticket was assigned
/// to when it went to a whole group (the user is a member), None when it was
/// assigned to the user. Ok(None) when there was nothing to send (see the
/// module docs), Ok(Some(address)) when it was sent.
async fn send(
    state: &AppState,
    ticket_id: i64,
    assignee_id: i64,
    by: &str,
    group: Option<&str>,
) -> anyhow::Result<Option<String>> {
    let user: Option<(String, Option<String>, Option<String>, bool)> =
        sqlx::query_as("SELECT username, display_name, email, is_active FROM users WHERE id = ?")
            .bind(assignee_id)
            .fetch_optional(&state.db)
            .await?;
    let Some((username, display_name, Some(email), true)) = user else { return Ok(None) };
    let wants: Option<String> = sqlx::query_scalar("SELECT value FROM user_preferences WHERE user_id = ? AND key = ?")
        .bind(assignee_id)
        .bind(PREF_ASSIGNED)
        .fetch_optional(&state.db)
        .await?;
    if wants.as_deref() == Some("false") {
        return Ok(None);
    }
    if !smtp::load(&state.db).await.map_err(|e| anyhow::anyhow!("{e}"))?.enabled {
        return Ok(None);
    }
    let Ok(address) = email.parse::<lettre::Address>() else {
        anyhow::bail!("'{email}' is not a valid email address");
    };

    let row: Option<TicketInfo> = sqlx::query_as(
        "SELECT t.title, t.description, t.status,
                (SELECT group_concat(name, ', ') FROM (
                    SELECT c.name FROM ticket_contacts tc JOIN contacts c ON c.id = tc.contact_id
                    WHERE tc.ticket_id = t.id ORDER BY tc.position, c.id)) AS contact,
                g.name AS assignment_group, t.parent_id
         FROM tickets t LEFT JOIN groups g ON g.id = t.assignment_group_id WHERE t.id = ?",
    )
    .bind(ticket_id)
    .fetch_optional(&state.db)
    .await?;
    let Some(t) = row else { return Ok(None) };

    let name = display_name.filter(|d| !d.is_empty()).unwrap_or(username);
    let link = state
        .config
        .public_url
        .as_deref()
        .map(|u| format!("{}/tickets/{}", u.trim_end_matches('/'), format_id(ticket_id)));
    let (desc_html, tokens) = markdown_html(&t.description);
    let message = smtp::Email {
        to: vec![Mailbox::new(Some(name.clone()), address)],
        subject: format!("{} assigned to {}: {}", format_id(ticket_id), group.unwrap_or("you"), t.title),
        body: plain(&name, by, ticket_id, &t, group, link.as_deref()),
        html: Some(html(&name, by, ticket_id, &t, group, &desc_html, link.as_deref())),
        inline: inline_images(&state.db, tokens).await?,
        files: Vec::new(),
    };
    smtp::send(state, message).await?;
    Ok(Some(email))
}

fn status_label(s: &str) -> String {
    let s = s.replace('_', " ");
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// The facts lines shared by both versions: status, group, contact, parent.
fn facts(t: &TicketInfo) -> Vec<(&'static str, String)> {
    let mut out = vec![("Status", status_label(&t.status))];
    if let Some(g) = &t.assignment_group {
        out.push(("Group", g.clone()));
    }
    if let Some(c) = &t.contact {
        out.push(("Contact", c.clone()));
    }
    if let Some(p) = t.parent_id {
        out.push(("Parent", format_id(p)));
    }
    out
}

fn plain(name: &str, by: &str, ticket_id: i64, t: &TicketInfo, group: Option<&str>, link: Option<&str>) -> String {
    let to = group.map(|g| format!("{g}, a group you're in")).unwrap_or_else(|| "you".into());
    let mut out = format!("Hi {name},\n\n{by} assigned {} to {to}: {}\n\n", format_id(ticket_id), t.title);
    for (k, v) in facts(t) {
        out.push_str(&format!("{k}: {v}\n"));
    }
    if !t.description.trim().is_empty() {
        out.push_str(&format!("\n{}\n", t.description.trim()));
    }
    if let Some(l) = link {
        out.push_str(&format!("\nOpen the ticket: {l}\n"));
    }
    out
}

fn html(
    name: &str,
    by: &str,
    ticket_id: i64,
    t: &TicketInfo,
    group: Option<&str>,
    desc_html: &str,
    link: Option<&str>,
) -> String {
    let to = group.map(|g| format!("{}, a group you're in", escape_html(g))).unwrap_or_else(|| "you".into());
    let facts = facts(t)
        .into_iter()
        .map(|(k, v)| format!(r#"<tr><td style="padding:2px 12px 2px 0;color:#6b7280">{k}</td><td style="padding:2px 0">{}</td></tr>"#, escape_html(&v)))
        .collect::<String>();
    let description = if t.description.trim().is_empty() {
        String::new()
    } else {
        format!(r#"<div style="margin-top:16px;padding-top:16px;border-top:1px solid #e3e6eb">{desc_html}</div>"#)
    };
    let button = link
        .map(|l| {
            format!(
                r#"<p style="margin:24px 0 0"><a href="{}" style="display:inline-block;padding:10px 16px;background:#2f6fde;color:#ffffff;text-decoration:none;border-radius:6px">Open {}</a></p>"#,
                escape_html(l),
                format_id(ticket_id)
            )
        })
        .unwrap_or_default();
    format!(
        r#"<!doctype html>
<html><head><style>img{{max-width:100%;height:auto}} pre{{white-space:pre-wrap}} table{{border-collapse:collapse}}</style></head><body style="margin:0;padding:24px;background:#f6f7f9;font-family:system-ui,-apple-system,'Segoe UI',Roboto,sans-serif;font-size:15px;line-height:1.5;color:#1d2330">
<div style="max-width:600px;margin:0 auto;background:#ffffff;border:1px solid #e3e6eb;border-radius:8px;padding:28px">
<p style="margin:0 0 16px">Hi {name},</p>
<p style="margin:0 0 4px">{by} assigned a ticket to {to}:</p>
<h2 style="margin:0 0 12px;font-size:20px"><span style="font-family:ui-monospace,Menlo,monospace;color:#6b7280">{id}</span> {title}</h2>
<table>{facts}</table>
{description}
{button}
</div>
</body></html>
"#,
        name = escape_html(name),
        by = escape_html(by),
        id = format_id(ticket_id),
        title = escape_html(&t.title),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ticket() -> TicketInfo {
        TicketInfo {
            title: "Printer <offline>".into(),
            description: "Paper **jam** on floor 3".into(),
            status: "in_progress".into(),
            contact: Some("Ann Lee".into()),
            assignment_group: Some("Desk <side>".into()),
            parent_id: Some(7),
        }
    }

    #[test]
    fn plain_text_has_the_facts_and_link() {
        let text = plain("Blair", "Sam", 12, &ticket(), None, Some("https://t.example/tickets/TICK00012"));
        assert!(text.starts_with("Hi Blair,\n\nSam assigned TICK00012 to you: Printer <offline>\n"));
        assert!(text.contains("Status: In progress\nGroup: Desk <side>\nContact: Ann Lee\nParent: TICK00007\n"));
        assert!(text.contains("Paper **jam** on floor 3"));
        assert!(text.ends_with("Open the ticket: https://t.example/tickets/TICK00012\n"));
    }

    #[test]
    fn html_is_escaped_and_renders_the_description() {
        let t = ticket();
        let (desc, _) = markdown_html(&t.description);
        let page = html("<Blair>", "Sam", 12, &t, None, &desc, None);
        assert!(page.contains("Hi &lt;Blair&gt;,"));
        assert!(page.contains("Desk &lt;side&gt;"));
        assert!(page.contains("Printer &lt;offline&gt;"));
        assert!(page.contains("<strong>jam</strong>"));
        assert!(!page.contains("Open TICK00012")); // no link without PUBLIC_URL
    }

    #[test]
    fn group_emails_name_the_group() {
        let text = plain("Blair", "Sam", 12, &ticket(), Some("Desk"), None);
        assert!(text.starts_with("Hi Blair,\n\nSam assigned TICK00012 to Desk, a group you're in: Printer <offline>\n"));
        let (desc, _) = markdown_html("");
        let page = html("Blair", "Sam", 12, &ticket(), Some("<Desk>"), &desc, None);
        assert!(page.contains("assigned a ticket to &lt;Desk&gt;, a group you're in:"));
    }
}
