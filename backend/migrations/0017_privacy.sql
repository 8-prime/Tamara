-- Transparency records (GDPR Art. 12-14). Additive only: no existing rows change.

-- Which version of the privacy notice a teacher acknowledged, and when. The
-- version is the SHA-256 of the effective Markdown text, so editing the notice
-- asks every teacher to acknowledge it again. Older acknowledgements are kept
-- as evidence of what was shown at the time.
CREATE TABLE privacy_acknowledgements (
 teacher_id TEXT NOT NULL REFERENCES teachers(id) ON DELETE CASCADE,
 version TEXT NOT NULL CHECK(length(version) = 64),
 acknowledged_at INTEGER NOT NULL DEFAULT (unixepoch()),
 PRIMARY KEY(teacher_id, version)
) WITHOUT ROWID;

-- Administrator actions on an account that its owner should learn about at
-- their next sign-in. No administrator identity is stored here; the security
-- log records the acting account.
CREATE TABLE account_notices (
 id TEXT PRIMARY KEY,
 teacher_id TEXT NOT NULL REFERENCES teachers(id) ON DELETE CASCADE,
 kind TEXT NOT NULL CHECK(kind IN ('password_reset_issued','email_changed','admin_granted','admin_revoked')),
 created_at INTEGER NOT NULL DEFAULT (unixepoch()),
 dismissed_at INTEGER
);
CREATE INDEX account_notices_open ON account_notices(teacher_id, created_at) WHERE dismissed_at IS NULL;
