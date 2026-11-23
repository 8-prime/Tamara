//! Reads for data subject requests (Art. 15/20 GDPR) and the full school export
//! at contract end (Art. 28(3)(g)). Every export reads one consistent snapshot:
//! a single SQLite read transaction. Rendering happens in `data_export.rs`.
use super::Database;
use crate::error::{Result, internal, missing};
use futures_util::TryStreamExt;
use serde_json::{Map, Value, json};
use sqlx::{Column, Row, TypeInfo, ValueRef, sqlite::SqliteRow};
use std::{collections::HashMap, path::PathBuf};
use tokio::sync::mpsc;

/// Whether the pupil export contains other teachers' parent conferences.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ConferenceScope {
    /// Class owner answering a data subject request for the school: every
    /// teacher's parent conferences about the pupil.
    AllTeachers,
    /// Shared editors: only their own parent conferences, as in the UI.
    RequesterOnly,
}

pub(crate) struct ConferenceDocument {
    pub(crate) id: String,
    pub(crate) conference_id: String,
    pub(crate) name: String,
    pub(crate) content: Vec<u8>,
}

pub(crate) struct PupilExport {
    pub(crate) name: String,
    pub(crate) school_year: String,
    /// Machine-readable record set; file references are added by the renderer.
    pub(crate) data: Value,
    /// Period id and name, in creation order, for the per-period PDFs.
    pub(crate) periods: Vec<(String, String)>,
    /// Affirmative criteria per period, for the assessment PDFs.
    pub(crate) marks: HashMap<String, Vec<String>>,
    pub(crate) documents: Vec<ConferenceDocument>,
    /// Parent conferences written by other teachers than the requester.
    pub(crate) foreign_conferences: usize,
}

/// One cell of an exported table row.
pub(crate) enum Cell {
    Json(Value),
    Blob(Vec<u8>),
}

/// Streamed contents of the full school export, in order: for every table a
/// `Table`, its `Row`s and an `EndTable`.
pub(crate) enum SchoolItem {
    Table { name: String, columns: Vec<String> },
    Row(Vec<(String, Cell)>),
    EndTable,
}

/// Tables that only hold credentials or authentication state. They are never
/// part of the school export.
const SECRET_TABLES: &[&str] = &["sessions", "password_resets"];
/// Table name fragments for credential stores added later (e.g. TOTP, WebAuthn).
const SECRET_TABLE_PARTS: &[&str] = &[
    "session",
    "password_reset",
    "secret",
    "totp",
    "recovery",
    "webauthn",
];
/// Column name fragments that denote secrets: password and token hashes, TOTP
/// seeds. `registration_tokens.token_hash` and `teachers.password_hash` match.
const SECRET_COLUMN_PARTS: &[&str] = &["hash", "secret", "totp", "token", "salt", "seed"];
/// Operational fields that are not school records. `last_active_day` only
/// serves usage statistics and is never exposed to administrators.
const OPERATIONAL_COLUMNS: &[(&str, &str)] = &[("teachers", "last_active_day")];

pub(crate) fn excluded_table(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with("sqlite_")
        || lower.starts_with("_sqlx")
        || SECRET_TABLES.contains(&lower.as_str())
        || SECRET_TABLE_PARTS.iter().any(|p| lower.contains(p))
}

pub(crate) fn excluded_column(table: &str, column: &str) -> bool {
    let lower = column.to_ascii_lowercase();
    SECRET_COLUMN_PARTS.iter().any(|p| lower.contains(p))
        || OPERATIONAL_COLUMNS
            .iter()
            .any(|(t, c)| t.eq_ignore_ascii_case(table) && c.eq_ignore_ascii_case(column))
}

fn quote(identifier: &str) -> String {
    format!("\"{}\"", identifier.replace('"', "\"\""))
}

