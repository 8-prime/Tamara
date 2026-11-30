// Response schemas mirror backend/src/models.rs, models/teaching.rs, and db/pupil_history.rs.
// Derive TypeScript types here so runtime validation and component contracts stay in sync.
import { z } from "zod";
export const TeacherSchema = z.object({
  id: z.string(),
  name: z.string(),
  email: z.string(),
  is_admin: z.boolean(),
});
export type Teacher = z.infer<typeof TeacherSchema>;
// GET /api/auth/me: the teacher plus two-factor state (auth::Identity).
export const MeSchema = TeacherSchema.extend({two_factor_enabled: z.boolean(), two_factor_setup_required: z.boolean()});
export type Me = z.infer<typeof MeSchema>;
// POST /api/auth/login: a session (teacher) or a second-factor challenge.
export const LoginResultSchema = z.union([
  z.object({second_factor_required: z.literal(true), challenge: z.string()}),
  TeacherSchema,
]);
export const TwoFactorStatusSchema = z.object({enabled: z.boolean(), pending: z.boolean(), recovery_codes_remaining: z.number(), required: z.boolean()});
export type TwoFactorStatus = z.infer<typeof TwoFactorStatusSchema>;
export const TwoFactorEnrollmentSchema = z.object({secret: z.string(), otpauth_uri: z.string(), qr_svg: z.string()});
export type TwoFactorEnrollment = z.infer<typeof TwoFactorEnrollmentSchema>;
export const RecoveryCodesSchema = z.object({recovery_codes: z.array(z.string())});
export const TwoFactorPolicySchema = z.object({required: z.boolean(), required_by_environment: z.boolean()});
export type TwoFactorPolicy = z.infer<typeof TwoFactorPolicySchema>;
export const RedemptionSchema = z.object({
  teacher_id: z.string().nullable(),
  name: z.string().nullable(),
  redeemed_at: z.number(),
});
export type Redemption = z.infer<typeof RedemptionSchema>;
export const InvitationSchema = z.object({
  id: z.string(),
  label: z.string(),
  kind: z.enum(["single", "reusable"]),
  created_at: z.number(),
  valid_from: z.number(),
  expires_at: z.number(),
  max_uses: z.number().nullable(),
  uses: z.number(),
  revoked: z.boolean(),
  revoked_at: z.number().nullable(),
  status: z.enum(["scheduled", "active", "expired", "revoked", "exhausted"]),
  redemptions: RedemptionSchema.array(),
});
export type Invitation = z.infer<typeof InvitationSchema>;
export const ClassroomSchema = z.object({
  id: z.string(),
  name: z.string(),
  school_year: z.string(),
  role: z.string(),
  student_count: z.number(),
  deletion_on: z.string().nullable(),
  deletion_warning: z.boolean(),
});
export type Classroom = z.infer<typeof ClassroomSchema>;
export const ClassroomDeletionSchema = z.object({
  id: z.string(),
  name: z.string(),
  school_year: z.string(),
  student_count: z.number(),
  teacher_count: z.number(),
  period_count: z.number(),
  assessment_count: z.number(),
  note_count: z.number(),
  attendance_count: z.number(),
  homework_count: z.number(),
  worksheet_count: z.number(),
  lesson_count: z.number(),
  performance_count: z.number(),
  task_count: z.number(),
  timetable_entry_count: z.number(),
  parent_conference_count: z.number(),
});
export type ClassroomDeletion = z.infer<typeof ClassroomDeletionSchema>;
export const RetentionEntrySchema = z.object({
  id: z.string(),
  name: z.string(),
  school_year: z.string(),
  owner_name: z.string().nullable(),
  student_count: z.number(),
  deletion_on: z.string().nullable(),
});
export type RetentionEntry = z.infer<typeof RetentionEntrySchema>;
export const RetentionOverviewSchema = z.object({
  enabled: z.boolean(),
  months: z.number(),
  warning_days: z.number(),
  upcoming: RetentionEntrySchema.array(),
  unrecognized: RetentionEntrySchema.array(),
});
export type RetentionOverview = z.infer<typeof RetentionOverviewSchema>;
export const StudentSchema = z.object({
  id: z.string(),
  name: z.string(),
});
export type Student = z.infer<typeof StudentSchema>;
export const PeriodSchema = z.object({
  id: z.string(),
  name: z.string(),
  source_period_id: z.string().nullable(),
  created_at: z.number(),
});
export type Period = z.infer<typeof PeriodSchema>;
export const AssessmentSchema = z.object({
  student_id: z.string(),
  criterion_id: z.string(),
  value: z.string(),
  updated_by: z.string().nullable(),
  updated_at: z.number(),
  achieved_on: z.string().nullable(),
});
export type Assessment = z.infer<typeof AssessmentSchema>;
export const CollaboratorSchema = z.object({
  id: z.string(),
  name: z.string(),
  email: z.string(),
  role: z.string(),
});
export type Collaborator = z.infer<typeof CollaboratorSchema>;
export const SubjectSchema = z.object({
  id: z.string(),
  name: z.string(),
});
export type Subject = z.infer<typeof SubjectSchema>;
export const HomeworkSchema = z.object({
  id: z.string(),
  subject_id: z.string(),
  subject_name: z.string(),
  title: z.string(),
  description: z.string(),
  due_date: z.string(),
  status: z.string(),
  closed_at: z.number().nullable(),
  created_at: z.number(),
  assigned_count: z.number(),
  handed_in_count: z.number(),
  worksheet_name: z.string().nullable(),
});
export type Homework = z.infer<typeof HomeworkSchema>;
export const SubmissionSchema = z.object({
  student_id: z.string(),
  name: z.string(),
  handed_in_at: z.number().nullable(),
  quality: z.enum(["all_correct", "partially_correct", "missing", "all_incorrect"]).nullable(),
  note: z.string(),
});
export type Submission = z.infer<typeof SubmissionSchema>;
export const SubmissionChangeSchema = z.object({
  student_id: z.string(),
  handed_in: z.boolean().nullable().optional(),
  quality: z.enum(["all_correct", "partially_correct", "missing", "all_incorrect"]).nullable().optional(),
  note: z.string().nullable().optional(),
});
export type SubmissionChange = z.infer<typeof SubmissionChangeSchema>;
export const NoteSchema = z.object({
  id: z.string(),
  student_id: z.string(),
  content: z.string(),
  created_by: z.string().nullable(),
  created_at: z.number(),
  updated_by: z.string().nullable(),
  updated_at: z.number(),
  lesson_id: z.string().nullable(),
});
export type Note = z.infer<typeof NoteSchema>;
export const AttendanceSchema = z.object({
  student_id: z.string(),
  status: z.string(),
  updated_by: z.string().nullable(),
  updated_at: z.number(),
});
export type Attendance = z.infer<typeof AttendanceSchema>;
export const ConferenceSchema = z.object({
  id: z.string(),
  classroom_id: z.string().nullable(),
  date: z.string(),
  title: z.string().nullable(),
  content: z.string(),
  updated_at: z.number().optional(),
});
export type Conference = z.infer<typeof ConferenceSchema>;
export const LessonSchema = z.object({
  id: z.string(),
  timetable_entry_id: z.string().nullable(),
  teacher_id: z.string().nullable(),
  classroom_id: z.string(),
  class_name: z.string(),
  subject_id: z.string(),
  subject_name: z.string(),
  lesson_date: z.string(),
  starts_at: z.string(),
  ends_at: z.string(),
  room: z.string(),
  topic: z.string(),
  learning_goals: z.string(),
  status: z.string(),
  pupil_count: z.number(),
  attendance_count: z.number(),
  present_count: z.number(),
  performance_count: z.number(),
});
export type Lesson = z.infer<typeof LessonSchema>;
export const PerformanceSchema = z.object({
  student_id: z.string(),
  rating: z.number(),
  observation: z.string(),
});
export type Performance = z.infer<typeof PerformanceSchema>;
export const ClassTaskSchema = z.object({
  id: z.string(),
  classroom_id: z.string(),
  class_name: z.string(),
  lesson_id: z.string().nullable(),
  title: z.string(),
  description: z.string(),
  completion_mode: z.string(),
  due_date: z.string().nullable(),
  completed_at: z.number().nullable(),
  assigned_count: z.number(),
  completed_count: z.number(),
});
export type ClassTask = z.infer<typeof ClassTaskSchema>;
export const TaskPupilSchema = z.object({
  student_id: z.string(),
  name: z.string(),
  completed_at: z.number().nullable(),
});
export type TaskPupil = z.infer<typeof TaskPupilSchema>;
export const PupilPerformanceSchema = z.object({
  student_id: z.string(),
  lesson_id: z.string(),
  date: z.string(),
  time: z.string(),
  subject_id: z.string(),
  subject_name: z.string(),
  rating: z.number(),
  observation: z.string(),
});
export type PupilPerformance = z.infer<typeof PupilPerformanceSchema>;
export const PupilHomeworkSchema = z.object({
  student_id: z.string(),
  id: z.string(),
  title: z.string(),
  due_date: z.string(),
  subject_id: z.string(),
  subject_name: z.string(),
  handed_in_at: z.number().nullable(),
  quality: z.enum(["all_correct", "partially_correct", "missing", "all_incorrect"]).nullable(),
  note: z.string(),
});
export type PupilHomework = z.infer<typeof PupilHomeworkSchema>;
export const CriterionSchema = z.object({
  id: z.string(),
  domain: z.string(),
  section: z.string(),
  subtitle: z.string(),
  level: z.string(),
  label: z.string(),
  symbol: z.string(),
  band: z.string(),
  page: z.number(),
  x: z.number(),
  y: z.number(),
  page_height: z.number(),
});
export type Criterion = z.infer<typeof CriterionSchema>;
export const WorkspaceSchema = z.object({ students: StudentSchema.array(), periods: PeriodSchema.array(), period_id: z.string().nullable(), assessments: AssessmentSchema.array(), teachers: CollaboratorSchema.array(), role: z.string() });
export type Workspace = z.infer<typeof WorkspaceSchema>;
export const HistorySchema = z.object({ performances: PupilPerformanceSchema.array(), homework: PupilHomeworkSchema.array() });
export type History = z.infer<typeof HistorySchema>;
export const HomeworkDetailSchema = z.object({homework: HomeworkSchema, submissions: SubmissionSchema.array()});
export type HomeworkDetail = z.infer<typeof HomeworkDetailSchema>;
export const TaskDetailSchema = z.object({task: ClassTaskSchema, pupils: TaskPupilSchema.array()});
export const CatalogSchema = z.object({criteria: CriterionSchema.array()});
export const IdSchema = z.object({id: z.string()});
export const InvitationResultSchema = z.object({
  id: z.string(),
  token: z.string(),
  kind: z.enum(["single", "reusable"]),
  valid_from: z.number(),
  expires_at: z.number(),
  max_uses: z.number().nullable(),
});
export type InvitationResult = z.infer<typeof InvitationResultSchema>;
export const BackupStatusSchema = z.object({
  enabled: z.boolean(),
  encrypted: z.boolean(),
  recipients: z.number(),
  retention_days: z.number(),
  manual_retention_days: z.number(),
  last_automatic_backup: z.number().nullable(),
});
export type BackupStatus = z.infer<typeof BackupStatusSchema>;
export const AuthStatusSchema = z.object({setup_required: z.boolean()});
export type ErrorHandler = (error: unknown) => void;

