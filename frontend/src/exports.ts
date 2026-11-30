// Downloads for data subject requests (Art. 15/20 GDPR) and the school's full export.
import { ApiError, errorMessage } from "./api.ts";

export const pupilExportPath = (classId: string, pupilId: string) =>
  `/classrooms/${encodeURIComponent(classId)}/students/${encodeURIComponent(pupilId)}/export`;
export const accountExportPath = "/auth/me/export";
export const schoolExportPath = "/admin/export";

/** Keeps a single, safe filename component; never a path. */
export function safeFilename(name: string, fallback: string): string {
  const cleaned = name
    .replace(/[\\/:*?"<>|\u0000-\u001f\u007f]/g, "_")
    .replace(/^[\s.]+|[\s.]+$/g, "");
  return cleaned || fallback;
}

/** Reads the server's filename, preferring the RFC 5987 UTF-8 form. */
export function attachmentFilename(header: string | null, fallback: string): string {
  if (!header) return fallback;
  const extended = /filename\*\s*=\s*UTF-8''([^;]+)/i.exec(header)?.[1];
  if (extended) {
    try {
      return safeFilename(decodeURIComponent(extended.trim()), fallback);
    } catch {
      // Malformed percent-encoding: use the plain form below.
    }
  }
  const plain = /filename\s*=\s*"([^"]*)"/i.exec(header)?.[1];
  return plain ? safeFilename(plain, fallback) : fallback;
}

export type Save = (blob: Blob, filename: string) => void;

export function saveBlob(blob: Blob, filename: string) {
  const url = URL.createObjectURL(blob),
    a = document.createElement("a");
  a.href = url;
  a.download = filename;
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 30000);
}

/**
 * Fetches an export and hands it to the browser as a download. Returns the
 * filename used. `body` turns the request into a POST (e.g. password confirmation).
 */
export async function downloadExport(
  path: string,
  fallback: string,
  body?: unknown,
  save: Save = saveBlob,
): Promise<string> {
  const headers = new Headers({ "X-Tamara-Request": "1" });
  if (body !== undefined) headers.set("Content-Type", "application/json");
  const response = await fetch("/api" + path, {
    method: body === undefined ? "GET" : "POST",
    headers,
    credentials: "same-origin",
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  if (!response.ok) {
    const data: unknown = await response.json().catch(() => null);
    const message =
      data && typeof data === "object" && "error" in data && typeof data.error === "string"
        ? data.error
        : errorMessage(null);
    throw new ApiError(message, response.status);
  }
  const filename = attachmentFilename(response.headers.get("Content-Disposition"), fallback);
  save(await response.blob(), filename);
  return filename;
}