/// Converts a row using SQLite's dynamic value types. Blobs are returned separately.
fn cells(row: &SqliteRow) -> Result<Vec<(String, Cell)>> {
    let mut cells = Vec::with_capacity(row.columns().len());
    for (index, column) in row.columns().iter().enumerate() {
        let raw = row.try_get_raw(index)?;
        let cell = if raw.is_null() {
            Cell::Json(Value::Null)
        } else {
            match raw.type_info().name() {
                "INTEGER" => Cell::Json(row.try_get_unchecked::<i64, _>(index)?.into()),
                "REAL" => Cell::Json(
                    serde_json::Number::from_f64(row.try_get_unchecked::<f64, _>(index)?)
                        .map_or(Value::Null, Value::Number),
                ),
                "BLOB" => Cell::Blob(row.try_get_unchecked::<Vec<u8>, _>(index)?),
                _ => Cell::Json(row.try_get_unchecked::<String, _>(index)?.into()),
            }
        };
        cells.push((column.name().to_owned(), cell));
    }
    Ok(cells)
}

fn object(row: &SqliteRow) -> Result<Value> {
    let mut map = Map::new();
    for (name, cell) in cells(row)? {
        match cell {
            Cell::Json(value) => map.insert(name, value),
            Cell::Blob(_) => return Err(internal("unexpected blob in record export")),
        };
    }
    Ok(Value::Object(map))
}

fn objects(rows: &[SqliteRow]) -> Result<Vec<Value>> {
    rows.iter().map(object).collect()
}

/// Columns containing JSON text are exported as JSON, not as strings.
fn parse_json_field(record: &mut Value, field: &str) -> Result<()> {
    if let Some(value) = record.get_mut(field)
        && let Some(text) = value.as_str()
    {
        *value = serde_json::from_str(text).map_err(internal)?;
    }
    Ok(())
}

impl Database {
    /// Base directory for temporary export files: a private directory beside the
    /// database file, or the system temp directory for in-memory databases.
    pub(crate) async fn export_base(&self) -> Result<(PathBuf, bool)> {
        let file: String =
            sqlx::query_scalar("SELECT file FROM pragma_database_list WHERE name='main'")
                .fetch_one(&self.pool)
                .await?;
        if file.is_empty() {
            return Ok((std::env::temp_dir(), false));
        }
        let mut directory = std::ffi::OsString::from(file);
        directory.push(".exports");
        Ok((directory.into(), true))
    }