export type LessonContext = Pick<Lesson, "classroom_id"> & Partial<Pick<Lesson, "id" | "lesson_date" | "subject_name" | "class_name">>;

export const AccountSummarySchema = TeacherSchema.extend({created_at: z.number(), owned_classrooms: z.number(), two_factor_enabled: z.boolean()});
export type AccountSummary = z.infer<typeof AccountSummarySchema>;
export const AccountDeletionSchema = z.object({id: z.string(), name: z.string(), email: z.string(), owned_classrooms: z.array(z.object({id: z.string(), name: z.string(), student_count: z.number()}))});
export type AccountDeletion = z.infer<typeof AccountDeletionSchema>;
export const PasswordResetResultSchema = z.object({token: z.string(), expires_at: z.number()});

export const ParentPupilSchema = StudentSchema.extend({ classroom_id: z.string(), class_name: z.string() });
export type ParentPupil = z.infer<typeof ParentPupilSchema>;
export const ParentReviewSchema = z.object({
  period_name: z.string(), school_year: z.string(), captured_at: z.number(),
  assessments: z.array(z.object({ criterion_id: z.string(), label: z.string(), domain: z.string(), section: z.string(), level: z.string(), value: z.enum(['yes', 'no']).nullable(), achieved_on: z.string().nullable() })),
});
export const ParentConferenceSchema = z.object({
  id: z.string(), student_id: z.string(), student_name: z.string(), classroom_id: z.string(), class_name: z.string(), date: z.string(), content: z.string(), attendees: z.string().array(), review_snapshot: ParentReviewSchema.nullable(),
});
export type ParentConference = z.infer<typeof ParentConferenceSchema>;
export const ConferenceDocumentSchema = z.object({ id: z.string(), name: z.string(), size: z.number() });
export type ConferenceDocument = z.infer<typeof ConferenceDocumentSchema>;

