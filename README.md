# Tamara

Tamara helps teachers manage classrooms and follow students' learning development. This first feature implements the supplied Bremen mathematics development overview directly, using a Rust/Axum backend, SQLite, and a Svelte 5 frontend.

## Run locally

Prerequisites: Rust 1.96+, Node.js 22.12+ (or 24+), and pnpm 11.8.

```sh
pnpm --dir frontend install --frozen-lockfile
pnpm --dir frontend build
cargo run
```

Open **http://127.0.0.1:3000**. SQLite is created at `data/tamara.sqlite`; migrations run automatically. Run commands from the repository root.

On an empty database, the server prints a one-time **setup token** to its terminal. Choose “Konto erstellen” and enter it to create the first administrator. The setup token stops working as soon as the first account exists. You can supply `TAMARA_SETUP_TOKEN` (at least 24 characters) instead of generating a new token on each start before setup.

The administrator opens **Registrierungscodes** to issue invitations. Registrations cannot proceed without a valid code. New teachers are regular users, with access only to their own or explicitly shared classrooms.

- **Einmalig** codes (the default) create exactly one account. Give the code privately to the intended teacher.
- **Mehrfach verwendbar** codes onboard several teachers, e.g. a whole staff, with one code. An optional maximum limits the number of registrations (1–1000); without one the code works until it expires or is revoked.
- Every code has a validity window: **Gültig ab** (default now) and **Gültig bis** (default seven days later). A code works from its start (inclusive) until its end (exclusive). The window lasts at most 90 days and starts at most 90 days ahead.
- The full code is shown only once, right after creation, together with a join link (`/register#code=…`) that opens registration with the code filled in. The code travels in the URL fragment, which browsers do not send to the server or proxies, and is removed from the address bar when the page loads. Reusable codes have 140 random bits, written as seven groups of four characters (Crockford base32, e.g. `7KQ3-…`); typing ignores case, spaces and dashes. Single-use codes keep their 64-character hexadecimal form. Only SHA-256 hashes of codes are stored.
- The list shows each code's label, type, validity, registrations/maximum and precise status (noch nicht gültig, gültig, abgelaufen, widerrufen, aufgebraucht). **Konten anzeigen** lists who registered with the code and when. Each registration is recorded separately; if that account is later deleted, the record stays as “Gelöschtes Konto”.
- Valid and not-yet-used-up codes of both types can be revoked. Accounts already created with a code are unaffected.

Registration rejects unknown, not-yet-valid, expired, revoked and used-up codes with one generic message, so callers cannot tell these states apart. Redemption counts uses inside an immediate transaction, so concurrent registrations cannot exceed a code's maximum. Registration attempts are throttled in memory: 20 per client address (successful registrations are not counted, so many teachers can join from one school network) and 60 per code across all addresses, each per ten minutes, in addition to the per-email limit. IPv6 clients are grouped by /64 network. Behind a reverse proxy, set `TAMARA_CLIENT_IP_HEADER` so the limit applies per client rather than to the proxy.

Tokens issued before migration `0016_join_codes.sql` become single-use codes valid from their creation until their previous expiry, with existing redemptions carried over.

For development with frontend hot reload, run `cargo run` and `pnpm --dir frontend dev` in two terminals. Vite proxies `/api` to the Rust server. For a single command, use `./scripts/dev.sh`.

## Docker

```sh
docker compose up --build -d
docker compose logs tamara
```

Open **http://localhost:3000**. On a fresh database, the logs contain the setup token for creating the first administrator. The named `tamara-data` volume preserves the SQLite database when the container is replaced. `docker compose down` keeps that volume; `docker compose down --volumes` deletes it.

The image builds the frontend with pnpm and the backend with Cargo in separate build stages. Its runtime contains the Rust executable, compiled frontend, and embedded-font license. A single Rust process serves the API, HTML, JavaScript, and CSS; no Node server or reverse proxy is required. Frontend routes return the app shell, while unknown API routes and missing bundles remain 404 responses.

Without Compose:

```sh
docker build -t tamara:local .
docker run -d --name tamara -p 3000:3000 -v tamara-data:/data tamara:local
docker logs tamara
```

The container listens on `0.0.0.0:3000`, uses `/data/tamara.sqlite`, and runs as UID/GID `10001:10001`. When using a host directory instead of a named volume, make it writable by that UID. Configuration variables below can be supplied with `docker run --env`. `docker stop` sends SIGTERM and the server finishes in-flight requests before exiting.

## Class workspaces and navigation

The **Dashboard** opens with the current or next scheduled lesson, today's timetable, four fixed quick actions, important tasks and a class overview. **Kalender** provides the week/day timetable and the selected lesson's planning details. Both use the teacher's own schedule and hide the sidebar class selector; the current or selected lesson supplies the class context. The class selector appears in class-specific areas and selects the class for **Klassen**, **Notizen**, **Leistungen**, **Aufgaben**, **Materialien**, and settings. **Klassen** also contains attendance; **Leistungen** separates lesson performances from the existing **Lernentwicklung**; **Aufgaben** separates class tasks from homework. Existing class work-area URLs remain valid.

Work areas have URLs such as `/classes/{class-id}/homework?tab=open`. Refresh, direct links, and browser Back/Forward restore the class and work area. Homework's tab and subject filter are also reflected in its URL.

Manage the class roster under **Kinder**, and its subjects and sharing under **Klasseneinstellungen**. View modes, dates, grading periods, homework tabs, and subject filters remain within their respective pages.

## Parent–teacher conferences

**Elterngespräche** is a personal area across all accessible classes, separate from general **Konferenzen**. Create a meeting by choosing a pupil and date; it has no subject or lesson association. The list groups meetings by day, newest first, with counts of meetings, distinct pupils and attending parents/guardians. Search by pupil name across dates; filtered daily counts describe the matching meetings. Duplicate pupil names remain separate records, with class names for context.

Record actual attendees with one name per line. Each meeting has one autosaved note, a save/retry button and session-only note history. Unsaved edits remain in memory across navigation and clear on logout; no pupil notes are stored in browser storage. Leaving the browser with unsaved edits triggers a warning.

Upload any document type up to 10 MB per file, download it privately, or remove it. Downloads always use attachment disposition and an opaque binary content type. Optionally capture the pupil's **Lernentwicklung** for a selected assessment period: the snapshot includes competency labels, affirmative and negative ratings, unassessed competencies, achievement dates, period name and school year. It is read-only and independent of later assessment or period edits/deletion. Explicitly remove it before taking a replacement.

Meetings and their documents are private to their creator and require continuing access to the pupil's class. Removing class sharing blocks access immediately. Deleting a meeting removes its documents; deleting its pupil/class or creator cascades to the meeting. Migration **0012_parent_conferences.sql** adds separate tables without changing general conferences or assessment data.

## Pupil history

