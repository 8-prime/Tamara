use super::*;
use crate::retention::Retention;

const SETUP_TOKEN: &str = "fixture-setup-token-at-least-24-characters";
const PASSWORD: &str = "long-test-password-123";

struct Users {
    db: SqlitePool,
    owner: Client,
    editor: Client,
    outsider: Client,
    owner_id: String,
}

async fn users_with(app: Router, db: SqlitePool) -> Users {
    let mut owner = Client::new(app.clone());
    let me = owner
        .call(
            "/auth/register",
            "POST",
            registration("lifecycle-owner@example.test", SETUP_TOKEN),
            200,
        )
        .await;
    let mut others = Vec::new();
    for email in [
        "lifecycle-editor@example.test",
        "lifecycle-outsider@example.test",
    ] {
        let invitation = owner
            .call(
                "/admin/invitations",
                "POST",
                json!({"label":"Kollegium"}),
                200,
            )
            .await;
        let mut client = Client::new(app.clone());
        client
            .call(
                "/auth/register",
                "POST",
                registration(email, invitation["token"].as_str().unwrap()),
                200,
            )
            .await;
        others.push(client);
    }
    let outsider = others.pop().unwrap();
    let editor = others.pop().unwrap();
    Users {
        db,
        owner,
        editor,
        outsider,
        owner_id: me["id"].as_str().unwrap().into(),
    }
}

async fn users() -> Users {
    let (app, db) = fixture().await;
    users_with(app, db).await
}

/// A shared class with two pupils, a subject and records in every feature.
struct Class {
    id: String,
    pupils: Vec<String>,
    subject: String,
}

