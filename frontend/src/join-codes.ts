// Registration codes ("Registrierungscodes"): form defaults, request building,
// status labels and the shareable join link. Mirrors the limits enforced in
// backend/src/api/admin.rs.

export type CodeKind = "single" | "reusable";
export type CodeStatus = "scheduled" | "active" | "expired" | "revoked" | "exhausted";

const DAY = 86_400;
export const MAX_VALIDITY_DAYS = 90;
export const MAX_USES = 1000;

export interface CodeDraft {
  label: string;
  kind: CodeKind;
  /** `datetime-local` values in the browser's time zone. */
  validFrom: string;
  validUntil: string;
  /** Empty means unlimited (reusable codes only). */
  maxUses: string;
}

export interface CodeRequest {
  label: string;
  kind: CodeKind;
  /** null lets the server start the code now, by its own clock. */
  valid_from: number | null;
  expires_at: number;
  max_uses: number | null;
}

interface ListedCode {
  kind: string;
  max_uses: number | null;
  uses: number;
  status: string;
}

const pad = (n: number) => String(n).padStart(2, "0");

/** Unix seconds as a `datetime-local` value in local time, to the minute. */
export function toLocalInput(seconds: number): string {
  const d = new Date(seconds * 1000);
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

/** A `datetime-local` value as unix seconds, or null when empty or invalid. */
export function fromLocalInput(value: string): number | null {
  const match = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})$/.exec(value.trim());
  if (!match) return null;
  const [year, month, day, hours, minutes] = match.slice(1).map(Number) as [number, number, number, number, number];
  const date = new Date(year, month - 1, day, hours, minutes);
  if (date.getMonth() !== month - 1 || date.getDate() !== day) return null;
  return Math.floor(date.getTime() / 1000);
}

/** A fresh form: single-use, valid from now for seven days. */
export function newDraft(now: number): CodeDraft {
  return {
    label: "",
    kind: "single",
    validFrom: toLocalInput(now),
    validUntil: toLocalInput(now + 7 * DAY),
    maxUses: "",
  };
}

/** Validates the form like the server does and builds the request body. */
export function codeRequest(draft: CodeDraft, now: number): { request: CodeRequest } | { error: string } {
  const label = draft.label.trim();
  if (!label) return { error: "Bitte eine Bezeichnung eingeben." };
  const from = draft.validFrom.trim() ? fromLocalInput(draft.validFrom) : now;
  const until = fromLocalInput(draft.validUntil);
  if (from === null || until === null) return { error: "Bitte gültige Zeitpunkte für „Gültig ab“ und „Gültig bis“ wählen." };
  // A start in the current minute (or earlier) means now.
  const start = Math.max(from, now);
  if (start > now + MAX_VALIDITY_DAYS * DAY) return { error: "Der Code kann höchstens 90 Tage im Voraus gültig werden." };
  if (until <= start) return { error: "„Gültig bis“ muss nach „Gültig ab“ liegen." };
  if (until - start > MAX_VALIDITY_DAYS * DAY) return { error: "Ein Code kann höchstens 90 Tage gültig sein." };
  let maxUses: number | null = 1;
  if (draft.kind === "reusable") {
    const raw = draft.maxUses.trim();
    maxUses = raw ? Number(raw) : null;
    if (maxUses !== null && (!Number.isInteger(maxUses) || maxUses < 1 || maxUses > MAX_USES))
      return { error: "Die Höchstzahl an Registrierungen muss zwischen 1 und 1000 liegen." };
  }
  return {
    request: { label, kind: draft.kind, valid_from: start > now ? start : null, expires_at: until, max_uses: maxUses },
  };
}

export const STATUS_LABELS: Record<CodeStatus, string> = {
  scheduled: "Noch nicht gültig",
  active: "Gültig",
  expired: "Abgelaufen",
  revoked: "Widerrufen",
  exhausted: "Aufgebraucht",
};

export function statusLabel(status: string): string {
  return STATUS_LABELS[status as CodeStatus] ?? status;
}

export function kindLabel(kind: string): string {
  return kind === "reusable" ? "Mehrfach" : "Einmalig";
}

/** "2 / 5", or "2 / unbegrenzt" for reusable codes without a limit. */
export function usesLabel(code: ListedCode): string {
  return `${code.uses} / ${code.max_uses ?? "unbegrenzt"}`;
}

/** Codes that can still be used later can be revoked. */
export function canRevoke(code: ListedCode): boolean {
  return code.status === "active" || code.status === "scheduled";
}

/**
 * A link that opens registration with the code filled in. The code travels in
 * the URL fragment, which browsers never send to the server or proxies.
 */
export function joinLink(origin: string, code: string): string {
  return `${origin}/register#code=${encodeURIComponent(code)}`;
}

/** The code from a join link's fragment (`#code=…`), or "". */
export function codeFromFragment(hash: string): string {
  return new URLSearchParams(hash.replace(/^#/, "")).get("code")?.trim() ?? "";
}