**Klassen → Kinder** opens with **Klassenentwicklung**: a class performance chart, subject and date filters, and a per-pupil summary with links to each child's detail view. Each chart point averages the recorded pupil ratings for one lesson; subjects have separate lines. Unrated pupils do not count as zero. Expand the lesson table to see each point's average and number of rated children. The set of rated pupils can vary between lessons. The pupil summary includes rating counts and averages, the last assessment date, homework submissions for assignments due before today, and recent missing homework. Subject and date filters apply to both performance and homework summaries (homework uses its due date).

Under **Klassen → Kinder**, select a pupil’s name or **Verlauf** to open their detail view. The performance development chart shows recorded lesson ratings (1–4) over time, with a separate line for each subject. Filter by subject to focus both the chart and histories. The table below the chart retains every rating and observation; missing ratings are not treated as zero. Homework history includes all assignments actually assigned to the pupil, submission dates, quality and notes, including closed assignments.

The pupil list and detail view flag assignments that remain unsubmitted and were due in the 14 calendar days before today. Assignments due today or later, older outstanding work, and homework never assigned to that pupil do not contribute to this recent warning. Older outstanding work remains visible in the full history. The detail URL includes the pupil ID and supports refresh and browser Back/Forward. Existing class sharing permissions also protect the history API (`GET /api/classrooms/{class}/pupil-history`).

## Timetable and lesson workflow

Add a lesson under **Kalender → Stunde hinzufügen**. Class, subject, date, start and end are required. A missing class or subject can be created inline. Subjects remain class-specific. Room, topic and learning goals are optional. A weekly repeat creates dated lessons through the selected end date, up to one year. Overlaps in the teacher's schedule are rejected atomically, including overlaps later in a series.

The week and day views have a continuous time axis, including empty days. Click a free quarter-hour or drag a range to prefill a new lesson. Drag a lesson to another day/time, or drag its lower edge to change its duration; these edits affect only that dated lesson and preserve its planning details. Overlaps are rejected and the original position is restored. Select a lesson and choose **Stunde danach** to prefill a consecutive lesson with the same class. Keyboard users can navigate free times with arrow keys and Enter, move lessons with the grip's arrow keys, or resize using the lower grip's up/down keys. Escape cancels an active drag.

Select a timetable entry to edit that individual lesson, including its date, times, room, topic, goals and cancellation status. Other occurrences and existing records stay intact. The schedule owner can cancel a series starting on a future day; lessons with notes or performances are preserved. Shared class editors can view and edit the class's dated lessons through **Leistungen**, but another teacher's timetable does not appear on their personal dashboard.

The dashboard's suggested action uses local lesson times: prepare before the lesson, attendance during the first 20 minutes while entries are missing, notes afterward, and performance capture in the last five minutes (which takes priority for short lessons). Completed attendance advances the suggestion early. The four quick actions stay fixed and available. Without a current or upcoming lesson, attendance, notes and materials ask which class to use; performance capture opens the calendar to select a dated lesson. Daily attendance still stores one entry per class, date and pupil; starting from a lesson supplies that lesson's date. Notes retain their keyboard workflow and can optionally reference a lesson.

**Leistung erfassen** records a rating from 1–4 and an optional observation of up to 500 characters for each pupil in a specific dated lesson. Keys 1–4 select a rating; Enter saves and advances; Shift+Enter inserts a line break. Skipped pupils remain unrecorded, and saved ratings can be reviewed or corrected. These records do not modify competency assessments or their assessment periods.

Find saved ratings under **Leistungen → Unterrichtsleistungen**. The history defaults to all recorded lessons in the selected class, newest first, with subject and date-range filters. Selecting a lesson shows every pupil's rating and observation, including explicitly unrecorded pupils. Search by pupil name or show only rated pupils. **Bearbeiten** opens that pupil directly and saves the correction without advancing through the class. **Leistungen ansehen** in lesson details or the capture dialog opens the same overview. No date filter is applied by default, so older records remain discoverable.

## Class tasks and materials

Under **Aufgaben → Klassenaufgaben**, create a task to complete once or for each pupil. A due date, description and lesson association are optional. Per-pupil tasks snapshot the current roster; later additions do not change the assigned list. Each pupil's completion can be corrected independently. Editing preserves the task's completion mode and lesson association; completed tasks remain in history. Lesson-linked tasks also appear in the lesson preparation checklist. Homework retains its existing separate workflow.

**Materialien** lists the class's existing homework PDF worksheets, with search, private downloads and copyable links. The selected lesson narrows its materials to that subject. Links require classroom access; copying a link does not change sharing permissions.

## Teaching data migration

Migration **0007_teaching.sql** is additive: it creates timetable, dated lesson, performance and task tables, and adds a nullable `lesson_id` to pupil notes. It does not delete or rewrite existing notes, attendance, homework, worksheets, rosters or competency assessments. Existing notes have no lesson association. New users start with an empty timetable; existing class subjects are reused. The legacy APIs and class URLs are preserved.

As with other SQLx migrations, an older application binary may refuse to open a database containing a newer migration. Use a pre-upgrade database backup when rolling the application back; there is no automatic down migration. The migration is covered by a test that upgrades the old schema with existing notes, attendance, submissions and worksheet bytes. See [the entity relationship diagram](docs/teaching-data-model.md).

## Teaching workflow

1. Create a classroom with a name and school year.
2. Add students, one name per line. Student IDs keep children with identical names distinct.
3. Create a named grading period. Start empty or copy any period in the same classroom. Copying takes an independent snapshot of both affirmative and negative assessments; unassessed entries stay unassessed.
4. Edit in **Einzelkind**, **Klassenübersicht**, or **Nach Kompetenz**. All three modes update the same records and save automatically. In the competency view, select students and apply a status to the selection, or grade individual students directly. Unselected students are unchanged.
5. Filter by competency section, school grade, development level, or search text. The grade filter follows the overlapping ranges on PDF page 3: grade 1 = stages 01–04, grade 2 = 03–06, grade 3 = 05–08, grade 4 = 07–10. The exact-stage filter narrows within that range; choose all grades to include Basis. Changing topics preserves the selected grade. Topics are grouped by domain in the dropdown. All three editing views retain the PDF’s blue topic hierarchy, competency symbols, source order, and light/dark gray target-stage bands. The classroom matrix paginates competencies and scrolls horizontally.
6. Export a student's PDF from the individual view, or choose **Alle PDFs als ZIP** beside the period selector to export the whole class for that period. The ZIP includes one PDF for every child, including children without assessments. Numbered, sanitized filenames keep duplicate names distinct. The roster and assessments are read together as a snapshot. The original 20-page document is retained, affirmative assessments get crosses beside their statements, and the cover receives the student name, school year, and grading-period name.

