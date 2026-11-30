//! Shared records and commands. Repositories never depend on API request types.
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
pub(crate) mod teaching;

#[derive(Serialize, FromRow)]
pub(crate) struct Teacher {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) email: String,
    pub(crate) is_admin: bool,
}

/// A registration code as administrators see it; never contains the code or its hash.
#[derive(Serialize, FromRow)]
pub(crate) struct Invitation {
    pub(crate) id: String,
    pub(crate) label: String,
    /// `single` or `reusable`.
    pub(crate) kind: String,
    pub(crate) created_at: i64,
    pub(crate) valid_from: i64,
    pub(crate) expires_at: i64,
    /// `None` means unlimited (reusable codes only).
    pub(crate) max_uses: Option<i64>,
    pub(crate) uses: i64,
    pub(crate) revoked: bool,
    pub(crate) revoked_at: Option<i64>,
    /// `scheduled`, `active`, `expired`, `revoked` or `exhausted`.
    pub(crate) status: String,
    #[sqlx(skip)]
    pub(crate) redemptions: Vec<Redemption>,
}

/// An account that registered with a code. Deleted accounts keep the row without a name.
#[derive(Serialize, FromRow)]
pub(crate) struct Redemption {
    #[serde(skip)]
    pub(crate) token_id: String,
    pub(crate) teacher_id: Option<String>,
    pub(crate) name: Option<String>,
    pub(crate) redeemed_at: i64,
}

/// Outcome of a registration attempt. Rejections carry the precise reason for
/// the security log only; callers always see the same generic message.
pub(crate) enum Registration {
    Registered {
        teacher: Teacher,
        invitation: Option<String>,
    },
    Rejected {
        invitation: Option<String>,
        reason: &'static str,
    },
}

/// A validated request to issue a registration code.
pub(crate) struct NewInvitation {
    pub(crate) id: String,
    pub(crate) label: String,
    pub(crate) reusable: bool,
    pub(crate) valid_from: i64,
    pub(crate) expires_at: i64,
    pub(crate) max_uses: Option<i64>,
}

#[derive(Serialize, FromRow)]
pub(crate) struct Classroom {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) school_year: String,
    pub(crate) role: String,
    pub(crate) student_count: i64,
    #[serde(skip)]
    pub(crate) created_at: i64,
    #[serde(skip)]
    pub(crate) retention_since: i64,
    /// Automatic deletion date (`YYYY-MM-DD`), if retention applies.
    #[sqlx(skip)]
    pub(crate) deletion_on: Option<String>,
    /// The deletion date is within the warning period.
    #[sqlx(skip)]
    pub(crate) deletion_warning: bool,
}

#[derive(Serialize, FromRow)]
pub(crate) struct Student {
    pub(crate) id: String,
    pub(crate) name: String,
}

#[derive(Serialize, FromRow)]
pub(crate) struct Period {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) source_period_id: Option<String>,
    pub(crate) created_at: i64,
}

#[derive(Serialize, FromRow)]
pub(crate) struct Assessment {
    pub(crate) student_id: String,
    pub(crate) criterion_id: String,
    pub(crate) value: String,
    pub(crate) updated_by: Option<String>,
    pub(crate) updated_at: i64,
    pub(crate) achieved_on: Option<String>,
}

#[derive(Serialize, FromRow)]
pub(crate) struct Collaborator {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) email: String,
    pub(crate) role: String,
}

#[derive(Deserialize)]
pub(crate) struct AssessmentChange {
    pub(crate) student_id: String,
    pub(crate) criterion_id: String,
    pub(crate) value: Option<String>,
    pub(crate) achieved_on: Option<String>,
}

#[derive(Serialize, FromRow)]
pub(crate) struct Subject {
    pub(crate) id: String,
    pub(crate) name: String,
}

#[derive(Serialize, FromRow)]
pub(crate) struct Homework {
    pub(crate) id: String,
    pub(crate) subject_id: String,
    pub(crate) subject_name: String,
    pub(crate) title: String,
    pub(crate) description: String,
    pub(crate) due_date: String,
    pub(crate) status: String,
    pub(crate) closed_at: Option<i64>,
    pub(crate) created_at: i64,
    pub(crate) assigned_count: i64,
    pub(crate) handed_in_count: i64,
    pub(crate) worksheet_name: Option<String>,
}

#[derive(Serialize, FromRow)]
pub(crate) struct Submission {
    pub(crate) student_id: String,
    pub(crate) name: String,
    pub(crate) handed_in_at: Option<i64>,
    pub(crate) quality: Option<String>,
    pub(crate) note: String,
}

#[derive(Deserialize)]
pub(crate) struct HomeworkInput {
    pub(crate) subject_id: String,
    pub(crate) title: String,
    #[serde(default)]
    pub(crate) description: String,
    pub(crate) due_date: String,
}