// GET /api/admin/usage (backend/src/db/usage.rs): school-wide daily totals only.
const UsageCountsSchema = z.record(z.string(), z.number());
export const UsageSchema = z.object({
  counting_since: z.string(),
  from: z.string(),
  until: z.string(),
  days: z.number(),
  totals: UsageCountsSchema,
  peak_active_teachers: z.number(),
  series: z.array(z.object({ start: z.string(), days: z.number(), counts: UsageCountsSchema })),
});
export type Usage = z.infer<typeof UsageSchema>;
// backend/src/api/privacy.rs
export const LegalDocumentSchema = z.object({
  version: z.string(),
  html: z.string(),
  is_default: z.boolean(),
});
export type LegalDocument = z.infer<typeof LegalDocumentSchema>;
export const AdminNoticeKindSchema = z.enum([
  "password_reset_issued",
  "email_changed",
  "admin_granted",
  "admin_revoked",
]);
export type AdminNoticeKind = z.infer<typeof AdminNoticeKindSchema>;
export const AccountNoticesSchema = z.object({
  privacy: z.object({
    version: z.string(),
    acknowledged_at: z.number().nullable(),
    previously_acknowledged: z.boolean(),
  }),
  admin_actions: z.array(
    z.object({ id: z.string(), kind: AdminNoticeKindSchema, created_at: z.number() }),
  ),
});
export type AccountNotices = z.infer<typeof AccountNoticesSchema>;