Each **Erreicht** assessment stores an `achieved_on` observation date independently of its last edit time. It defaults to the teacher’s local date in the UI (UTC date for API callers that omit it), appears in all three editing views, and can be adjusted for earlier observations. Saving an already achieved competency preserves its date; copying a period preserves dates as an independent snapshot. Switching to **Noch nicht** or **Nicht beurteilt** clears the reached date in that period. Existing affirmative assessments are backfilled from their last saved timestamp, the only historical date available.

Statuses are **Erreicht** (`yes`), **Noch nicht** (`no`), and **Nicht beurteilt** (no assessment row). The latter two remain distinct in SQLite and both leave the printed form blank. The reference form provides no separate mark for a negative or unassessed result.

The classroom creator is its owner. Under **Klasseneinstellungen → Freigaben verwalten**, they can share with another registered teacher by email or revoke access. Collaborators can edit students, periods, and assessments. Only the owner can change membership or delete students. Deleting a student requires confirmation and removes that student's assessments across every period in that classroom, notes, attendance, and homework submission records. Renaming a student applies across all periods and features.

## Notes

Open **Notizen** to keep a dated, plain-text list of observations for each child. Notes are shown newest first, with a search across note text and child names and a filter for an individual child. Notes can be edited or deleted; editing preserves the original creation date. **Aktualisieren** retrieves another teacher's changes.

For quick capture from any class work area:

1. Press **N** (outside a text field or another dialog), or choose **Neue Notiz** in the notes overview.
2. The child search is focused immediately. Type a name; the first match is selected automatically. Use **↑/↓** to choose another match and **Enter** to open the note editor.
3. Type the note, then press **Enter** to save and return to the overview, ready for **N** again. **Shift+Enter** inserts a line break. **Escape** cancels the dialog.

Notes are stored in SQLite independently of grading periods. They follow the child's ID through renaming, distinguish duplicate names, and are removed when the child is deleted. Class owners and shared editors can manage all notes in their class; revoked access applies to subsequent requests. Dates include a creation timestamp displayed in the browser's local time.

API: `GET/POST /api/classrooms/{class}/notes`, with `{"student_id":"…","content":"…"}` for creation; `PATCH/DELETE /api/classrooms/{class}/notes/{note}`, with `{"content":"…"}` for editing. Content is plain text, 1–10000 characters after trimming, with line breaks allowed.

## Attendance

Select a class, then open **Anwesenheit**. Attendance is independent of mathematics grading periods and defaults to the teacher's local date.

- **Kind für Kind** shows each pupil with **Anwesend** and **Abwesend** buttons. Each choice saves before advancing. Teachers can skip a pupil, go back to correct a choice, and resume unrecorded pupils. The summary distinguishes present, absent, and still open.
- **Kalender & Liste** provides a month calendar and date input for historical entries and corrections. Each pupil has present and absent checkboxes. Selecting one replaces the other; removing the selected checkmark clears the entry. Changes save automatically. Both views use the same daily records.

Attendance stores one record per class, date, and student ID, including who last saved it and when. Unrecorded pupils are distinct from absent pupils. Duplicate names remain separate. Class owners and shared editors can read and edit attendance; access revocation applies immediately to subsequent requests. Renaming a pupil preserves records; deleting one removes their attendance across all dates along with their assessments. Concurrent edits use the last saved value; reload to retrieve another teacher's changes.

The API supports `GET /api/classrooms/{class}/attendance/{YYYY-MM-DD}` and `PATCH` at the same path with `{"changes":[{"student_id":"…","status":"present"}]}`. Status is `present`, `absent`, or `null` to clear. Dates are validated calendar dates; invalid batches are rejected atomically.

## Homework

1. Add the class's subjects under **Klasseneinstellungen → Fächer**. Subjects can be renamed; a subject used by any homework cannot be removed, preserving the history.
2. Open **Hausaufgaben** and choose **Hausaufgabe erstellen**. Select a subject, enter a title and due date, and optionally add a description and a PDF worksheet (up to 10 MB). Existing entries can be edited, and worksheets can be added, replaced, downloaded, or removed.
3. **Offen** shows active homework across all subjects, ordered by due date. Filter to a single subject as needed. Past-due homework stays open and is labelled **Überfällig**.
4. Open an assignment and check each pupil who has handed it in, or mark all remaining pupils at once. Each pupil also has a **Qualität** dropdown: **alles richtig**, **teilweise korrekt**, **fehlt**, or **alles falsch**. A quality other than **fehlt** also marks the homework as handed in; **fehlt** clears the submission. **Nicht bewertet** clears only the quality. Changes save automatically. Duplicate names remain separate through pupil IDs.
5. The final submission automatically closes the assignment and moves it into **Verlauf**. **Manuell abschließen** also closes an assignment with outstanding submissions; those remain visible in its history. **Wieder öffnen** reopens a manually closed assignment with outstanding submissions.
6. Choose **Notiz hinzufügen** beside a pupil to write a note for that child and assignment in a dialog. Short notes appear in full below the pupil; longer notes show a preview and **Notiz öffnen**. The dialog always contains the complete text for reading or editing. **Speichern** saves the note; **Abbrechen** or Escape discards edits. Clear the text and save to remove it. Notes can also be edited in history and do not change submission status or quality.

The assigned pupil list is a snapshot of the roster when the homework is created. Adding pupils later does not change existing assignments. Renaming a pupil preserves the assignment; deleting one removes their submission and recalculates automatic completion for the remaining assigned pupils. Homework requires at least one pupil at creation. An assignment without remaining pupils can still be closed manually.

History retains assignment details, due dates, worksheets, and per-pupil submission dates and quality. Quality can be changed in both open assignments and history. Existing submissions remain ungraded after upgrading. Correcting a submission in an automatically closed assignment reopens it if a pupil is now outstanding. Manual closures remain closed when submissions are corrected.

Class owners and shared editors can manage subjects, homework, worksheets, and submissions. Access checks also protect PDF downloads, and revoked sharing applies to subsequent requests. Submission batches and automatic closure are saved in one write transaction. Worksheets are private SQLite blobs rather than public files, so existing database backups include them.

The homework API is independent of mathematics grading periods:

- `GET/POST /api/classrooms/{class}/subjects`; `PATCH/DELETE /subjects/{subject}` under the same class.
- `GET/POST /api/classrooms/{class}/homework`; `GET/PATCH /homework/{homework}` under the same class. Creation/editing accepts `subject_id`, `title`, `description`, and `due_date` (`YYYY-MM-DD`).
- `PATCH …/homework/{homework}/submissions` accepts `{"changes":[{"student_id":"…","handed_in":true}]}` and/or `quality`: `all_correct`, `partially_correct`, `missing`, `all_incorrect`, or `null` to clear the quality. Omitting `quality` preserves it unless the submission status changes incompatibly. A quality automatically sets the submission status; contradictory status/quality pairs are rejected atomically. Clearing quality alone preserves the submission date.
- The same endpoint accepts `{"changes":[{"student_id":"…","note":"Übertrag üben"}]}`. Notes are plain text with up to 10000 characters after trimming. Omit `note` to preserve it; send an empty string to clear it. Notes are scoped to the assigned pupil and homework, independently of general pupil notes. Existing assignments receive empty notes during migration. Inline previews collapse whitespace and truncate after 140 characters; the dialog retains the original line breaks and full text.
- `PATCH …/homework/{homework}/closure` accepts `{"closed":true}` (manual close) or `false` (reopen when submissions remain outstanding).
- `GET/PUT/DELETE …/homework/{homework}/worksheet`; upload raw PDF bytes with `PUT …/worksheet?name=worksheet.pdf`. The 10 MB body limit applies only to worksheet routes; other API requests retain their 1 MB limit.

