import type { AccountNotices, AdminNoticeKind } from "./models.ts";

/** Public legal pages, reachable with or without a session. */
export const legalPages = {
  privacy: { path: "/datenschutz", title: "Datenschutzhinweise" },
  imprint: { path: "/impressum", title: "Impressum" },
} as const;
export type LegalPage = keyof typeof legalPages;

export function legalPageFor(pathname: string): LegalPage | null {
  const path = pathname.replace(/\/+$/, "") || "/";
  for (const [page, { path: target }] of Object.entries(legalPages))
    if (path === target) return page as LegalPage;
  return null;
}

const actions: Record<AdminNoticeKind, string> = {
  password_reset_issued: "einen Link zum Zurücksetzen deines Passworts erstellt",
  email_changed: "deine Anmelde-E-Mail-Adresse geändert",
  admin_granted: "dir Administrationsrechte erteilt",
  admin_revoked: "deine Administrationsrechte entzogen",
};

/** "Am 3. November 2026 um 14:05 hat eine Administratorin oder ein Administrator …" */
export function adminNoticeText(kind: AdminNoticeKind, createdAt: number, timeZone?: string): string {
  const date = new Date(createdAt * 1000);
  const day = date.toLocaleDateString("de-DE", { day: "numeric", month: "long", year: "numeric", timeZone });
  const time = date.toLocaleTimeString("de-DE", { hour: "2-digit", minute: "2-digit", timeZone });
  return `Am ${day} um ${time} Uhr hat eine Administratorin oder ein Administrator ${actions[kind]}.`;
}

/** Whether the current privacy notice still needs the teacher's acknowledgement. */
export function privacyPending(notices: AccountNotices | null): boolean {
  return !!notices && notices.privacy.acknowledged_at === null;
}

export function privacyPrompt(notices: AccountNotices): string {
  return notices.privacy.previously_acknowledged
    ? "Die Datenschutzhinweise wurden aktualisiert. Bitte lies die neue Fassung und bestätige sie."
    : "Bitte lies die Datenschutzhinweise und bestätige, dass du sie zur Kenntnis genommen hast.";
}

/** Hint shown next to free-text fields about pupils (Art. 9 GDPR). */
export const freeTextHint =
  "Bitte nur festhalten, was für den Unterricht nötig ist. Gesundheitsdaten und andere sensible Angaben nur, wenn unbedingt erforderlich.";
