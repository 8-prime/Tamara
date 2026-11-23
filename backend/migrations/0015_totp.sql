-- Two-factor authentication with TOTP (RFC 6238).
-- Secrets are encrypted with the application secret key (nonce || ciphertext);
-- enabled_at stays NULL until the user confirms a valid code. last_used_step
-- holds the most recent accepted time step, so a code cannot be replayed.
CREATE TABLE totp_credentials (
 teacher_id TEXT PRIMARY KEY REFERENCES teachers(id) ON DELETE CASCADE,
 secret_ciphertext BLOB NOT NULL,
 created_at INTEGER NOT NULL DEFAULT (unixepoch()),
 enabled_at INTEGER,
 last_used_step INTEGER
);

-- Only SHA-256 hashes of the high-entropy one-time recovery codes are stored.
CREATE TABLE totp_recovery_codes (
 teacher_id TEXT NOT NULL REFERENCES teachers(id) ON DELETE CASCADE,
 code_hash TEXT NOT NULL,
 used_at INTEGER,
 PRIMARY KEY(teacher_id,code_hash)
);

-- School-wide settings changed by administrators.
CREATE TABLE settings (
 key TEXT PRIMARY KEY,
 value TEXT NOT NULL
);

INSERT INTO settings(key,value) VALUES('require_two_factor','0');