## The mathematics form

The PDF at the repository root is embedded in the Rust executable, together with `backend/criteria.json`. The checked-in catalog contains **354 criteria** across **10 sections**, on pages **5–16**, retaining the source wording and levels Basis–10.

Each criterion includes an ID, domain, section, level, symbol, source background band (`white`, `light`, or `dark`), and a mark location. Gray target stages follow the PDF (03, 05, 07, 09); their backgrounds are extracted from the actual PDF drawings. Coordinates use **PDF points from the top-left corner**, pages are **1-based**, and the exporter converts the y coordinate to the PDF bottom-left coordinate system. Crosses are drawn in the gap between the strand symbol and statement. The `math_criteria` SQLite table also stores this mapping. The source SHA-256 is recorded in the catalog and checked by a Rust test. The original template is never overwritten.

The form is intentionally specific to this feature. Core account, classroom, and period tables are separate from `math_criteria` and `math_assessments` so future tools can have their own data models.

To regenerate the catalog after an intentional change to the template:

```sh
python3 -m venv .venv
.venv/bin/pip install 'PyMuPDF==2.0'
.venv/bin/python scripts/extract_criteria.py
```

Review the generated labels, levels, and rendered cross positions before changing a deployed catalog. Existing IDs are page/row based: changing the template's row order requires an explicit data migration. The extractor is a development utility; the server has no Python dependency. DejaVu Sans is embedded for cover text; its license is included in `backend/assets`. PDF text uses that font's glyph coverage; full complex-script shaping and unsupported glyph fallback are not implemented.

## Configuration

| Variable | Default | Purpose |
| --- | --- | --- |
| `DATABASE_URL` | `sqlite:data/tamara.sqlite` | SQLite file; foreign keys, WAL, `secure_delete` and a busy timeout are enabled. |
| `TAMARA_BIND` | `127.0.0.1:3000` | HTTP bind address. |
| `TAMARA_SETUP_TOKEN` | Generated and printed on first run | Initial admin setup only; at least 24 characters. |
| `TAMARA_FRONTEND_DIR` | `frontend/dist` | Built frontend directory. |
| `TAMARA_RETENTION_MONTHS` | `12` | Months after the end of a class's school year until it is deleted automatically; `0` disables automatic deletion. Whole numbers 0–1200; anything else stops startup. |
| `TAMARA_SECRET_KEY` | Generated into `<database>.secret-key` | 32-byte key (64 hex digits or base64) that encrypts two-factor secrets. See below. |
| `TAMARA_REQUIRE_2FA` | unset | `1` requires two-factor authentication for every account, regardless of the administrator setting. |
| `TAMARA_CLIENT_IP_HEADER` | Unset (TCP peer address) | Header with the client address set by your reverse proxy, e.g. `X-Forwarded-For` (its last entry is used) or `X-Real-IP`. Only for registration throttling; set it only if the proxy overwrites or appends this header, since clients can otherwise forge it. |
| `TAMARA_PRIVACY_FILE` | Built-in template | Markdown file with the school's privacy notice (**Datenschutzhinweise**). See [Privacy notices](#privacy-notices). |
| `TAMARA_IMPRINT_FILE` | Built-in template | Markdown file with the imprint (**Impressum**). |
| `TAMARA_LOG_READS` | `on` | `on`/`off`: log `pupil_data_read` security events. Other values stop startup. |
| `RUST_LOG` | `tamara=info,tower_http=info` | Logging filter. |
| `TAMARA_BACKUP_RECIPIENTS` | None (backups disabled) | One or more age X25519 public keys (`age1…`), separated by commas or newlines. Backups are encrypted to every key. |
| `TAMARA_BACKUP_RECIPIENTS_FILE` | None | Alternative to the previous variable: path to an age recipients file (one key per line, `#` comments allowed). Setting both is an error. |
| `TAMARA_BACKUP_ALLOW_UNENCRYPTED` | `0` | `1` writes **unencrypted** `.zip` backups when no recipient is configured. Local development only, never in production. |
| `TAMARA_BACKUP_RETENTION_DAYS` | `7` | Days to keep nightly archives (1–3650). |
| `TAMARA_MANUAL_BACKUP_RETENTION_DAYS` | `30` | Days to keep manually created archives (1–3650). |

Invalid backup settings (a malformed key, a private key instead of a public one, an unreadable recipients file, a retention outside the range) stop the server at startup.

Passwords use Argon2id. Sessions use random opaque tokens, stored hashed, with Secure/HttpOnly/SameSite=Strict cookies and seven-day expiry. State-changing API calls require `X-Tamara-Request: 1`; there is no cross-origin API access. Sharing checks also guard PDF exports. Bulk grading and period copies are transactional; invitation redemption is serialized with an immediate transaction. Login attempts are throttled per email in memory; registration attempts per email, client address and code.

**Secret key.** TOTP secrets are encrypted at rest with XChaCha20-Poly1305 using `TAMARA_SECRET_KEY` (generate one with `openssl rand -hex 32`). If the variable is unset, the first start generates a key into a file beside the database, readable only by its owner (mode `0600`): `data/tamara.sqlite.secret-key` locally, `/data/tamara.sqlite.secret-key` in the container volume. The server logs where it is. **Back up this key separately from the database.** Database backups (including **Datenbank sichern** archives) do not contain it, and without the key accounts with two-factor authentication cannot sign in; an administrator must then reset their 2FA. Keep the key and the database backups in different places, so a stolen backup alone does not reveal TOTP secrets. Changing or losing the key has the same effect as losing it; key rotation is not implemented. A malformed `TAMARA_SECRET_KEY` or key file stops the server at startup.

For deployment, use HTTPS (mandatory for remote deployments), a private terminal/log for initial setup, and persistent storage for the SQLite database. Email delivery, moving students between classes, and live synchronization between browsers are outside this first version. Concurrent edits to the same assessment use the last saved value; reloading a classroom retrieves other teachers' changes.

Session cookies always use `Secure`, including logout; `TAMARA_SECURE_COOKIES` is no longer used. Terminate HTTPS at your reverse proxy and keep the HTTP backend private. Local HTTP development relies on the browser’s localhost exception for Secure cookies.