async fn class(u: &mut Users, name: &str, year: &str) -> Class {
    let id = u
        .owner
        .call(
            "/classrooms",
            "POST",
            json!({"name":name,"school_year":year}),
            200,
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let prefix = format!("/classrooms/{id}");
    u.owner
        .call(
            &format!("{prefix}/students"),
            "POST",
            json!({"names":["Mia","Jonas"]}),
            200,
        )
        .await;
    u.owner
        .call(
            &format!("{prefix}/teachers"),
            "POST",
            json!({"email":"lifecycle-editor@example.test"}),
            204,
        )
        .await;
    let pupils = u.owner.get(&format!("{prefix}/workspace")).await["students"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["id"].as_str().unwrap().to_owned())
        .collect();
    let subject = u
        .owner
        .call(
            &format!("{prefix}/subjects"),
            "POST",
            json!({"name":"Mathematik"}),
            200,
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    Class {
        id,
        pupils,
        subject,
    }
}

async fn fill(u: &mut Users, c: &Class, starts_at: &str) -> (String, String, String) {
    let prefix = format!("/classrooms/{}", c.id);
    let period = u
        .owner
        .call(
            &format!("{prefix}/periods"),
            "POST",
            json!({"name":"Herbst"}),
            200,
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let criterion = &pdf::catalog().criteria[0].id;
    u.owner
        .call(
            &format!("{prefix}/periods/{period}/assessments"),
            "PATCH",
            json!({"changes":[{"student_id":c.pupils[0],"criterion_id":criterion,"value":"yes"}]}),
            204,
        )
        .await;
    u.owner
        .call(
            &format!("{prefix}/notes"),
            "POST",
            json!({"student_id":c.pupils[0],"content":"Beobachtung"}),
            200,
        )
        .await;
    u.owner
        .call(
            &format!("{prefix}/attendance/2026-11-02"),
            "PATCH",
            json!({"changes":[{"student_id":c.pupils[0],"status":"present"}]}),
            204,
        )
        .await;
    let homework = u
        .owner
        .call(
            &format!("{prefix}/homework"),
            "POST",
            json!({"subject_id":c.subject,"title":"Lesen","due_date":"2026-11-03"}),
            200,
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    sqlx::query("INSERT INTO homework_worksheets(homework_id,name,content) VALUES(?,'blatt.pdf',X'25504446')")
        .bind(&homework)
        .execute(&u.db)
        .await
        .unwrap();
    let lesson = u
        .owner
        .call(
            "/lessons",
            "POST",
            json!({"classroom_id":c.id,"subject_id":c.subject,"lesson_date":"2026-11-02",
                   "starts_at":starts_at,"ends_at":starts_at.replace(":00", ":30"),"repeat_until":"2026-11-09"}),
            200,
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    u.owner
        .call(
            &format!("/lessons/{lesson}/performances"),
            "PATCH",
            json!({"student_id":c.pupils[0],"rating":3,"observation":"gut"}),
            204,
        )
        .await;
    u.owner
        .call(
            &format!("{prefix}/tasks"),
            "POST",
            json!({"title":"Elternbrief","completion_mode":"per_pupil","lesson_id":lesson}),
            200,
        )
        .await;
    u.owner
        .call(
            &format!("/parent-conferences/{}", id()),
            "PUT",
            json!({"student_id":c.pupils[1],"date":"2026-11-04","content":"Gespräch","attendees":["Mutter"]}),
            204,
        )
        .await;
    u.owner
        .call(
            &format!("/conferences/{}", id()),
            "PUT",
            json!({"classroom_id":c.id,"date":"2026-11-05","title":"Zeugniskonferenz","content":"Allgemein"}),
            200,
        )
        .await;
    (period, homework, lesson)
}

async fn rows(db: &SqlitePool, sql: &str, bind: &str) -> i64 {
    sqlx::query_scalar(sql)
        .bind(bind)
        .fetch_one(db)
        .await
        .unwrap()
}

/// Every table holding data of a classroom, by classroom id.
const CLASS_TABLES: [&str; 13] = [
    "SELECT COUNT(*) FROM classroom_teachers WHERE classroom_id=?",
    "SELECT COUNT(*) FROM students WHERE classroom_id=?",
    "SELECT COUNT(*) FROM periods WHERE classroom_id=?",
    "SELECT COUNT(*) FROM math_assessments WHERE classroom_id=?",
    "SELECT COUNT(*) FROM student_notes WHERE classroom_id=?",
    "SELECT COUNT(*) FROM attendance WHERE classroom_id=?",
    "SELECT COUNT(*) FROM subjects WHERE classroom_id=?",
    "SELECT COUNT(*) FROM homework WHERE classroom_id=?",
    "SELECT COUNT(*) FROM homework_submissions WHERE classroom_id=?",
    "SELECT COUNT(*) FROM timetable_entries WHERE classroom_id=?",
    "SELECT COUNT(*) FROM lessons WHERE classroom_id=?",
    "SELECT COUNT(*) FROM lesson_performances WHERE classroom_id=?",
    "SELECT COUNT(*) FROM class_tasks WHERE classroom_id=?",
];

async fn class_rows(db: &SqlitePool, class: &str) -> i64 {
    let mut total = 0;
    for sql in CLASS_TABLES {
        total += rows(db, sql, class).await;
    }
    total
}

#[tokio::test]
async fn owners_delete_a_whole_classroom_after_confirmation() {
    let mut u = users().await;
    let c = class(&mut u, "4b", "2026/27").await;
    let other = class(&mut u, "4c", "2026/27").await;
    fill(&mut u, &c, "09:00").await;
    fill(&mut u, &other, "10:00").await;
    let path = format!("/classrooms/{}", c.id);
    let preview_path = format!("{path}/deletion");

    u.editor.call(&preview_path, "GET", Value::Null, 403).await;
    u.outsider
        .call(&preview_path, "GET", Value::Null, 404)
        .await;
    let preview = u.owner.get(&preview_path).await;
    for (field, expected) in [
        ("student_count", 2),
        ("teacher_count", 2),
        ("period_count", 1),
        ("assessment_count", 1),
        ("note_count", 1),
        ("attendance_count", 1),
        ("homework_count", 1),
        ("worksheet_count", 1),
        ("lesson_count", 2),
        ("performance_count", 1),
        ("task_count", 1),
        ("timetable_entry_count", 1),
        ("parent_conference_count", 1),
    ] {
        assert_eq!(preview[field], expected, "{field}");
    }
    assert!(!preview.to_string().contains("Mia"));

    let confirm = json!({"password":PASSWORD,"student_count":2});
    u.editor.call(&path, "DELETE", confirm.clone(), 403).await;
    u.outsider.call(&path, "DELETE", confirm.clone(), 404).await;
    u.owner.call(&path, "DELETE", confirm, 204).await;
    assert_eq!(class_rows(&u.db, &c.id).await, 0);
    // Already deleted: no further access.
    u.owner.call(&preview_path, "GET", Value::Null, 404).await;
    assert!(class_rows(&u.db, &other.id).await > 0);
    assert_eq!(
        rows(
            &u.db,
            "SELECT COUNT(*) FROM parent_conferences WHERE ?='x'",
            "x"
        )
        .await,
        1
    );
    assert_eq!(
        rows(
            &u.db,
            "SELECT COUNT(*) FROM homework_worksheets WHERE ?='x'",
            "x"
        )
        .await,
        1
    );
    // General conference notes are the teacher's own and only lose the class.
    assert_eq!(
        rows(
            &u.db,
            "SELECT COUNT(*) FROM conferences WHERE classroom_id IS NULL AND ?='x'",
            "x"
        )
        .await,
        1
    );
    let classes = u.owner.get("/classrooms").await;
    assert_eq!(classes.as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn classroom_deletion_requires_password_and_current_roster() {
    let mut u = users().await;
    let c = class(&mut u, "1a", "2026/27").await;
    let path = format!("/classrooms/{}", c.id);
    u.owner
        .call(
            &path,
            "DELETE",
            json!({"password":"wrong-password-123","student_count":2}),
            403,
        )
        .await;
    u.owner
        .call(
            &path,
            "DELETE",
            json!({"password":PASSWORD,"student_count":1}),
            409,
        )
        .await;
    u.owner
        .raw(&path, "DELETE", json!({"password":PASSWORD}), 422, true)
        .await;
    assert!(class_rows(&u.db, &c.id).await > 0);
    u.owner
        .call(
            &path,
            "DELETE",
            json!({"password":PASSWORD,"student_count":2}),
            204,
        )
        .await;
    assert_eq!(class_rows(&u.db, &c.id).await, 0);
}

#[tokio::test]
async fn periods_homework_and_lessons_can_be_deleted_by_class_members() {
    let mut u = users().await;
    let c = class(&mut u, "3a", "2026/27").await;
    let (period, homework, lesson) = fill(&mut u, &c, "11:00").await;
    let prefix = format!("/classrooms/{}", c.id);

    // Assessment period: copies keep their own assessments.
    let copy = u
        .owner
        .call(
            &format!("{prefix}/periods"),
            "POST",
            json!({"name":"Kopie","source_period_id":period}),
            200,
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let period_path = format!("{prefix}/periods/{period}");
    u.outsider
        .call(&period_path, "DELETE", Value::Null, 404)
        .await;
    u.editor
        .call(&period_path, "DELETE", Value::Null, 204)
        .await;
    u.editor
        .call(&period_path, "DELETE", Value::Null, 404)
        .await;
    assert_eq!(
        rows(
            &u.db,
            "SELECT COUNT(*) FROM math_assessments WHERE period_id=?",
            &period
        )
        .await,
        0
    );
    assert_eq!(
        rows(
            &u.db,
            "SELECT COUNT(*) FROM math_assessments WHERE period_id=?",
            &copy
        )
        .await,
        1
    );
    assert_eq!(
        rows(
            &u.db,
            "SELECT COUNT(*) FROM periods WHERE id=? AND source_period_id IS NULL",
            &copy
        )
        .await,
        1
    );
    // A period of another class cannot be addressed through this class.
    let other = class(&mut u, "3b", "2026/27").await;
    u.owner
        .call(
            &format!("/classrooms/{}/periods/{copy}", other.id),
            "DELETE",
            Value::Null,
            404,
        )
        .await;

    // Homework with submissions and worksheet.
    let homework_path = format!("{prefix}/homework/{homework}");
    u.outsider
        .call(&homework_path, "DELETE", Value::Null, 404)
        .await;
    u.editor
        .call(&homework_path, "DELETE", Value::Null, 204)
        .await;
    u.owner.call(&homework_path, "GET", Value::Null, 404).await;
    for table in ["homework_submissions", "homework_worksheets"] {
        assert_eq!(
            rows(
                &u.db,
                &format!("SELECT COUNT(*) FROM {table} WHERE homework_id=?"),
                &homework
            )
            .await,
            0
        );
    }

    // Lesson: performances go, notes and tasks stay without the reference.
    sqlx::query("UPDATE student_notes SET lesson_id=? WHERE classroom_id=?")
        .bind(&lesson)
        .bind(&c.id)
        .execute(&u.db)
        .await
        .unwrap();
    let lesson_path = format!("/lessons/{lesson}");
    u.outsider
        .call(&lesson_path, "DELETE", Value::Null, 404)
        .await;
    u.editor
        .call(&lesson_path, "DELETE", Value::Null, 204)
        .await;
    u.owner.call(&lesson_path, "GET", Value::Null, 404).await;
    assert_eq!(
        rows(
            &u.db,
            "SELECT COUNT(*) FROM lesson_performances WHERE lesson_id=?",
            &lesson
        )
        .await,
        0
    );
    assert_eq!(
        rows(
            &u.db,
            "SELECT COUNT(*) FROM student_notes WHERE classroom_id=? AND lesson_id IS NULL",
            &c.id
        )
        .await,
        1
    );
    let tasks = u.owner.get(&format!("{prefix}/tasks")).await;
    assert_eq!(tasks.as_array().unwrap().len(), 1);
    assert!(tasks[0]["lesson_id"].is_null());
    // The series keeps its other lesson; deleting the last one removes the entry.
    assert_eq!(
        rows(
            &u.db,
            "SELECT COUNT(*) FROM timetable_entries WHERE classroom_id=?",
            &c.id
        )
        .await,
        1
    );
    let remaining: String = sqlx::query_scalar("SELECT id FROM lessons WHERE classroom_id=?")
        .bind(&c.id)
        .fetch_one(&u.db)
        .await
        .unwrap();
    u.owner
        .call(&format!("/lessons/{remaining}"), "DELETE", Value::Null, 204)
        .await;
    assert_eq!(
        rows(
            &u.db,
            "SELECT COUNT(*) FROM timetable_entries WHERE classroom_id=?",
            &c.id
        )
        .await,
        0
    );
}

const DAY: i64 = 86_400;

#[tokio::test]
async fn retention_warns_owners_and_admins_and_deletes_due_classes() {
    let mut u = users().await;
    let db = Database::new(u.db.clone());
    let old = class(&mut u, "Alt", "2020/21").await;
    let current = class(&mut u, "Aktuell", "2099/00").await;
    let unknown = class(&mut u, "Unklar", "irgendwann").await;
    fill(&mut u, &old, "12:00").await;
    // Freshly created and introduced now: deletion waits for the warning period.
    let now = now() as i64;
    let classes = u.owner.get("/classrooms").await;
    let find = |list: &Value, id: &str| {
        list.as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == id)
            .unwrap()
            .clone()
    };
    let entry = find(&classes, &old.id);
    assert_eq!(entry["deletion_warning"], true);
    let expected = crate::retention::Day::from_unix(now + 60 * DAY).to_string();
    assert_eq!(entry["deletion_on"], expected);
    assert_eq!(find(&classes, &current.id)["deletion_on"], "2101-08-01");
    assert_eq!(find(&classes, &current.id)["deletion_warning"], false);
    assert!(find(&classes, &unknown.id)["deletion_on"].is_null());
    // Editors see the same warning.
    let shared = u.editor.get("/classrooms").await;
    assert_eq!(find(&shared, &old.id)["deletion_warning"], true);

    u.editor
        .call("/admin/retention", "GET", Value::Null, 403)
        .await;
    let overview = u.owner.get("/admin/retention").await;
    assert_eq!(overview["enabled"], true);
    assert_eq!(overview["months"], 12);
    assert_eq!(overview["upcoming"].as_array().unwrap().len(), 1);
    assert_eq!(overview["upcoming"][0]["id"], old.id.as_str());
    assert_eq!(overview["upcoming"][0]["student_count"], 2);
    assert_eq!(overview["unrecognized"].as_array().unwrap().len(), 1);
    assert_eq!(overview["unrecognized"][0]["school_year"], "irgendwann");
    assert!(!overview.to_string().contains("Mia"));

    // Not yet due: nothing happens.
    let report = db.run_lifecycle(now).await.unwrap();
    assert!(report.classrooms.is_empty());
    assert!(class_rows(&u.db, &old.id).await > 0);
    // After the warning period the old class is deleted; others never are.
    let report = db.run_lifecycle(now + 61 * DAY).await.unwrap();
    assert_eq!(report.classrooms, vec![old.id.clone()]);
    assert_eq!(class_rows(&u.db, &old.id).await, 0);
    assert!(class_rows(&u.db, &current.id).await > 0);
    let report = db.run_lifecycle(now + 100_000 * DAY).await.unwrap();
    assert_eq!(report.classrooms, vec![current.id.clone()]);
    assert!(class_rows(&u.db, &unknown.id).await > 0);
}

#[tokio::test]
async fn disabled_retention_never_deletes_classes() {
    let (_, pool) = fixture().await;
    let disabled = Database::new(pool.clone()).with_retention(Retention { months: 0 });
    let app = routes(AppState {
        db: disabled.clone(),
        backups: None,
        auth: Auth::new(Some(hash(SETUP_TOKEN))),
        privacy: Default::default(),
    });
    let mut u = users_with(app, pool.clone()).await;
    let c = class(&mut u, "Alt", "2000/01").await;
    let entry = &u.owner.get("/classrooms").await[0];
    assert!(entry["deletion_on"].is_null());
    assert_eq!(entry["deletion_warning"], false);
    let overview = u.owner.get("/admin/retention").await;
    assert_eq!(overview["enabled"], false);
    assert!(overview["upcoming"].as_array().unwrap().is_empty());
    let report = disabled
        .run_lifecycle(now() as i64 + 100_000 * DAY)
        .await
        .unwrap();
    assert!(report.classrooms.is_empty());
    assert!(class_rows(&pool, &c.id).await > 0);
}

#[tokio::test]
async fn lifecycle_removes_expired_credentials_but_keeps_used_invitations() {
    let u = users().await;
    let db = Database::new(u.db.clone());
    let now = now() as i64;
    sqlx::raw_sql(&format!(
        "INSERT INTO sessions VALUES('expired','{owner}',{past}),('current','{owner}',{future});
         INSERT INTO password_resets(token_hash,teacher_id,expires_at) VALUES('old-reset','{owner}',{past});
         INSERT INTO registration_tokens(id,label,token_hash,created_by,expires_at,revoked,revoked_at)
         VALUES('lapsed','Alt','h1','{owner}',{long_ago},0,NULL),
               ('revoked','Widerrufen','h2','{owner}',{future},1,{long_ago}),
               ('recent','Kürzlich','h3','{owner}',{past},0,NULL),
               ('valid','Gültig','h4','{owner}',{future},0,NULL);",
        owner = u.owner_id,
        past = now - 10,
        future = now + 3_600,
        long_ago = now - 31 * DAY,
    ))
    .execute(&u.db)
    .await
    .unwrap();
    let used_before = rows(
        &u.db,
        "SELECT COUNT(*) FROM registration_tokens WHERE id IN (SELECT token_id FROM registration_redemptions) AND ?='x'",
        "x",
    )
    .await;
    assert_eq!(used_before, 2);
    // Used invitations are old as well, but stay for attribution.
    sqlx::query("UPDATE registration_tokens SET expires_at=? WHERE id IN (SELECT token_id FROM registration_redemptions)")
        .bind(now - 365 * DAY)
        .execute(&u.db)
        .await
        .unwrap();
    let report = db.run_lifecycle(now).await.unwrap();
    assert_eq!(report.sessions, 1);
    assert_eq!(report.password_resets, 1);
    assert_eq!(report.invitations, 2);
    let mut remaining: Vec<String> =
        sqlx::query_scalar("SELECT id FROM registration_tokens WHERE id NOT IN (SELECT token_id FROM registration_redemptions) ORDER BY id")
            .fetch_all(&u.db)
            .await
            .unwrap();
    remaining.sort();
    assert_eq!(remaining, ["recent", "valid"]);
    assert_eq!(
        rows(
            &u.db,
            "SELECT COUNT(*) FROM registration_tokens WHERE id IN (SELECT token_id FROM registration_redemptions) AND ?='x'",
            "x"
        )
        .await,
        2
    );
    // Signed-in clients keep working.
    let mut owner = u.owner;
    owner.get("/auth/me").await;
    assert_eq!(
        rows(
            &u.db,
            "SELECT COUNT(*) FROM sessions WHERE token_hash=?",
            "current"
        )
        .await,
        1
    );
}

#[tokio::test]
async fn lifecycle_job_runs_at_start_and_stops_on_shutdown() {
    let u = users().await;
    sqlx::query("INSERT INTO sessions VALUES('expired',?,1)")
        .bind(&u.owner_id)
        .execute(&u.db)
        .await
        .unwrap();
    let (shutdown, receiver) = tokio::sync::watch::channel(false);
    let job = crate::db::lifecycle::start(Database::new(u.db.clone()), receiver);
    for _ in 0..100 {
        if rows(
            &u.db,
            "SELECT COUNT(*) FROM sessions WHERE token_hash=?",
            "expired",
        )
        .await
            == 0
        {
            break;
        }
        tokio::task::yield_now().await;
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert_eq!(
        rows(
            &u.db,
            "SELECT COUNT(*) FROM sessions WHERE token_hash=?",
            "expired"
        )
        .await,
        0
    );
    shutdown.send(true).unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(5), job)
        .await
        .expect("job stops on shutdown")
        .unwrap();
}
