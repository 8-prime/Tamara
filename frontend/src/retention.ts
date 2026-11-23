// Display helpers for classroom deletion and automatic retention.
import type { ClassroomDeletion } from "./models.ts";

/** Whole days from `today` until `date` (both `YYYY-MM-DD`, UTC calendar days). */
export function daysUntil(date: string, today: string): number {
  return Math.round((Date.parse(date + "T00:00:00Z") - Date.parse(today + "T00:00:00Z")) / 86_400_000);
}

export function formatDate(date: string): string {
  return new Date(date + "T12:00:00Z").toLocaleDateString("de-DE", { timeZone: "UTC" });
}

/** Text for the warning banner of a class within its retention warning period. */
export function retentionNotice(deletionOn: string, today: string): string {
  const days = daysUntil(deletionOn, today);
  const when =
    days <= 0 ? "in Kürze" : days === 1 ? "morgen" : `in ${days} Tagen`;
  return `Die Aufbewahrungsfrist dieser Klasse endet: Sie wird ${when} (am ${formatDate(deletionOn)}) automatisch mit allen Daten gelöscht.`;
}

function plural(count: number, one: string, many: string) {
  return `${count} ${count === 1 ? one : many}`;
}

/** Non-empty parts of a classroom deletion preview, in German. */
export function deletionSummary(d: ClassroomDeletion): string[] {
  const parts: [number, string, string][] = [
    [d.student_count, "Kind", "Kinder"],
    [d.period_count, "Beurteilungszeitraum", "Beurteilungszeiträume"],
    [d.assessment_count, "Kompetenzbewertung", "Kompetenzbewertungen"],
    [d.note_count, "Notiz", "Notizen"],
    [d.attendance_count, "Anwesenheitseintrag", "Anwesenheitseinträge"],
    [d.homework_count, "Hausaufgabe", "Hausaufgaben"],
    [d.worksheet_count, "Arbeitsblatt", "Arbeitsblätter"],
    [d.lesson_count, "Unterrichtsstunde", "Unterrichtsstunden"],
    [d.performance_count, "Unterrichtsleistung", "Unterrichtsleistungen"],
    [d.task_count, "Klassenaufgabe", "Klassenaufgaben"],
    [d.timetable_entry_count, "Stundenplanserie", "Stundenplanserien"],
    [d.parent_conference_count, "Elterngespräch", "Elterngespräche"],
  ];
  return parts.filter(([count]) => count > 0).map(([count, one, many]) => plural(count, one, many));
}
