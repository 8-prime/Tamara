import { test } from "node:test";
import assert from "node:assert/strict";
import {
  canRevoke,
  codeFromFragment,
  codeRequest,
  fromLocalInput,
  joinLink,
  newDraft,
  statusLabel,
  toLocalInput,
  usesLabel,
  type CodeDraft,
} from "./join-codes.ts";

const DAY = 86_400;
// A whole minute, so datetime-local round trips are exact.
const now = Math.floor(new Date(2026, 10, 23, 9, 30).getTime() / 1000);

function draft(changes: Partial<CodeDraft>): CodeDraft {
  return { ...newDraft(now), label: "Kollegium", ...changes };
}

test("datetime-local values round-trip in local time and reject impossible dates", () => {
  assert.equal(toLocalInput(now), "2026-11-23T09:30");
  assert.equal(fromLocalInput("2026-11-23T09:30"), now);
  assert.equal(fromLocalInput(""), null);
  assert.equal(fromLocalInput("2026-02-30T10:00"), null);
  assert.equal(fromLocalInput("23.11.2026"), null);
});

test("new codes default to single use, valid from now for seven days", () => {
  const result = codeRequest(draft({}), now);
  assert.ok("request" in result);
  assert.deepEqual(result.request, {
    label: "Kollegium",
    kind: "single",
    valid_from: null,
    expires_at: now + 7 * DAY,
    max_uses: 1,
  });
});

test("reusable codes take an optional limit; single-use codes ignore it", () => {
  const unlimited = codeRequest(draft({ kind: "reusable", maxUses: " " }), now);
  assert.ok("request" in unlimited && unlimited.request.max_uses === null);
  const limited = codeRequest(draft({ kind: "reusable", maxUses: "25" }), now);
  assert.ok("request" in limited && limited.request.max_uses === 25);
  const single = codeRequest(draft({ kind: "single", maxUses: "25" }), now);
  assert.ok("request" in single && single.request.max_uses === 1);
  for (const maxUses of ["0", "1001", "2.5", "viele"])
    assert.ok("error" in codeRequest(draft({ kind: "reusable", maxUses }), now), maxUses);
});

test("validity windows start no earlier than now, end after the start and last at most 90 days", () => {
  const past = codeRequest(draft({ validFrom: toLocalInput(now - 3600) }), now);
  assert.ok("request" in past && past.request.valid_from === null);
  const later = codeRequest(draft({ validFrom: toLocalInput(now + 3600), validUntil: toLocalInput(now + 7200) }), now);
  assert.ok("request" in later && later.request.valid_from === now + 3600);
  const longest = codeRequest(draft({ validUntil: toLocalInput(now + 90 * DAY) }), now);
  assert.ok("request" in longest);
  for (const changes of [
    { validUntil: toLocalInput(now + 90 * DAY + 60) },
    { validUntil: toLocalInput(now) },
    { validFrom: toLocalInput(now + 91 * DAY), validUntil: toLocalInput(now + 92 * DAY) },
    { validUntil: "" },
    { label: "  " },
  ])
    assert.ok("error" in codeRequest(draft(changes), now), JSON.stringify(changes));
});

test("lists show uses, German status labels and which codes can be revoked", () => {
  const code = { kind: "reusable", max_uses: null, uses: 3, status: "active" };
  assert.equal(usesLabel(code), "3 / unbegrenzt");
  assert.equal(usesLabel({ ...code, max_uses: 10 }), "3 / 10");
  assert.equal(statusLabel("scheduled"), "Noch nicht gültig");
  assert.equal(statusLabel("exhausted"), "Aufgebraucht");
  assert.ok(canRevoke(code) && canRevoke({ ...code, status: "scheduled" }));
  for (const status of ["expired", "revoked", "exhausted"]) assert.ok(!canRevoke({ ...code, status }));
});

test("join links carry the code only in the fragment", () => {
  const link = joinLink("https://tamara.schule.test", "7KQ3-ABCD");
  assert.equal(link, "https://tamara.schule.test/register#code=7KQ3-ABCD");
  const url = new URL(link);
  assert.equal(url.pathname + url.search, "/register");
  assert.equal(codeFromFragment(url.hash), "7KQ3-ABCD");
  assert.equal(codeFromFragment("#reset-password=abc"), "");
  assert.equal(codeFromFragment(""), "");
});
