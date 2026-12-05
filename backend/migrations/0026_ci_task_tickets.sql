-- When a webhook reports a service down and the service has no CI, OneTicket
-- opens a separate task ticket "Create a CI for <service>". The ticket page
-- offers to create or link the CI, which resolves the task. One task per
-- service: a new one is opened only if the last was deleted.
ALTER TABLE webhook_services ADD COLUMN ci_task_ticket_id INTEGER REFERENCES tickets(id) ON DELETE SET NULL;