#[derive(Deserialize)]
pub(crate) struct SubmissionChange {
    pub(crate) student_id: String,
    pub(crate) handed_in: Option<bool>,
    // Omitted preserves the quality; explicit null clears it.
    #[serde(default, deserialize_with = "submission_quality")]
    pub(crate) quality: Option<Option<String>>,
    pub(crate) note: Option<String>,
}

fn submission_quality<'de, D>(deserializer: D) -> Result<Option<Option<String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<String>::deserialize(deserializer).map(Some)
}

#[derive(Serialize, FromRow)]
pub(crate) struct Note {
    pub(crate) id: String,
    pub(crate) student_id: String,
    pub(crate) content: String,
    pub(crate) created_by: Option<String>,
    pub(crate) created_at: i64,
    pub(crate) updated_by: Option<String>,
    pub(crate) updated_at: i64,
    pub(crate) lesson_id: Option<String>,
}

#[derive(Serialize, FromRow)]
pub(crate) struct Attendance {
    pub(crate) student_id: String,
    pub(crate) status: String,
    pub(crate) updated_by: Option<String>,
    pub(crate) updated_at: i64,
}

#[derive(Deserialize)]
pub(crate) struct AttendanceChange {
    pub(crate) student_id: String,
    pub(crate) status: Option<String>,
}

// Password hashes stay out of serializable teacher responses.
#[derive(FromRow)]
pub(crate) struct Account {
    #[sqlx(flatten)]
    pub(crate) teacher: Teacher,
    pub(crate) password_hash: String,
}

#[derive(serde::Serialize, serde::Deserialize, sqlx::FromRow)]
pub(crate) struct Conference {
    #[serde(default)]
    pub id: String,
    pub classroom_id: Option<String>,
    pub date: String,
    pub title: Option<String>,
    pub content: String,
    #[serde(default)]
    pub updated_at: i64,
}

#[derive(Serialize, FromRow)]
pub(crate) struct AccountSummary {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) email: String,
    pub(crate) is_admin: bool,
    pub(crate) created_at: i64,
    pub(crate) owned_classrooms: i64,
    pub(crate) two_factor_enabled: bool,
}
#[derive(Serialize, FromRow)]
pub(crate) struct OwnedClassroom {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) student_count: i64,
}
#[derive(Serialize)]
pub(crate) struct AccountDeletion {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) email: String,
    pub(crate) owned_classrooms: Vec<OwnedClassroom>,
}

/// Counts shown before a classroom is deleted. Contains no pupil names or content.
#[derive(Serialize, FromRow)]
pub(crate) struct ClassroomDeletion {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) school_year: String,
    pub(crate) student_count: i64,
    pub(crate) teacher_count: i64,
    pub(crate) period_count: i64,
    pub(crate) assessment_count: i64,
    pub(crate) note_count: i64,
    pub(crate) attendance_count: i64,
    pub(crate) homework_count: i64,
    pub(crate) worksheet_count: i64,
    pub(crate) lesson_count: i64,
    pub(crate) performance_count: i64,
    pub(crate) task_count: i64,
    pub(crate) timetable_entry_count: i64,
    pub(crate) parent_conference_count: i64,
}

/// A classroom as the retention job and the admin overview see it.
#[derive(FromRow)]
pub(crate) struct RetentionCandidate {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) school_year: String,
    pub(crate) created_at: i64,
    pub(crate) retention_since: i64,
    pub(crate) student_count: i64,
    pub(crate) owner_name: Option<String>,
}

/// One row in the administrators' retention overview, without pupil data.
#[derive(Serialize)]
pub(crate) struct RetentionEntry {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) school_year: String,
    pub(crate) owner_name: Option<String>,
    pub(crate) student_count: i64,
    pub(crate) deletion_on: Option<String>,
}

#[derive(Serialize)]
pub(crate) struct RetentionOverview {
    pub(crate) enabled: bool,
    pub(crate) months: u32,
    pub(crate) warning_days: i64,
    /// Classes whose deletion date is within the warning period, soonest first.
    pub(crate) upcoming: Vec<RetentionEntry>,
    /// Classes whose school year is not recognized and is never deleted automatically.
    pub(crate) unrecognized: Vec<RetentionEntry>,
}

/// An administrator action on an account, shown to its owner until dismissed.
#[derive(Serialize, FromRow)]
pub(crate) struct AccountNotice {
    pub(crate) id: String,
    pub(crate) kind: String,
    pub(crate) created_at: i64,
}
#[derive(Clone, Copy)]
pub(crate) enum NoticeKind {
    PasswordResetIssued,
    EmailChanged,
    AdminGranted,
    AdminRevoked,
}
impl NoticeKind {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::PasswordResetIssued => "password_reset_issued",
            Self::EmailChanged => "email_changed",
            Self::AdminGranted => "admin_granted",
            Self::AdminRevoked => "admin_revoked",
        }
    }
}
