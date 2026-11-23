-- Reusable join codes. Every registration code now has a type, a validity
-- window and an optional use limit; each redemption is recorded separately.
-- Existing tokens become single-use codes (max_uses=1) valid from their
-- creation, so they keep working exactly as before.
ALTER TABLE registration_tokens ADD COLUMN kind TEXT NOT NULL DEFAULT 'single'
 CHECK(kind IN ('single','reusable'));
ALTER TABLE registration_tokens ADD COLUMN valid_from INTEGER NOT NULL DEFAULT 0;
-- NULL means unlimited (reusable codes only).
ALTER TABLE registration_tokens ADD COLUMN max_uses INTEGER
 CHECK(max_uses IS NULL OR max_uses >= 1);
ALTER TABLE registration_tokens ADD COLUMN revoked_at INTEGER;

UPDATE registration_tokens SET valid_from=created_at, max_uses=1;

-- used_by/used_at are legacy columns. They are no longer written; the
-- redemption table below is the record of who registered with which code.
CREATE TABLE registration_redemptions (
 id INTEGER PRIMARY KEY,
 token_id TEXT NOT NULL REFERENCES registration_tokens(id) ON DELETE CASCADE,
 teacher_id TEXT REFERENCES teachers(id) ON DELETE SET NULL,
 redeemed_at INTEGER NOT NULL DEFAULT (unixepoch())
);

CREATE INDEX registration_redemptions_token ON registration_redemptions(token_id, redeemed_at);
CREATE INDEX registration_redemptions_teacher ON registration_redemptions(teacher_id);

INSERT INTO registration_redemptions(token_id, teacher_id, redeemed_at)
 SELECT id, used_by, COALESCE(used_at, created_at)
 FROM registration_tokens
 WHERE used_by IS NOT NULL OR used_at IS NOT NULL;