    /// Every record about one pupil, read in one snapshot transaction.
    pub(crate) async fn pupil_export(
        &self,
        class: &str,
        student: &str,
        requester: &str,
        scope: ConferenceScope,
    ) -> Result<PupilExport> {
        let mut tx = self.pool.begin().await?;
        let pupil =
            sqlx::query("SELECT id,name,classroom_id FROM students WHERE id=? AND classroom_id=?")
                .bind(student)
                .bind(class)
                .fetch_optional(&mut *tx)
                .await?
                .ok_or_else(missing)?;
        let name: String = pupil.try_get("name")?;
        let classroom =
            sqlx::query("SELECT id,name,school_year,created_at FROM classrooms WHERE id=?")
                .bind(class)
                .fetch_one(&mut *tx)
                .await?;
        let school_year: String = classroom.try_get("school_year")?;
        let periods = sqlx::query(
            "SELECT id,name,created_at FROM periods WHERE classroom_id=? ORDER BY created_at,rowid",
        )
        .bind(class)
        .fetch_all(&mut *tx)
        .await?;
        let assessments = sqlx::query(
            "SELECT a.period_id,p.name period_name,a.criterion_id,c.domain,c.section,c.level,
             c.label,a.value,a.achieved_on,a.updated_at
             FROM math_assessments a JOIN periods p ON p.id=a.period_id
             JOIN math_criteria c ON c.id=a.criterion_id
             WHERE a.student_id=? AND a.classroom_id=?
             ORDER BY p.created_at,p.rowid,c.page,c.rowid",
        )
        .bind(student)
        .bind(class)
        .fetch_all(&mut *tx)
        .await?;
        let attendance = sqlx::query(
            "SELECT attendance_date date,status,updated_at FROM attendance
             WHERE student_id=? AND classroom_id=? ORDER BY attendance_date",
        )
        .bind(student)
        .bind(class)
        .fetch_all(&mut *tx)
        .await?;
        let performances = sqlx::query(
            "SELECT l.id lesson_id,l.lesson_date date,l.starts_at,l.ends_at,s.name subject,
             l.topic,p.rating,p.observation,p.updated_at
             FROM lesson_performances p JOIN lessons l ON l.id=p.lesson_id
             JOIN subjects s ON s.id=l.subject_id
             WHERE p.student_id=? AND p.classroom_id=?
             ORDER BY l.lesson_date,l.starts_at,l.id",
        )
        .bind(student)
        .bind(class)
        .fetch_all(&mut *tx)
        .await?;
        let homework = sqlx::query(
            "SELECT h.id homework_id,s.name subject,h.title,h.description,h.due_date,
             h.status homework_status,a.handed_in_at,a.quality,a.note
             FROM homework_submissions a JOIN homework h ON h.id=a.homework_id
             JOIN subjects s ON s.id=h.subject_id
             WHERE a.student_id=? AND a.classroom_id=?
             ORDER BY h.due_date,h.created_at,h.id",
        )
        .bind(student)
        .bind(class)
        .fetch_all(&mut *tx)
        .await?;
        // Only per-pupil tasks record anything about an individual child.
        let tasks = sqlx::query(
            "SELECT t.id task_id,t.title,t.description,t.due_date,tp.completed_at
             FROM class_task_pupils tp JOIN class_tasks t ON t.id=tp.task_id
             WHERE tp.student_id=? AND tp.classroom_id=?
             ORDER BY t.due_date IS NULL,t.due_date,t.created_at,t.id",
        )
        .bind(student)
        .bind(class)
        .fetch_all(&mut *tx)
        .await?;
        let notes = sqlx::query(
            "SELECT id,content,lesson_id,created_at,updated_at FROM student_notes
             WHERE student_id=? AND classroom_id=? ORDER BY created_at,id",
        )
        .bind(student)
        .bind(class)
        .fetch_all(&mut *tx)
        .await?;
        let own_only = scope == ConferenceScope::RequesterOnly;
        let conferences = sqlx::query(
            "SELECT p.id,t.name teacher_name,p.teacher_id=? own,p.date,p.content,p.attendees,
             p.review_snapshot,p.updated_at
             FROM parent_conferences p LEFT JOIN teachers t ON t.id=p.teacher_id
             WHERE p.student_id=? AND (?=0 OR p.teacher_id=?)
             ORDER BY p.date,p.rowid",
        )
        .bind(requester)
        .bind(student)
        .bind(own_only)
        .bind(requester)
        .fetch_all(&mut *tx)
        .await?;
        let document_rows = sqlx::query(
            "SELECT d.id,d.conference_id,d.name,d.content,length(d.content) size,d.created_at
             FROM parent_conference_documents d JOIN parent_conferences p ON p.id=d.conference_id
             WHERE p.student_id=? AND (?=0 OR p.teacher_id=?)
             ORDER BY d.created_at,d.rowid",
        )
        .bind(student)
        .bind(own_only)
        .bind(requester)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;

        let mut marks: HashMap<String, Vec<String>> = HashMap::new();
        for row in &assessments {
            if row.try_get::<String, _>("value")? == "yes" {
                marks
                    .entry(row.try_get("period_id")?)
                    .or_default()
                    .push(row.try_get("criterion_id")?);
            }
        }
        let mut documents = Vec::with_capacity(document_rows.len());
        let mut document_meta: HashMap<String, Vec<Value>> = HashMap::new();
        for row in document_rows {
            let document = ConferenceDocument {
                id: row.try_get("id")?,
                conference_id: row.try_get("conference_id")?,
                name: row.try_get("name")?,
                content: row.try_get("content")?,
            };
            document_meta
                .entry(document.conference_id.clone())
                .or_default()
                .push(json!({
                    "id": document.id,
                    "name": document.name,
                    "size": row.try_get::<i64, _>("size")?,
                    "created_at": row.try_get::<i64, _>("created_at")?,
                }));
            documents.push(document);
        }
        let mut foreign_conferences = 0;
        let mut conference_records = Vec::with_capacity(conferences.len());
        for row in &conferences {
            if !row.try_get::<bool, _>("own")? {
                foreign_conferences += 1;
            }
            let id: String = row.try_get("id")?;
            let mut record = json!({
                "id": id,
                "teacher_name": row.try_get::<Option<String>, _>("teacher_name")?,
                "date": row.try_get::<String, _>("date")?,
                "content": row.try_get::<String, _>("content")?,
                "attendees": row.try_get::<String, _>("attendees")?,
                "review_snapshot": row.try_get::<Option<String>, _>("review_snapshot")?,
                "updated_at": row.try_get::<i64, _>("updated_at")?,
                "documents": document_meta.remove(&id).unwrap_or_default(),
            });
            parse_json_field(&mut record, "attendees")?;
            parse_json_field(&mut record, "review_snapshot")?;
            conference_records.push(record);
        }
        let period_list = periods
            .iter()
            .map(|r| Ok((r.try_get("id")?, r.try_get("name")?)))
            .collect::<Result<Vec<(String, String)>>>()?;
        let data = json!({
            "format": "tamara-pupil-export",
            "version": 1,
            "generated_at": crate::util::now(),
            "parent_conference_scope": match scope {
                ConferenceScope::AllTeachers => "all_teachers",
                ConferenceScope::RequesterOnly => "requester_only",
            },
            "pupil": object(&pupil)?,
            "classroom": object(&classroom)?,
            "assessment_periods": objects(&periods)?,
            "competency_assessments": objects(&assessments)?,
            "attendance": objects(&attendance)?,
            "lesson_performances": objects(&performances)?,
            "homework_submissions": objects(&homework)?,
            "class_task_completions": objects(&tasks)?,
            "notes": objects(&notes)?,
            "parent_conferences": conference_records,
        });
        Ok(PupilExport {
            name,
            school_year,
            data,
            periods: period_list,
            marks,
            documents,
            foreign_conferences,
        })
    }

