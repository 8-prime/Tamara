use super::Database;
use super::homework;
use super::usage::{Metric, count};
use crate::{
    error::{Error, ErrorKind, Result, bad, missing},
    models::{Classroom, ClassroomDeletion, Collaborator, Student},
    retention::{Day, Status},
};
use sqlx::SqliteConnection;

/// Deletes a classroom and everything that belongs to it: roster, periods and
/// assessments, notes, attendance, subjects, homework with submissions and
/// worksheets, timetable entries, lessons with performances, class tasks and
/// the parent conferences (with documents) of its pupils. General conference
/// notes only lose their class reference. Returns whether a classroom existed.
pub(super) async fn remove_classroom(tx: &mut SqliteConnection, class: &str) -> Result<bool> {
    // Deferred checking lets SQLite finish all classroom cascades even where
    // a lesson/task/subject references another record in the same classroom.
    sqlx::query("PRAGMA defer_foreign_keys=ON")
        .execute(&mut *tx)
        .await?;
    Ok(sqlx::query("DELETE FROM classrooms WHERE id=?")
        .bind(class)
        .execute(&mut *tx)
        .await?
        .rows_affected()
        == 1)
}

impl Database {
    pub(crate) async fn classroom_role(&self, class: &str, teacher: &str) -> Result<String> {
        sqlx::query_scalar::<_, String>(
            "SELECT role FROM classroom_teachers WHERE classroom_id=? AND teacher_id=?",
        )
        .bind(class)
        .bind(teacher)
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(missing)
    }

