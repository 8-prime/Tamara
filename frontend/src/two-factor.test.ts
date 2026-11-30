import test from "node:test";
import assert from "node:assert/strict";
import { api } from "./api.ts";
import { cleanCode, formatSecret, isAuthenticatorCode, isSetupRequired, qrImageSource, recoveryCodesText } from "./two-factor.ts";
import { LoginResultSchema, MeSchema } from "./models.ts";

test("setup-required errors are recognized by their code, not their message", async (t) => {
  const fetchMock = t.mock.method(globalThis, "fetch", async () =>
    Response.json({ error: "Bitte richte zuerst die Zwei-Faktor-Anmeldung ein.", code: "two_factor_setup_required" }, { status: 403 }),
  );
  await assert.rejects(api("/classrooms"), (error: unknown) => isSetupRequired(error));
  fetchMock.mock.mockImplementation(async () => Response.json({ error: "Kein Zugriff." }, { status: 403 }));
  await assert.rejects(api("/classrooms"), (error: unknown) => !isSetupRequired(error));
  assert.equal(isSetupRequired(new Error("offline")), false);
});

test("QR codes become image sources and secrets are grouped for typing", () => {
  const svg = '<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg"><rect fill="#000"/></svg>';
  const source = qrImageSource(svg);
  assert.ok(source.startsWith("data:image/svg+xml;charset=utf-8,"));
  assert.equal(decodeURIComponent(source.slice(source.indexOf(",") + 1)), svg);
  assert.ok(!source.includes("<") && !source.includes("#"));
  assert.equal(formatSecret("GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ"), "GEZD GNBV GY3T QOJQ GEZD GNBV GY3T QOJQ");
  assert.equal(formatSecret(""), "");
});

test("authenticator codes are told apart from recovery codes", () => {
  assert.equal(cleanCode(" 123 456 "), "123456");
  assert.ok(isAuthenticatorCode("123 456"));
  assert.ok(!isAuthenticatorCode("12345"));
  assert.ok(!isAuthenticatorCode("ABCD-EFGH-IJKL-MNOP"));
});

test("recovery code files list every code", () => {
  const text = recoveryCodesText(["AAAA-BBBB-CCCC-DDDD", "EEEE-FFFF-GGGG-HHHH"], "a@schule.test", new Date(0));
  assert.match(text, /Konto: a@schule\.test/);
  assert.ok(text.includes("AAAA-BBBB-CCCC-DDDD\nEEEE-FFFF-GGGG-HHHH"));
});

test("login results distinguish sessions from second-factor challenges", () => {
  const challenge = LoginResultSchema.parse({ second_factor_required: true, challenge: "ab".repeat(32) });
  assert.ok("challenge" in challenge);
  const teacher = LoginResultSchema.parse({ id: "1", name: "A", email: "a@schule.test", is_admin: false });
  assert.ok(!("challenge" in teacher));
  assert.equal(
    MeSchema.parse({ id: "1", name: "A", email: "a@x", is_admin: false, two_factor_enabled: false, two_factor_setup_required: true })
      .two_factor_setup_required,
    true,
  );
});
