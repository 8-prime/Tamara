import test from "node:test";
import assert from "node:assert/strict";
import { ApiError } from "./api.ts";
import { attachmentFilename, downloadExport, pupilExportPath, safeFilename } from "./exports.ts";

test("export filenames are single safe path components", () => {
  assert.equal(safeFilename("Mia Müller.zip", "x"), "Mia Müller.zip");
  assert.equal(safeFilename("../../etc/passwd", "x"), "_.._etc_passwd");
  assert.equal(safeFilename("a\\b:c*?\"<>|\n", "x"), "a_b_c_______");
  assert.equal(safeFilename(" .. ", "Export.zip"), "Export.zip");
});

test("attachment names prefer the UTF-8 form and fall back safely", () => {
  assert.equal(
    attachmentFilename(
      "attachment; filename=\"Datenauskunft-Mia_M_ller.zip\"; filename*=UTF-8''Datenauskunft-Mia%20M%C3%BCller.zip",
      "x",
    ),
    "Datenauskunft-Mia Müller.zip",
  );
  assert.equal(attachmentFilename('attachment; filename="plain.json"', "x"), "plain.json");
  assert.equal(attachmentFilename("attachment; filename*=UTF-8''%2E%2E%2Fsecret", "x"), "_secret");
  assert.equal(attachmentFilename("attachment; filename*=UTF-8''%E0%A4%A; filename=\"ok.zip\"", "x"), "ok.zip");
  assert.equal(attachmentFilename(null, "Export.zip"), "Export.zip");
  assert.equal(attachmentFilename("attachment", "Export.zip"), "Export.zip");
});

test("pupil export paths encode identifiers", () => {
  assert.equal(pupilExportPath("class/1", "pupil?2"), "/classrooms/class%2F1/students/pupil%3F2/export");
});

test("exports download blobs, send confirmations and surface API errors", async (t) => {
  const requests: { url: string; init?: RequestInit }[] = [];
  const fetchMock = t.mock.method(globalThis, "fetch", async (url: string | URL | Request, init?: RequestInit) => {
    requests.push({ url: String(url), init });
    return new Response("zip-bytes", {
      headers: { "Content-Disposition": "attachment; filename=\"Tamara-Gesamtexport.zip\"" },
    });
  });
  const saved: [string, string][] = [];
  const save = async (blob: Blob, name: string) => saved.push([await blob.text(), name]);
  const name = await downloadExport("/admin/export", "Export.zip", { password: "secret" }, (b, n) => void save(b, n));
  await new Promise((resolve) => setTimeout(resolve));
  assert.equal(name, "Tamara-Gesamtexport.zip");
  assert.deepEqual(saved, [["zip-bytes", "Tamara-Gesamtexport.zip"]]);
  const request = requests[0];
  assert.ok(request);
  assert.equal(request.url, "/api/admin/export");
  assert.equal(request.init?.method, "POST");
  assert.equal(request.init?.body, JSON.stringify({ password: "secret" }));
  const headers = new Headers(request.init?.headers);
  assert.equal(headers.get("X-Tamara-Request"), "1");
  assert.equal(headers.get("Content-Type"), "application/json");
  assert.equal(request.init?.credentials, "same-origin");

  await downloadExport("/auth/me/export", "Meine-Daten.json", undefined, () => {});
  assert.equal(requests[1]?.init?.method, "GET");
  assert.equal(requests[1]?.init?.body, undefined);

  fetchMock.mock.mockImplementation(async () => Response.json({ error: "Das Passwort ist nicht richtig." }, { status: 403 }));
  await assert.rejects(downloadExport("/admin/export", "x", { password: "wrong" }, () => assert.fail("saved")), (error: unknown) => {
    assert.ok(error instanceof ApiError);
    assert.equal(error.status, 403);
    assert.equal(error.message, "Das Passwort ist nicht richtig.");
    return true;
  });
  fetchMock.mock.mockImplementation(async () => new Response("Bad gateway", { status: 502 }));
  await assert.rejects(downloadExport("/admin/export", "x", {}, () => {}), (error: unknown) => error instanceof ApiError && error.status === 502);
});
