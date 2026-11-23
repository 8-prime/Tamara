import { test } from "node:test";
import assert from "node:assert/strict";
import { daysUntil, deletionSummary, formatDate, retentionNotice } from "./retention.ts";

test("days are counted between calendar dates", () => {
  assert.equal(daysUntil("2027-08-01", "2027-06-02"), 60);
  assert.equal(daysUntil("2027-03-01", "2027-02-28"), 1);
  assert.equal(daysUntil("2027-01-01", "2027-01-02"), -1);
  assert.equal(formatDate("2027-08-01"), "1.8.2027");
});

test("the banner names the deletion date", () => {
  assert.match(retentionNotice("2027-08-01", "2027-06-02"), /in 60 Tagen \(am 1\.8\.2027\)/);
  assert.match(retentionNotice("2027-08-01", "2027-07-31"), /morgen/);
  assert.match(retentionNotice("2027-08-01", "2027-08-02"), /in Kürze/);
});

test("deletion previews list only non-empty records", () => {
  const empty = {
    id: "c", name: "4b", school_year: "2026/27", student_count: 0, teacher_count: 1,
    period_count: 0, assessment_count: 0, note_count: 0, attendance_count: 0,
    homework_count: 0, worksheet_count: 0, lesson_count: 0, performance_count: 0,
    task_count: 0, timetable_entry_count: 0, parent_conference_count: 0,
  };
  assert.deepEqual(deletionSummary(empty), []);
  assert.deepEqual(
    deletionSummary({ ...empty, student_count: 1, note_count: 3, parent_conference_count: 2 }),
    ["1 Kind", "3 Notizen", "2 Elterngespräche"],
  );
});
