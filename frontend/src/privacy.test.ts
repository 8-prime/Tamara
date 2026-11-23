import { test } from "node:test";
import assert from "node:assert/strict";
import { adminNoticeText, legalPageFor, privacyPending, privacyPrompt } from "./privacy.ts";
import { AccountNoticesSchema } from "./models.ts";

const notices = (acknowledged_at: number | null, previously_acknowledged = false) =>
  AccountNoticesSchema.parse({
    privacy: { version: "a".repeat(64), acknowledged_at, previously_acknowledged },
    admin_actions: [{ id: "n1", kind: "email_changed", created_at: 1_793_714_700 }],
  });

test("legal pages are recognised with or without a trailing slash", () => {
  assert.equal(legalPageFor("/datenschutz"), "privacy");
  assert.equal(legalPageFor("/datenschutz/"), "privacy");
  assert.equal(legalPageFor("/impressum"), "imprint");
  assert.equal(legalPageFor("/"), null);
  assert.equal(legalPageFor("/classes/1/notes"), null);
  assert.equal(legalPageFor("/datenschutz/extra"), null);
});

test("administrator notices name the date and action but no person", () => {
  const text = adminNoticeText("email_changed", 1_793_714_700, "Europe/Berlin");
  assert.equal(
    text,
    "Am 3. November 2026 um 15:05 Uhr hat eine Administratorin oder ein Administrator deine Anmelde-E-Mail-Adresse geändert.",
  );
  assert.match(adminNoticeText("password_reset_issued", 0, "UTC"), /Zurücksetzen deines Passworts/);
  assert.match(adminNoticeText("admin_granted", 0, "UTC"), /erteilt\.$/);
  assert.match(adminNoticeText("admin_revoked", 0, "UTC"), /entzogen\.$/);
});

test("the privacy notice is pending until the current version is acknowledged", () => {
  assert.equal(privacyPending(null), false);
  assert.equal(privacyPending(notices(1_793_714_700)), false);
  assert.equal(privacyPending(notices(null)), true);
  assert.match(privacyPrompt(notices(null, true)), /aktualisiert/);
  assert.doesNotMatch(privacyPrompt(notices(null, false)), /aktualisiert/);
});

test("unknown notice kinds are rejected by the response schema", () => {
  assert.throws(() =>
    AccountNoticesSchema.parse({
      privacy: { version: "v", acknowledged_at: null, previously_acknowledged: false },
      admin_actions: [{ id: "x", kind: "something_else", created_at: 1 }],
    }),
  );
});