Conference drafts and revision history are held only in memory for the current session and cleared on logout/session expiry. Closing or reloading the page discards unsubmitted changes. Startup deletes the legacy `tamara-conferences` IndexedDB database without reading it; close older tabs if they block deletion.

## Accounts, deletion and password recovery

The avatar and name in the top bar open the account menu: **Mein Konto**, **Konten verwalten** (administrators only) and **Abmelden**.

**Mein Konto** is the same for every teacher. It changes the login email address and the password, and deletes the own account. Both changes require the current password. A new email address must not belong to another account; the current session stays signed in. Changing the password signs out all other sessions and voids any pending reset link. There is no confirmation email, since email delivery is not implemented.

**Administration → Konten verwalten** (`/accounts`) is a page listing registered accounts with role, two-factor status, owned-class count and registration date. It can be searched by name or email, filtered by role and sorted by name or newest registration. Each account's **⋯** menu changes its login email, issues a password reset link, grants/revokes administrator rights or deletes the account. Administrators change their own email under **Mein Konto**, with their password. The last administrator cannot be deleted or demoted; appoint another administrator first.

Deletion requires the acting user's current password and a confirmation preview listing the target account's owned classes and pupil counts. It permanently removes the account, sessions, password reset tokens, private conference notes and all owned classes with their pupil records, worksheets, tasks, lessons and assessments, including classes shared with colleagues. Records in other teachers' classes remain, with the deleted account's author/schedule references set to null; this does not redact names typed into other people's free-text records. Registration codes issued by the deleted account are revoked; registration records keep the code but no longer reference the account. Code labels are free text and stay as written. Changes to the owned-class list invalidate the confirmation. All deletion writes commit or roll back together. Existing backup archives are not changed; deleted data remains in them until they expire (see [Database backups](#database-backups)).

Administrators issue a **Passwort zurücksetzen** link and pass it privately to the intended teacher. Links expire after one hour, work once, and replace any previous link for the account. Only SHA-256 token hashes are stored. The link carries its token in a URL fragment, which is removed from the address bar when the reset screen loads; it is not sent in a URL/query string to the proxy. Completing a reset revokes all account sessions and requires a fresh login. An old login that finishes concurrently cannot create a session with the superseded password. Email delivery is not implemented. If the only administrator loses access, recovery requires trusted server-operator intervention; there is no public reset-link issuance endpoint.

### Two-factor authentication (TOTP)

Under **Mein Konto → Zwei-Faktor-Anmeldung**, every teacher can add a second factor from an authenticator app (TOTP, RFC 6238: SHA-1, six digits, 30-second steps; issuer “Tamara”). There is no SMS or email factor. Setup requires the current password. The server generates a random 160-bit secret and shows it as a QR code, rendered locally as SVG, and as a base32 key for manual entry. 2FA only becomes active once a valid code from the app is confirmed. Tamara then shows ten one-time **recovery codes** once (80 random bits each; only SHA-256 hashes are stored), to copy or save as a text file. **Neue Wiederherstellungscodes** replaces all codes and requires the password and a current authenticator code. **Ausschalten** requires the password and an authenticator or recovery code; it is unavailable while 2FA is mandatory.

With 2FA, a correct password does not create a session. The login returns a random challenge (stored only hashed, in memory, valid for five minutes, usable once), and the second step accepts an authenticator code or an unused recovery code, which is then consumed. Codes from the previous, current or next 30-second step are accepted, and each step is accepted only once per account, so an observed code cannot be replayed. Each challenge allows five attempts, and each account ten second-factor attempts in ten minutes, across challenges. The session is created only if the password verified in the first step is still current, so a concurrent password reset still wins. Restarting the server discards pending challenges.

If a teacher loses their device and recovery codes, an administrator chooses **Zwei-Faktor-Anmeldung zurücksetzen …** in the account's **⋯** menu and confirms with their own password. Administrators reset only other accounts; their own 2FA is managed under **Mein Konto**. Check that the request really comes from the teacher. A **password reset link does not remove 2FA**: otherwise the administrator issuing the link would hold both factors. Account deletion removes the 2FA secret and recovery codes.

The **2FA für alle Konten verpflichtend** switch on **Konten verwalten** (stored in the database), or `TAMARA_REQUIRE_2FA=1`, makes 2FA mandatory. The administrator must have set up their own 2FA before turning the switch on. Accounts without 2FA can still sign in with their password, but then only reach the setup screen: every other API route responds `403` with `{"code": "two_factor_setup_required"}` until setup is complete. Of the routes that need a session, only `GET /api/auth/me`, logout and the `/api/auth/me/two-factor` routes stay available.

Migration `0015_totp.sql` adds `totp_credentials` (encrypted secret, activation time, last accepted time step), `totp_recovery_codes` (hashes, use time) and a `settings` table for the requirement.

Migration `0011_account_lifecycle.sql` rebuilds teacher-referencing tables to permit null attribution on deletion, preserving existing rows and indexes. Initialization runs migrations on one connection with foreign-key enforcement temporarily disabled, then restores enforcement before serving requests. An integrity check inside migration 0011 aborts the transaction on broken references. Make a pre-upgrade backup; rolling back the binary requires restoring that backup. Run one application instance during migration.

## Deletion and retention