    /// A teacher's own account data, without other people's content.
    pub(crate) async fn account_export(&self, teacher: &str) -> Result<Value> {
        let mut tx = self.pool.begin().await?;
        let account = sqlx::query(
            "SELECT id,name,email,is_admin,created_at,last_active_day FROM teachers WHERE id=?",
        )
        .bind(teacher)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(missing)?;
        let memberships = sqlx::query(
            "SELECT c.id classroom_id,c.name classroom_name,c.school_year,m.role
             FROM classroom_teachers m JOIN classrooms c ON c.id=m.classroom_id
             WHERE m.teacher_id=? ORDER BY c.created_at,c.name,c.id",
        )
        .bind(teacher)
        .fetch_all(&mut *tx)
        .await?;
        let timetable = sqlx::query(
            "SELECT e.id,e.classroom_id,c.name classroom_name,s.name subject,e.weekday,
             e.starts_at,e.ends_at,e.room,e.valid_from,e.valid_until
             FROM timetable_entries e JOIN classrooms c ON c.id=e.classroom_id
             JOIN subjects s ON s.id=e.subject_id
             WHERE e.teacher_id=? ORDER BY e.valid_from,e.weekday,e.starts_at,e.id",
        )
        .bind(teacher)
        .fetch_all(&mut *tx)
        .await?;
        let lessons = sqlx::query(
            "SELECT l.id,l.timetable_entry_id,l.classroom_id,c.name classroom_name,s.name subject,
             l.lesson_date,l.starts_at,l.ends_at,l.room,l.topic,l.learning_goals,l.status,l.created_at
             FROM lessons l JOIN classrooms c ON c.id=l.classroom_id
             JOIN subjects s ON s.id=l.subject_id
             WHERE l.teacher_id=? ORDER BY l.lesson_date,l.starts_at,l.id",
        )
        .bind(teacher)
        .fetch_all(&mut *tx)
        .await?;
        // Redeemers are other people; only the invitation's own metadata is exported.
        let invitations = sqlx::query(
            "SELECT id,label,created_at,expires_at,used_at,revoked FROM registration_tokens
             WHERE created_by=? ORDER BY created_at,id",
        )
        .bind(teacher)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        let mut account = object(&account)?;
        account["is_admin"] = Value::Bool(account["is_admin"].as_i64() == Some(1));
        account["roles"] = if account["is_admin"] == true {
            json!(["teacher", "administrator"])
        } else {
            json!(["teacher"])
        };
        let mut invitations = objects(&invitations)?;
        for invitation in &mut invitations {
            invitation["revoked"] = Value::Bool(invitation["revoked"].as_i64() == Some(1));
        }
        Ok(json!({
            "format": "tamara-account-export",
            "version": 1,
            "generated_at": crate::util::now(),
            "account": account,
            "classroom_memberships": objects(&memberships)?,
            "timetable_entries": objects(&timetable)?,
            "lessons": objects(&lessons)?,
            "invitations_created": invitations,
        }))
    }