    pub(crate) async fn classes(&self, teacher: &str) -> Result<Vec<Classroom>> {
        let mut classes: Vec<Classroom> = sqlx::query_as(
            "SELECT c.id, c.name, c.school_year, m.role, (SELECT COUNT(*)
             FROM students st
             WHERE st.classroom_id=c.id) student_count, c.created_at,
             COALESCE((SELECT retention_since FROM data_lifecycle), c.created_at) retention_since
             FROM classrooms c
             JOIN classroom_teachers m ON m.classroom_id=c.id
             WHERE m.teacher_id=?
             ORDER BY c.created_at, c.name",
        )
        .bind(teacher)
        .fetch_all(&self.pool)
        .await?;
        let today = Day::from_unix(crate::util::now() as i64);
        for class in &mut classes {
            if let Status::Scheduled {
                deletion_on,
                warning,
                ..
            } = self.retention.status(
                &class.school_year,
                class.created_at,
                class.retention_since,
                today,
            ) {
                class.deletion_on = Some(deletion_on.to_string());
                class.deletion_warning = warning;
            }
        }
        Ok(classes)
    }

    /// Counts of everything a classroom deletion removes.
    pub(crate) async fn classroom_deletion(&self, class: &str) -> Result<ClassroomDeletion> {
        sqlx::query_as(
            "SELECT c.id, c.name, c.school_year,
             (SELECT COUNT(*) FROM students WHERE classroom_id=c.id) student_count,
             (SELECT COUNT(*) FROM classroom_teachers WHERE classroom_id=c.id) teacher_count,
             (SELECT COUNT(*) FROM periods WHERE classroom_id=c.id) period_count,
             (SELECT COUNT(*) FROM math_assessments WHERE classroom_id=c.id) assessment_count,
             (SELECT COUNT(*) FROM student_notes WHERE classroom_id=c.id) note_count,
             (SELECT COUNT(*) FROM attendance WHERE classroom_id=c.id) attendance_count,
             (SELECT COUNT(*) FROM homework WHERE classroom_id=c.id) homework_count,
             (SELECT COUNT(*) FROM homework_worksheets w JOIN homework h ON h.id=w.homework_id
              WHERE h.classroom_id=c.id) worksheet_count,
             (SELECT COUNT(*) FROM lessons WHERE classroom_id=c.id) lesson_count,
             (SELECT COUNT(*) FROM lesson_performances WHERE classroom_id=c.id) performance_count,
             (SELECT COUNT(*) FROM class_tasks WHERE classroom_id=c.id) task_count,
             (SELECT COUNT(*) FROM timetable_entries WHERE classroom_id=c.id) timetable_entry_count,
             (SELECT COUNT(*) FROM parent_conferences p JOIN students s ON s.id=p.student_id
              WHERE s.classroom_id=c.id) parent_conference_count
             FROM classrooms c WHERE c.id=?",
        )
        .bind(class)
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(missing)
    }

    /// Deletes a classroom for its owner, who proves their identity with the
    /// password hash they just confirmed. `confirmed_students` is the pupil
    /// count from the confirmation preview; a changed roster aborts.
    pub(crate) async fn delete_classroom(
        &self,
        actor: &str,
        class: &str,
        password_hash: &str,
        confirmed_students: i64,
    ) -> Result<()> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let allowed: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM teachers t
             JOIN classroom_teachers m ON m.teacher_id=t.id AND m.classroom_id=? AND m.role='owner'
             WHERE t.id=? AND t.password_hash=?)",
        )
        .bind(class)
        .bind(actor)
        .bind(password_hash)
        .fetch_one(&mut *tx)
        .await?;
        if !allowed {
            return Err(Error(
                ErrorKind::Forbidden,
                "Nur die Klassenleitung kann die Klasse löschen.".into(),
            ));
        }
        let students: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM students WHERE classroom_id=?")
                .bind(class)
                .fetch_one(&mut *tx)
                .await?;
        if students != confirmed_students {
            return Err(Error(
                ErrorKind::Conflict,
                "Die Klasse hat sich geändert. Bitte die Löschung erneut prüfen.".into(),
            ));
        }
        if !remove_classroom(&mut tx, class).await? {
            return Err(missing());
        }
        tx.commit().await?;
        Ok(())
    }

    pub(crate) async fn create_class(
        &self,
        id: &str,
        name: &str,
        year: &str,
        teacher: &str,
    ) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::query(
            "INSERT INTO classrooms(id, name, school_year)
             VALUES(?, ?, ?)",
        )
        .bind(id)
        .bind(name)
        .bind(year)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO classroom_teachers
             VALUES(?, ?, 'owner')",
        )
        .bind(id)
        .bind(teacher)
        .execute(&mut *tx)
        .await?;
        count(&mut *tx, Metric::ClassroomCreated, 1).await?;
        tx.commit().await?;
        Ok(())
    }

    pub(crate) async fn students(&self, class: &str) -> Result<Vec<Student>> {
        Ok(sqlx::query_as(
            "SELECT id,name FROM students WHERE classroom_id=? ORDER BY name COLLATE NOCASE,id",
        )
        .bind(class)
        .fetch_all(&self.pool)
        .await?)
    }

    pub(crate) async fn collaborators(&self, class: &str) -> Result<Vec<Collaborator>> {
        Ok(sqlx::query_as(
            "SELECT t.id, t.name, t.email, m.role
             FROM classroom_teachers m
             JOIN teachers t ON m.teacher_id=t.id
             WHERE m.classroom_id=?
             ORDER BY m.role DESC, t.name",
        )
        .bind(class)
        .fetch_all(&self.pool)
        .await?)
    }

    pub(crate) async fn add_students(&self, class: &str, names: Vec<String>) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        count(&mut *tx, Metric::PupilAdded, names.len() as i64).await?;
        for n in names {
            sqlx::query(
                "INSERT INTO students(id, classroom_id, name)
                 VALUES(?, ?, ?)",
            )
            .bind(crate::util::id())
            .bind(class)
            .bind(n)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    pub(crate) async fn rename_student(
        &self,
        class: &str,
        student: &str,
        name: &str,
    ) -> Result<()> {
        if sqlx::query(
            "UPDATE students
             SET name=?
             WHERE id=? AND classroom_id=?",
        )
        .bind(name)
        .bind(student)
        .bind(class)
        .execute(&self.pool)
        .await?
        .rows_affected()
            != 1
        {
            return Err(missing());
        }
        Ok(())
    }

    pub(crate) async fn remove_student(&self, class: &str, student: &str) -> Result<()> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        if sqlx::query(
            "DELETE
             FROM students
             WHERE id=? AND classroom_id=?",
        )
        .bind(student)
        .bind(class)
        .execute(&mut *tx)
        .await?
        .rows_affected()
            != 1
        {
            return Err(missing());
        }
        homework::reconcile(&mut tx, class).await?;
        tx.commit().await?;
        Ok(())
    }

    pub(crate) async fn share_class(&self, class: &str, email: &str) -> Result<()> {
        let teacher=sqlx::query_scalar::<_,String>(
            "SELECT id
             FROM teachers
             WHERE email=?",
        )
            .bind(email)
            .fetch_optional(&self.pool)
            .await?
            .ok_or_else(||bad("Für diese E-Mail gibt es noch kein Konto. Die Lehrkraft muss sich zuerst registrieren."))?;
        sqlx::query(
            "INSERT INTO classroom_teachers(classroom_id, teacher_id, role)
             VALUES(?, ?, 'editor')
             ON CONFLICT DO NOTHING",
        )
        .bind(class)
        .bind(teacher)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub(crate) async fn unshare_class(&self, class: &str, teacher: &str) -> Result<()> {
        sqlx::query(
        "DELETE FROM classroom_teachers WHERE classroom_id=? AND teacher_id=? AND role='editor'",
    )
    .bind(class)
    .bind(teacher)
    .execute(&self.pool)
    .await?;
        Ok(())
    }
}