Teachers can delete what they no longer need. All deletions are permanent, run in one transaction and leave usage statistics unchanged. Existing backup archives are not modified; they age out after their retention period (see [Database backups](#database-backups)).

- **Class** (**Klasseneinstellungen → Klasse löschen …**, owner only): a preview lists counts of everything that will be removed (no pupil names); deletion requires the current password and the pupil count from the preview (a changed roster returns 409). It removes the roster, sharing, periods and assessments, notes, attendance, subjects, homework with submissions and worksheets, timetable series, lessons with performances, class tasks, and the parent conferences of its pupils with their documents, including records written by shared editors. General conference notes (**Konferenzen**) belong to their author and only lose the class reference. API: `GET /api/classrooms/{class}/deletion`, `DELETE /api/classrooms/{class}` with `{"password":"…","student_count":2}`.
- **Assessment period** (× beside the period selector, owners and editors): removes the period and its assessments. Copies made from it keep their own assessments. Parent-conference snapshots are independent and stay. `DELETE /api/classrooms/{class}/periods/{period}`.
- **Homework** (**Löschen** in the assignment, owners and editors): removes the assignment with submissions, submission notes and worksheet. `DELETE /api/classrooms/{class}/homework/{homework}`.
- **Dated lesson** (**Diese Stunde löschen** in lesson details, owners and editors): removes the lesson and its performances. Pupil notes and class tasks that referenced it are kept without the lesson reference. Attendance is per class and day and is unaffected. When the last lesson of a weekly series is deleted, the series entry is removed too. `DELETE /api/lessons/{lesson}`.

**Automatic retention (storage limitation).** A class is deleted automatically `TAMARA_RETENTION_MONTHS` months after the end of its school year, which is 31 July of the school year's end year. The deletion date is 1 August of the end year plus that many months, so with the default `2025/26` is deleted on 2027-08-01. Recognized school years are `2025/26`, `2025/2026`, `2025-26`, `2025-2026` and `2025–26`, with optional spaces and an optional `Schuljahr`/`SJ` prefix; the end year must follow the start year. Anything else (for example `2025` or free text) is never deleted automatically and is listed for administrators instead. A class is never deleted sooner than 60 days after it was created or after migration `0014_data_lifecycle.sql` introduced retention, so existing installations and classes created for past school years always get a warning period first.

Within 60 days of the deletion date, owners and editors see a banner in the class's work areas; **Klasseneinstellungen** always shows the planned date. Administrators open **Administration → Aufbewahrung** (`/retention`, `GET /api/admin/retention`) to see classes due within 60 days (class name, school year, owner, pupil count and date; no pupil names) and classes whose school year is not recognized. There is no extension and no way to edit a class's school year; owners who need the data longer must export it before the deletion date.

A background job runs at startup and then hourly, beside the backup scheduler, and finishes a run in progress before shutdown. It deletes due classes (one transaction each, logged as `classroom_deleted` with `reason=retention`), expired sessions, expired password reset links (used links are already deleted on use) and unused invitations that expired or were revoked more than 30 days ago. Used invitations are kept because they record who invited whom. SQLite runs with `PRAGMA secure_delete=ON`, so deleted content is overwritten in the database file instead of remaining in free pages.

## Exports for data subject requests

Three exports support the school, as controller, with access and portability requests (Art. 15/20 GDPR) and the return of data at contract end (Art. 28(3)(g) GDPR). All of them read one consistent snapshot (a single SQLite read transaction), write the archive into a private staging directory and stream it to the browser. The staging directory lives beside the database (`data/tamara.sqlite.exports/`, mode `0700` on Unix, like the backup directory) and is removed as soon as the file is open for streaming, so finished exports never remain on disk. Leftovers of an interrupted process are removed by the next export after one hour. Each export is logged as a security event with opaque IDs only.

**Pupil: Klassen → Kinder → pupil → Datenauskunft exportieren** (`GET /api/classrooms/{class}/students/{student}/export`). Class owners and shared editors receive a ZIP with:

- `Zusammenfassung.html`: a printable, self-contained summary in German (no scripts, all values escaped). HTML was chosen over a generated PDF: the existing PDF tooling only overlays text on the fixed assessment template and has no layout, wrapping or table engine, while every recipient can open, print or save HTML as PDF. The assessment PDFs below remain the official form.
- `data.json` (`format: "tamara-pupil-export"`, version 1): roster entry, class, assessment periods, every competency assessment across periods (with labels, status and dates), attendance, lesson performances with observations, homework submissions with quality and notes, per-pupil class task completions, pupil notes, and parent conferences with attendees, notes, review snapshots and document metadata. Class-wide (“once”) tasks and homework worksheets are class material, not data about the child, and are not included. Teacher attribution IDs and other teachers' email addresses are omitted; parent conferences carry the name of the teacher who held them.
- `Lernentwicklung/NN-Mathematik-<period>.pdf`: the existing assessment PDF for every period of the class, including unassessed periods.
- `Elterngespraeche/NN-<date>/NN-<document>`: uploaded conference documents.

Archive entries and the download name use the same sanitized, numbered names as the class ZIP, so duplicate pupil or document names stay distinct and names cannot escape the archive.

Parent conferences are private to their creator in the UI. Answering an access request is nevertheless the school's duty and must be complete, so the **class owner's** export contains the parent conferences of **all** teachers about the pupil, including teachers who have since lost access to the class. This disclosure is logged separately (`parent_conferences_disclosed_in_export`, with the number of other teachers' conferences). A shared editor's export contains only their own parent conferences, is marked `"parent_conference_scope": "requester_only"`, and says so in the summary; a complete answer has to come from the class owner. Revoked sharing blocks the export immediately.

**Teacher: Mein Konto → Meine Daten exportieren** (`GET /api/auth/me/export`). A JSON file (`format: "tamara-account-export"`) with the teacher's own account (name, email, roles, registration time, `last_active_day`), class memberships and roles, timetable entries and own dated lessons, and invitations they created (without the token hash and without who redeemed them). It contains no pupil records and no other people's content. General conference notes (**Konferenzen**) are not part of it.

**School: Administration → Gesamtexport** (`POST /api/admin/export` with `{"password": "…"}`). Requires an administrator session, the mutation header and the administrator's current password (throttled like other confirmations). The ZIP contains `tables/<table>.json` for every database table (a JSON array, one object per row), binary contents such as worksheets and conference documents as files under `files/<table>/` (the row references them as `{"file": …, "size": …}`), `manifest.json` with columns and row counts, and `README.txt` describing the format. Rows are streamed from the database through a bounded channel into the ZIP writer; each table's JSON is buffered in a staging file, so memory use stays at about one row. Excluded are credential stores (`sessions`, `password_resets`, and any table whose name indicates sessions, secrets, TOTP, WebAuthn or recovery codes), every column whose name contains `hash`, `secret`, `token`, `totp`, `salt` or `seed` (e.g. `teachers.password_hash`, `registration_tokens.token_hash`), SQLx's migration bookkeeping and `teachers.last_active_day`, which only serves usage statistics. The archive is meant to be handed to the school; it contains personal data of children and teachers and should be stored and transferred encrypted. Importing it is not implemented.

## Security logging

Security events are emitted to the process log with target `tamara::security` (included in the default `tamara=info` filter). Events cover registration, successful/failed login, logout, two-factor events (`totp_enabled`, `totp_disabled`, `totp_reset_by_admin`, `second_factor_failed`, `recovery_code_used`, `recovery_codes_regenerated`, `two_factor_policy_changed`, `second_factor_challenge_issued`), denied/throttled requests, mutation-guard failures, successful API mutations, administrator changes, email/password changes, account deletion, class/period/homework/lesson deletion (manual and by retention), removal of expired credentials, reset-link issuance/completion, invitation creation (`invitation_created` with type and limit)/revocation/redemption (`invitation_redeemed` with code ID and new account ID), rejected registrations (`registration_rejected` with reason and, if known, code ID), sharing changes, manual backups, assessment PDF/ZIP exports, data exports (pupil, own account, school), privacy-notice acknowledgements and reads of pupil-level data. Account-specific events use opaque account IDs; generic mutation events record HTTP method, matched route template and status. Logs deliberately exclude passwords, raw session/invitation/reset/login-challenge tokens and join codes, TOTP secrets and codes, recovery codes, email addresses, pupil names and note contents. This is an operational security log, not an immutable record of every field edit.

`pupil_data_read` events record `actor_id`, `classroom_id` and the matched `route` template for: pupil history (`/api/classrooms/{class}/pupil-history`), the notes list (`/api/classrooms/{class}/notes`), the class workspace with competency assessments (`/api/classrooms/{class}/workspace`), attendance (`/api/classrooms/{class}/attendance/{date}`), homework detail with submissions (`/api/classrooms/{class}/homework/{homework}`), lesson performances shown in the performance overview (`/api/lessons/{lesson}/performances`), the parent-conference list (`/api/parent-conferences`, `classroom_id=-` because it spans classes), and parent-conference document lists and downloads. Exports keep their own `pupil_pdf_exported`/`classroom_zip_exported` events. Only successful reads are logged, after the access check; denied reads appear as `request_denied`. Set `TAMARA_LOG_READS=off` to disable these events, for example if the log volume is not acceptable; other security events stay on.

Keep application/proxy logs private, avoid logging request bodies or credentials, and configure rotation and retention at the deployment layer; Tamara writes to stdout/stderr and never deletes logs itself. A retention of **90 days** is recommended for security logs: long enough to investigate incidents, short enough to keep the personal data in them (account IDs, timestamps) proportionate (Art. 5(1)(e), Art. 32 GDPR). Record the chosen period in the privacy notice. `compose.yaml` limits Docker's `json-file` log to ten files of 20 MB each; this bounds size, not age, so adjust it to your traffic or forward logs to a collector (journald, Loki, syslog) that deletes entries after 90 days. Without Compose: `docker run --log-opt max-size=20m --log-opt max-file=10 …`.

## Privacy notices

The **Datenschutzhinweise** (`/datenschutz`) and **Impressum** (`/impressum`) pages are public. They are linked below the sign-in and registration forms, in the sidebar and in the account menu (opening a new tab so unsaved work stays intact).

Operators supply the texts as UTF-8 Markdown files through `TAMARA_PRIVACY_FILE` and `TAMARA_IMPRINT_FILE`; Docker deployments can mount them read-only (see the commented example in `compose.yaml`). Files are read once at startup; restart after editing them. A configured but unreadable file stops startup. Without a file, Tamara serves the built-in German templates [`backend/assets/privacy-default.md`](backend/assets/privacy-default.md) and [`backend/assets/imprint-default.md`](backend/assets/imprint-default.md), logs a warning at startup and labels the page as a template. The privacy template describes what Tamara stores, the session cookie and the absence of tracking and third-party resources; complete every **[bracketed placeholder]** (school as controller, operator/processor, data protection officer, legal bases, retention periods, supervisory authority) before production use.

The server renders a small Markdown subset (headings, paragraphs with their line breaks, lists, block quotes, rules, bold/italic, inline code and links) in [`backend/src/markdown.rs`](backend/src/markdown.rs). All text is HTML-escaped, so raw HTML such as `<script>` or `<img onerror>` is displayed as text. Links are kept only for `https:`, `http:`, `mailto:`, `tel:`, site-relative and `#` targets; anything else (e.g. `javascript:`) is reduced to its label.

**Acknowledgement.** Registration (including the first administrator's) requires ticking *„Ich habe die Datenschutzhinweise und Nutzungsbedingungen gelesen“*; the API rejects `POST /api/auth/register` without `"privacy_accepted": true`. An optional `privacy_version` must match the current version, otherwise the request is rejected with 409. Tamara stores the acknowledged version and time per teacher in `privacy_acknowledgements` (migration `0017_privacy.sql`). The version is the SHA-256 of the effective Markdown text, so any change to the text, including switching from the template to an operator file, creates a new version. Teachers who have not acknowledged the current version see the new text after signing in. They can postpone it and keep working with their data; a banner stays visible until they choose **Zur Kenntnis genommen**. Earlier acknowledgements are kept as a record. Existing accounts created before this migration are asked once after upgrading.

**Administrator actions.** When an administrator issues a password-reset link, changes a teacher's login email or grants/revokes administrator rights, the affected teacher sees *„Am … hat eine Administratorin oder ein Administrator …“* after their next sign-in until they dismiss it. Notices are written in the same transaction as the change, store only the kind of action and its time (no administrator identity; the security log has the acting account), are not created for an administrator's changes to their own account or for unchanged values, and are deleted with the account.

**Free text.** Pupil notes, lesson performance observations, homework notes and parent-conference notes and documents show a short reminder to record only what teaching requires and to avoid health data and other special categories (Art. 9 GDPR) unless necessary.

API: `GET /api/legal/privacy` and `GET /api/legal/imprint` (public) return `{version, html, is_default}`. `GET /api/auth/me/notices` returns the acknowledgement state and undismissed administrator notices; `PUT /api/auth/me/privacy` with `{"version":"…"}` acknowledges the current version; `DELETE /api/auth/me/notices/{id}` dismisses a notice.

## Database backups

Administrators can open **Administration → Datenbank sichern** and select **Sicherung erstellen**. The server takes a standalone `database.sqlite` snapshot of the entire database, including committed WAL data, using SQLite's `VACUUM INTO`, puts it in a ZIP and encrypts the ZIP with [age](https://age-encryption.org) to the configured public keys. The running application can continue to be used during the snapshot. The dialog also shows whether encryption is active, how many keys are configured, the retention periods and when the last automatic backup was written.

### Encryption

Archives are written as `*.zip.age` and encrypted to the X25519 public keys in `TAMARA_BACKUP_RECIPIENTS` (or `TAMARA_BACKUP_RECIPIENTS_FILE`). The server only knows public keys: it cannot decrypt its own backups, so a copy of the data volume or of the backup directory does not expose pupil data. Configure more than one key (for example one per responsible person, or a second key kept in a safe) so that losing one private key does not make backups unreadable.

The unencrypted snapshot and ZIP exist only briefly in a private `0700` staging directory (`.pending-…`) inside the backup directory. Encryption streams the ZIP into the age file, which is then published atomically by renaming; the staging directory is removed after success and after any error.

**Without a configured key, no backups are written.** The server logs a warning at startup and once for every skipped nightly backup, the backup dialog explains that backups are disabled, and `POST /api/admin/backups` answers `503`. For local development only, `TAMARA_BACKUP_ALLOW_UNENCRYPTED=1` writes unencrypted `.zip` archives instead; the server logs a warning at startup. Do not use it in production. If keys are configured, the opt-out has no effect.

Create a key pair on a trusted computer, not on the server ([age](https://github.com/FiloSottile/age) provides `age-keygen`):

```sh
age-keygen -o tamara-backup-key.txt
# Public key: age1…   (also printed with: age-keygen -y tamara-backup-key.txt)
```

Set the printed public key as `TAMARA_BACKUP_RECIPIENTS=age1…` (`compose.yaml` passes `TAMARA_BACKUP_RECIPIENTS` from the shell or an `.env` file into the container) and restart the server. Keep `tamara-backup-key.txt` offline, for example on an encrypted USB stick in the school's safe and in a password manager; never copy it to the server. Anyone with the private key and an archive can read the whole database.

### Restoring

Copy the archive from the server to the trusted computer that holds the private key, then:

```sh
age -d -i tamara-backup-key.txt backup.zip.age > backup.zip
unzip backup.zip   # extracts database.sqlite
```

Stop the server (`docker compose stop`), keep a copy of the current database, replace the database file (for example `data/tamara.sqlite`, or `/data/tamara.sqlite` in the Docker volume) with the extracted `database.sqlite`, delete any `tamara.sqlite-wal` and `tamara.sqlite-shm` files beside it, make sure the file belongs to the server user (UID `10001` in Docker), and start the server again. Restoring through the application is not implemented. Delete the decrypted `backup.zip` and `database.sqlite` copies from the trusted computer afterwards.

### Location and schedule

Archives live in a private directory beside the database: for `data/tamara.sqlite`, this is `data/tamara.sqlite.backups/`, with separate `manual/` and `automatic/` subdirectories. On Unix these directories are created with mode `0700`. This location is outside the frontend's served directory and remains in the persistent data volume in Docker. `POST /api/admin/backups` requires an administrator session and the mutation header, returns `204` after completion, and exposes no filenames or paths. `GET /api/admin/backups/status` (administrators only) returns `enabled`, `encrypted`, `recipients` (number of keys), `retention_days`, `manual_retention_days` and `last_automatic_backup` (Unix seconds or `null`). There is no backup listing or download API.

The backend creates one automatic backup per night at **02:00 UTC** while running, checking once a minute. On startup it catches up the latest missed nightly backup, rather than generating archives for every missed day. Stable nightly filenames avoid duplicates on restart. Failures are logged and retried after a minute. Shutdown waits for an in-progress nightly backup to finish.

### Retention

Each scheduled check removes:

- automatic archives (`automatic-<time>.zip.age`) older than `TAMARA_BACKUP_RETENTION_DAYS` (default 7), keeping at most that many. They are pruned only after the night's backup succeeded (or while backups are disabled), so failing backups do not delete the last good ones.
- manual archives (`manual-<time>-<id>.zip.age`) older than `TAMARA_MANUAL_BACKUP_RETENTION_DAYS` (default 30), also when the nightly backup fails.

Pruning only touches files matching these names, including older unencrypted `.zip` archives with the same names; other files in the backup directories are left alone. Retention runs only while the server is running.

**Deleted data stays in backups until they expire.** Deleting a pupil, class or account does not change existing archives. With the default settings, deleted data remains in automatic backups for up to 7 days and in manual backups for up to 30 days after deletion, i.e. **at most 30 days** (in general the larger of the two settings, plus the time the server was not running and any period in which nightly backups failed). Copies taken off the server are outside this retention and must be deleted by whoever holds them.

## Usage statistics

Administrators open **Administration → Nutzungsstatistik** (`/usage`) to see how Tamara is used across the whole school: active teachers, sign-ins, classes and pupils added, lessons planned, attendance lists, lesson performances recorded and corrected, notes written and edited, homework, hand-ins, quality ratings, worksheets, class tasks, assessment periods, competency assessments, and PDF/ZIP exports. Choose 7 days, 30 days, 12 weeks, 12 months, all counted days, or custom dates, and split the chart by day, week or month. Select a figure to chart it; the table under the chart lists every value.

The statistics hold no personal data. The `usage_counters` table stores one total per action per UTC day, with no teacher, class or pupil identifiers and no content. There is no per-teacher breakdown, and nothing is collected in the browser. Counting began when migration `0013` ran, so earlier records are not counted, and deleting a record does not reduce the counts. The application decides what to count, and the database only stores the totals. Each count is written in the same transaction as the action it describes, so counts can't drift from the data. Only real changes count: saving an unchanged rating or note, or completing an already completed task, adds nothing. Copying a period's assessments into a new period does not count as new work. Exports are counted when the file is generated. A teacher counts as active once per UTC day, on their first authenticated request. This is the only purpose of `teachers.last_active_day`. For weeks and months, the chart shows the average number of active teachers per day, because the same person active on several days can't be added up.

`GET /api/admin/usage?from=YYYY-MM-DD&until=YYYY-MM-DD&bucket=day|week|month` requires an administrator session. Both dates are optional. The range is limited to the days between the start of counting and today. Weeks start on Monday. Each period in the response includes its number of counted days.

## Checks

The backend's API, authentication, and database boundaries are described in [backend/README.md](backend/README.md).

```sh
pnpm --dir frontend check
pnpm --dir frontend build
cargo fmt --all --check
cargo test
```

The frontend uses TypeScript strict mode and `noUncheckedIndexedAccess`, including Svelte components and tests. API response types come from the runtime schemas in `frontend/src/models.ts`; consumed JSON responses and locally restored conference records are validated before use. Keep these schemas aligned with the Rust response models when changing endpoints. `pnpm --dir frontend test` also covers response validation, API errors, empty responses, and upload headers.

The Rust suite exercises the real Axum router without requiring a network listener: invitation issuance/revocation/expiry and concurrent redemption, reusable join codes (last remaining use under concurrency, validity-window boundaries, revocation, exhaustion, legacy tokens after migration, redemption records after account deletion, per-client and per-code throttling), admin permissions, cookies and authentication, classroom isolation and sharing revocation, tri-state grading, atomic bulk updates, independent period copies, student management, and PDF/period ZIP export, including duplicate names, safe filenames, unassessed students, selected-period marks, and sharing revocation. Homework coverage includes subject validation, roster snapshots, duplicate names, atomic submission batches, concurrent final submissions, automatic/manual closure and reopening, historical corrections, pupil deletion, PDF upload limits/replacement/download/removal, and sharing revocation. It also verifies HTML and asset serving, frontend route fallback, HEAD requests, and separate 404 behavior for API routes and assets. The PDF tests check the template hash, mapping, page count, and the pages receiving overlays.

The workflow test writes `output/pdf/qa-all-criteria.pdf`, a synthetic fully marked export for visual review. `scripts/smoke-test.py` additionally exercises a real HTTP server, restart persistence, and PDF validation when local sockets and Poppler's `pdfinfo` are available. It uses a disposable database and cleans up its server.

After building the image, run `python3 scripts/container-smoke-test.py tamara:local` to verify the compiled frontend, HTTP API, non-root runtime, graceful shutdown, and account/session/classroom persistence across container replacement. This uses and removes an isolated test container and volume. CI builds the Docker image and runs this check on every push.

The Svelte frontend uses TypeScript in components, shared modules, and tests. Run `pnpm --dir frontend check` for type checking, `pnpm --dir frontend test` for tests (Node 24), and `pnpm --dir frontend build` for a checked production build. The compiler currently permits implicit types for existing component state; strict mode is not enabled.