    /// Streams every table except credential stores and secret columns, row by
    /// row, from one read transaction (a consistent snapshot under WAL).
    pub(crate) async fn school_export(&self, sink: mpsc::Sender<SchoolItem>) -> Result<()> {
        let closed = || internal("school export writer stopped");
        let mut tx = self.pool.begin().await?;
        let tables: Vec<String> =
            sqlx::query_scalar("SELECT name FROM sqlite_master WHERE type='table' ORDER BY name")
                .fetch_all(&mut *tx)
                .await?;
        for table in tables.into_iter().filter(|t| !excluded_table(t)) {
            let columns: Vec<String> = sqlx::query_scalar::<_, String>(
                "SELECT name FROM pragma_table_info(?) ORDER BY cid",
            )
            .bind(&table)
            .fetch_all(&mut *tx)
            .await?
            .into_iter()
            .filter(|c| !excluded_column(&table, c))
            .collect();
            if columns.is_empty() {
                continue;
            }
            let sql = format!(
                "SELECT {} FROM {}",
                columns
                    .iter()
                    .map(|c| quote(c))
                    .collect::<Vec<_>>()
                    .join(","),
                quote(&table)
            );
            sink.send(SchoolItem::Table {
                name: table.clone(),
                columns,
            })
            .await
            .map_err(|_| closed())?;
            let mut rows = sqlx::query(&sql).fetch(&mut *tx);
            while let Some(row) = rows.try_next().await? {
                sink.send(SchoolItem::Row(cells(&row)?))
                    .await
                    .map_err(|_| closed())?;
            }
            drop(rows);
            sink.send(SchoolItem::EndTable)
                .await
                .map_err(|_| closed())?;
        }
        tx.commit().await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_and_credential_stores_are_excluded() {
        for table in [
            "sessions",
            "password_resets",
            "totp_secrets",
            "webauthn_keys",
            "_sqlx_migrations",
            "sqlite_sequence",
        ] {
            assert!(excluded_table(table), "{table}");
        }
        for table in [
            "teachers",
            "registration_tokens",
            "students",
            "parent_conference_documents",
        ] {
            assert!(!excluded_table(table), "{table}");
        }
        for (table, column) in [
            ("teachers", "password_hash"),
            ("registration_tokens", "token_hash"),
            ("teachers", "totp_secret"),
            ("teachers", "TOTP_SEED"),
            ("teachers", "last_active_day"),
        ] {
            assert!(excluded_column(table, column), "{table}.{column}");
        }
        for (table, column) in [
            ("teachers", "email"),
            ("students", "name"),
            ("homework_worksheets", "content"),
            ("usage_counters", "day"),
        ] {
            assert!(!excluded_column(table, column), "{table}.{column}");
        }
    }
}
