use super::*;
use std::io::{Cursor, Read};

const SETUP: &str = "fixture-setup-token-at-least-24-characters";

fn unzip(bytes: &[u8]) -> HashMap<String, Vec<u8>> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    (0..archive.len())
        .map(|index| {
            let mut file = archive.by_index(index).unwrap();
            let mut content = Vec::new();
            file.read_to_end(&mut content).unwrap();
            (file.name().to_owned(), content)
        })
        .collect()
}

fn json_entry(files: &HashMap<String, Vec<u8>>, name: &str) -> Value {
    serde_json::from_slice(files.get(name).unwrap_or_else(|| panic!("missing {name}"))).unwrap()
}

async fn send(client: &Client, path: &str, method: &str, body: Body, guard: bool) -> Response {
    let mut request = Request::builder()
        .method(method)
        .uri(format!("/api{path}"))
        .header("cookie", &client.cookie);
    if guard {
        request = request.header("x-tamara-request", "1");
    }
    if method == "POST" {
        request = request.header("content-type", "application/json");
    } else {
        request = request.header("content-type", "application/octet-stream");
    }
    client
        .app
        .clone()
        .oneshot(request.body(body).unwrap())
        .await
        .unwrap()
}

async fn bytes(response: Response) -> Vec<u8> {
    response
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec()
}

struct School {
    owner: Client,
    editor: Client,
    outsider: Client,
    db: SqlitePool,
    owner_id: String,
    prefix: String,
    class: String,
    pupil: String,
    twin: String,
}

async fn school(app: Router, db: SqlitePool) -> School {
    let mut owner = Client::new(app.clone());
    let owner_id = owner
        .call(
            "/auth/register",
            "POST",
            registration("export-owner@example.test", SETUP),
            200,
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let mut editor = Client::new(app.clone());
    let mut outsider = Client::new(app.clone());
    for (client, email) in [
        (&mut editor, "export-editor@example.test"),
        (&mut outsider, "export-outsider@example.test"),
    ] {
        let invite = owner
            .call(
                "/admin/invitations",
                "POST",
                json!({"label":"Kollegium"}),
                200,
            )
            .await;
        client
            .call(
                "/auth/register",
                "POST",
                registration(email, invite["token"].as_str().unwrap()),
                200,
            )
            .await;
    }
    let class = owner
        .call(
            "/classrooms",
            "POST",
            json!({"name":"4b","school_year":"2026/27"}),
            200,
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let prefix = format!("/classrooms/{class}");
    owner
        .call(
            &format!("{prefix}/students"),
            "POST",
            json!({"names":["Mia Müller","Mia Müller"]}),
            200,
        )
        .await;
    let workspace = owner.get(&format!("{prefix}/workspace")).await;
    let pupil = workspace["students"][0]["id"].as_str().unwrap().to_owned();
    let twin = workspace["students"][1]["id"].as_str().unwrap().to_owned();
    owner
        .call(
            &format!("{prefix}/teachers"),
            "POST",
            json!({"email":"export-editor@example.test"}),
            204,
        )
        .await;
    School {
        owner,
        editor,
        outsider,
        db,
        owner_id,
        prefix,
        class,
        pupil,
        twin,
    }
}

/// Records for the pupil in every feature, plus distinct records for the
/// identically named twin that must never appear in the pupil's export.
async fn seed(s: &mut School) {
    let (db, class, owner) = (s.db.clone(), s.class.clone(), s.owner_id.clone());
    let (db, class, owner) = (&db, class.as_str(), owner.as_str());
    for statement in [
        "INSERT INTO subjects(id,classroom_id,name) VALUES('subject',?1,'Mathematik')",
        "INSERT INTO timetable_entries(id,teacher_id,classroom_id,subject_id,weekday,starts_at,ends_at,room,valid_from,valid_until)
         VALUES('entry',?2,?1,'subject',1,'08:00','08:45','R 12','2026-08-01','2027-07-31')",
        "INSERT INTO lessons(id,timetable_entry_id,teacher_id,classroom_id,subject_id,scheduled_date,lesson_date,starts_at,ends_at,topic)
         VALUES('lesson','entry',?2,?1,'subject','2026-11-02','2026-11-02','08:00','08:45','Brüche')",
        "INSERT INTO homework(id,classroom_id,subject_id,title,description,due_date,created_by)
         VALUES('homework',?1,'subject','Seite 12','Aufgaben 1-3','2026-11-04',?2)",
        "INSERT INTO homework_worksheets(homework_id,name,content) VALUES('homework','blatt.pdf',x'25504446')",
        "INSERT INTO class_tasks(id,classroom_id,title,completion_mode,created_by) VALUES('task',?1,'Elternbrief zurück','per_pupil',?2)",
        "INSERT INTO class_tasks(id,classroom_id,title,completion_mode,created_by) VALUES('once',?1,'Tafel putzen','once',?2)",
    ] {
        sqlx::query(statement).bind(class).bind(owner).execute(db).await.unwrap();
    }
    for (student, suffix, status, quality) in [
        (s.pupil.as_str(), "PUPIL", "absent", "partially_correct"),
        (s.twin.as_str(), "TWIN", "present", "all_correct"),
    ] {
        sqlx::query("INSERT INTO attendance(classroom_id,student_id,attendance_date,status,updated_by) VALUES(?,?,'2026-11-02',?,?)")
            .bind(class).bind(student).bind(status).bind(owner).execute(db).await.unwrap();
        sqlx::query("INSERT INTO lesson_performances(lesson_id,classroom_id,student_id,rating,observation,updated_by) VALUES('lesson',?,?,3,?,?)")
            .bind(class).bind(student).bind(format!("OBSERVATION_{suffix}")).bind(owner).execute(db).await.unwrap();
        sqlx::query("INSERT INTO homework_submissions(homework_id,classroom_id,student_id,handed_in_at,quality,note) VALUES('homework',?,?,1790000000,?,?)")
            .bind(class).bind(student).bind(quality).bind(format!("HOMEWORK_NOTE_{suffix}")).execute(db).await.unwrap();
        sqlx::query("INSERT INTO class_task_pupils(task_id,classroom_id,student_id,completed_at) VALUES('task',?,?,1790000000)")
            .bind(class).bind(student).execute(db).await.unwrap();
        sqlx::query("INSERT INTO student_notes(id,classroom_id,student_id,content,created_by,updated_by,lesson_id) VALUES(?,?,?,?,?,?,'lesson')")
            .bind(format!("note-{suffix}")).bind(class).bind(student).bind(format!("NOTE_{suffix}")).bind(owner).bind(owner).execute(db).await.unwrap();
    }
    let prefix = s.prefix.clone();
    let catalog = s.owner.get("/criteria").await;
    let (yes, no) = (
        catalog["criteria"][0]["id"].clone(),
        catalog["criteria"][1]["id"].clone(),
    );
    for (name, changes) in [
        (
            "Herbst",
            json!([{"student_id":s.pupil,"criterion_id":yes,"value":"yes","achieved_on":"2026-11-01"},{"student_id":s.pupil,"criterion_id":no,"value":"no"},{"student_id":s.twin,"criterion_id":no,"value":"yes","achieved_on":"2026-11-01"}]),
        ),
        (
            "Frühjahr/2",
            json!([{"student_id":s.pupil,"criterion_id":no,"value":"yes","achieved_on":"2027-03-01"}]),
        ),
    ] {
        let period = s
            .owner
            .call(
                &format!("{prefix}/periods"),
                "POST",
                json!({"name":name}),
                200,
            )
            .await;
        s.owner
            .call(
                &format!(
                    "{prefix}/periods/{}/assessments",
                    period["id"].as_str().unwrap()
                ),
                "PATCH",
                json!({"changes":changes}),
                204,
            )
            .await;
    }
    let periods: Vec<String> = sqlx::query_scalar("SELECT id FROM periods WHERE name='Herbst'")
        .fetch_all(db)
        .await
        .unwrap();
    for (by_editor, id, content, student) in [
        (false, "owner-meeting", "OWNER_CONFERENCE", s.pupil.clone()),
        (true, "editor-meeting", "EDITOR_CONFERENCE", s.pupil.clone()),
        (false, "twin-meeting", "TWIN_CONFERENCE", s.twin.clone()),
    ] {
        let client = if by_editor {
            &mut s.editor
        } else {
            &mut s.owner
        };
        client
            .call(
                &format!("/parent-conferences/{id}"),
                "PUT",
                json!({"student_id":student,"date":"2026-11-03","content":content,"attendees":["Mutter","Vater"]}),
                204,
            )
            .await;
    }
    s.owner
        .call(
            "/parent-conferences/owner-meeting/review",
            "POST",
            json!({"period_id":periods[0]}),
            204,
        )
        .await;
    for (client, meeting, name, content) in [
        (
            &s.owner,
            "owner-meeting",
            "Protokoll.pdf",
            b"OWNER_DOC_1".as_slice(),
        ),
        (
            &s.owner,
            "owner-meeting",
            "Protokoll.pdf",
            b"OWNER_DOC_2".as_slice(),
        ),
        (&s.owner, "owner-meeting", "..", b"DOTS".as_slice()),
        (
            &s.editor,
            "editor-meeting",
            "Notiz:<1>.txt",
            b"EDITOR_DOC".as_slice(),
        ),
    ] {
        let response = send(
            client,
            &format!(
                "/parent-conferences/{meeting}/documents?name={}",
                urlencode(name)
            ),
            "POST",
            Body::from(content.to_vec()),
            true,
        )
        .await;
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
    }
}

fn urlencode(text: &str) -> String {
    text.bytes().map(|b| format!("%{b:02X}")).collect()
}

fn assert_safe_entries(files: &HashMap<String, Vec<u8>>) {
    for name in files.keys() {
        assert!(!name.starts_with('/'), "{name}");
        assert!(!name.contains('\\') && !name.contains(':'), "{name}");
        for component in name.split('/') {
            assert!(
                !component.is_empty() && !component.trim_matches('.').is_empty(),
                "{name}"
            );
        }
    }
}

#[tokio::test]
async fn pupil_export_contains_every_record_and_respects_roles() {
    let logs = security_logs();
    let (app, db) = fixture().await;
    let mut s = school(app.clone(), db).await;
    seed(&mut s).await;
    let path = format!("{}/students/{}/export", s.prefix, s.pupil);

    let response = send(&s.owner, &path, "GET", Body::empty(), false).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CONTENT_TYPE], "application/zip");
    let disposition = response.headers()[header::CONTENT_DISPOSITION]
        .to_str()
        .unwrap()
        .to_owned();
    assert!(disposition.starts_with("attachment; filename=\"Datenauskunft-Mia_M_ller.zip\""));
    assert!(disposition.contains("filename*=UTF-8''Datenauskunft-Mia%20M%C3%BCller.zip"));
    let files = unzip(&bytes(response).await);
    assert_safe_entries(&files);
    let data = json_entry(&files, "data.json");
    assert_eq!(data["format"], "tamara-pupil-export");
    assert_eq!(data["parent_conference_scope"], "all_teachers");
    assert_eq!(data["pupil"]["id"], s.pupil);
    assert_eq!(data["pupil"]["name"], "Mia Müller");
    assert_eq!(data["classroom"]["school_year"], "2026/27");
    let periods = data["assessment_periods"].as_array().unwrap();
    assert_eq!(periods.len(), 2);
    assert_eq!(
        periods[0]["pdf_file"],
        "Lernentwicklung/01-Mathematik-Herbst.pdf"
    );
    assert_eq!(
        periods[1]["pdf_file"],
        "Lernentwicklung/02-Mathematik-Frühjahr_2.pdf"
    );
    for period in periods {
        assert!(files[period["pdf_file"].as_str().unwrap()].starts_with(b"%PDF"));
    }
    let assessments = data["competency_assessments"].as_array().unwrap();
    assert_eq!(assessments.len(), 3);
    assert!(
        assessments
            .iter()
            .any(|a| a["period_name"] == "Herbst" && a["value"] == "no")
    );
    assert!(
        assessments
            .iter()
            .any(|a| a["achieved_on"] == "2027-03-01" && a["label"].is_string())
    );
    assert_eq!(
        data["attendance"],
        json!([{"date":"2026-11-02","status":"absent","updated_at":data["attendance"][0]["updated_at"]}])
    );
    let performance = &data["lesson_performances"][0];
    assert_eq!(
        (
            performance["rating"].as_i64(),
            performance["observation"].as_str()
        ),
        (Some(3), Some("OBSERVATION_PUPIL"))
    );
    assert_eq!(performance["subject"], "Mathematik");
    assert_eq!(performance["topic"], "Brüche");
    let homework = &data["homework_submissions"][0];
    assert_eq!(homework["quality"], "partially_correct");
    assert_eq!(homework["note"], "HOMEWORK_NOTE_PUPIL");
    assert_eq!(homework["handed_in_at"], 1_790_000_000);
    assert_eq!(homework["title"], "Seite 12");
    let tasks = data["class_task_completions"].as_array().unwrap();
    assert_eq!(tasks.len(), 1, "class-wide tasks are not about the pupil");
    assert_eq!(tasks[0]["completed_at"], 1_790_000_000);
    assert_eq!(data["notes"].as_array().unwrap().len(), 1);
    assert_eq!(data["notes"][0]["content"], "NOTE_PUPIL");
    assert_eq!(data["notes"][0]["lesson_id"], "lesson");
    let conferences = data["parent_conferences"].as_array().unwrap();
    assert_eq!(conferences.len(), 2);
    let own = conferences
        .iter()
        .find(|c| c["content"] == "OWNER_CONFERENCE")
        .unwrap();
    assert_eq!(own["attendees"], json!(["Mutter", "Vater"]));
    assert_eq!(own["teacher_name"], "Lehrkraft Test");
    assert_eq!(own["review_snapshot"]["period_name"], "Herbst");
    assert_eq!(
        own["review_snapshot"]["assessments"]
            .as_array()
            .unwrap()
            .len(),
        354
    );
    let documents = own["documents"].as_array().unwrap();
    assert_eq!(documents.len(), 3);
    let document_files: Vec<&str> = documents
        .iter()
        .map(|d| d["file"].as_str().unwrap())
        .collect();
    assert_eq!(files[document_files[0]], b"OWNER_DOC_1");
    assert_eq!(files[document_files[1]], b"OWNER_DOC_2");
    assert_eq!(files[document_files[2]], b"DOTS");
    assert_ne!(
        document_files[0], document_files[1],
        "duplicate names stay distinct"
    );
    assert!(document_files[2].ends_with("/03-Dokument"));
    let foreign = conferences
        .iter()
        .find(|c| c["content"] == "EDITOR_CONFERENCE")
        .unwrap();
    assert!(files[foreign["documents"][0]["file"].as_str().unwrap()] == b"EDITOR_DOC");
    assert!(
        foreign["documents"][0]["file"]
            .as_str()
            .unwrap()
            .ends_with("01-Notiz__1_.txt")
    );
    let html = String::from_utf8(files["Zusammenfassung.html"].clone()).unwrap();
    for expected in [
        "Mia Müller",
        "OBSERVATION_PUPIL",
        "NOTE_PUPIL",
        "EDITOR_CONFERENCE",
        "teilweise korrekt",
        "Herbst",
    ] {
        assert!(html.contains(expected), "summary lacks {expected}");
    }
    let everything: Vec<u8> = files.values().flatten().copied().collect();
    let everything = String::from_utf8_lossy(&everything);
    for twin in ["TWIN", &s.twin] {
        assert!(!everything.contains(twin), "twin data leaked: {twin}");
    }
    assert!(!everything.contains("export-owner@example.test"));

    // Editors export too, but only their own parent conferences.
    let editor_files = unzip(&s.editor.raw(&path, "GET", Value::Null, 200, false).await);
    let editor_data = json_entry(&editor_files, "data.json");
    assert_eq!(editor_data["parent_conference_scope"], "requester_only");
    assert_eq!(
        editor_data["parent_conferences"].as_array().unwrap().len(),
        1
    );
    assert_eq!(
        editor_data["parent_conferences"][0]["content"],
        "EDITOR_CONFERENCE"
    );
    assert_eq!(editor_data["notes"], data["notes"]);
    assert!(!editor_files.values().any(|f| f == b"OWNER_DOC_1"));
    assert!(
        String::from_utf8_lossy(&editor_files["Zusammenfassung.html"]).contains("nur deren eigene")
    );

    s.outsider.call(&path, "GET", Value::Null, 404).await;
    Client::new(app.clone())
        .call(&path, "GET", Value::Null, 401)
        .await;
    s.owner
        .call(
            &format!("{}/students/missing/export", s.prefix),
            "GET",
            Value::Null,
            404,
        )
        .await;
    // A pupil id cannot be combined with another accessible class.
    let other = s
        .owner
        .call(
            "/classrooms",
            "POST",
            json!({"name":"1a","school_year":"2026/27"}),
            200,
        )
        .await;
    s.owner
        .call(
            &format!(
                "/classrooms/{}/students/{}/export",
                other["id"].as_str().unwrap(),
                s.pupil
            ),
            "GET",
            Value::Null,
            404,
        )
        .await;
    let editor_id: String =
        sqlx::query_scalar("SELECT id FROM teachers WHERE email='export-editor@example.test'")
            .fetch_one(&s.db)
            .await
            .unwrap();
    s.owner
        .call(
            &format!("{}/teachers/{editor_id}", s.prefix),
            "DELETE",
            Value::Null,
            204,
        )
        .await;
    s.editor.call(&path, "GET", Value::Null, 404).await;

    // The buffer is shared with parallel tests: look at this owner's events.
    let logs = String::from_utf8(logs.0.lock().unwrap().clone()).unwrap();
    let actor = format!("actor_id={}", s.owner_id);
    let own: Vec<&str> = logs.lines().filter(|l| l.contains(&actor)).collect();
    assert!(
        own.iter()
            .any(|l| l.contains("pupil_data_exported") && l.contains("role=owner"))
    );
    assert!(
        own.iter()
            .any(|l| l.contains("parent_conferences_disclosed_in_export") && l.contains("count=1"))
    );
    for private in ["Mia", "OWNER_CONFERENCE", "EDITOR_CONFERENCE", "NOTE_PUPIL"] {
        assert!(!logs.contains(private), "log contains {private}");
    }
}

#[tokio::test]
async fn pupil_export_names_are_sanitized() {
    let (app, db) = fixture().await;
    let s = school(app, db).await;
    sqlx::query("UPDATE students SET name='../../etc/passwd' WHERE id=?")
        .bind(&s.pupil)
        .execute(&s.db)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO periods(id,classroom_id,name,created_by) VALUES('p',?,'..\\..\\C:',?)",
    )
    .bind(&s.class)
    .bind(&s.owner_id)
    .execute(&s.db)
    .await
    .unwrap();
    let response = send(
        &s.owner,
        &format!("{}/students/{}/export", s.prefix, s.pupil),
        "GET",
        Body::empty(),
        false,
    )
    .await;
    let disposition = response.headers()[header::CONTENT_DISPOSITION]
        .to_str()
        .unwrap()
        .to_owned();
    assert!(disposition.starts_with("attachment; filename=\"Datenauskunft-_.._etc_passwd.zip\""));
    assert!(!disposition.contains("%2F"));
    let files = unzip(&bytes(response).await);
    assert_safe_entries(&files);
    assert!(
        files.contains_key("Lernentwicklung/01-Mathematik-_.._C_.pdf"),
        "{:?}",
        files.keys()
    );
}

#[tokio::test]
async fn account_export_contains_only_own_account_data() {
    let (app, db) = fixture().await;
    let mut s = school(app.clone(), db).await;
    seed(&mut s).await;
    let response = send(&s.owner, "/auth/me/export", "GET", Body::empty(), false).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
    assert!(
        response.headers()[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .starts_with("attachment;")
    );
    let text = String::from_utf8(bytes(response).await).unwrap();
    let data: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(data["format"], "tamara-account-export");
    assert_eq!(data["account"]["id"], s.owner_id);
    assert_eq!(data["account"]["email"], "export-owner@example.test");
    assert_eq!(data["account"]["is_admin"], true);
    assert_eq!(
        data["account"]["roles"],
        json!(["teacher", "administrator"])
    );
    assert!(data["account"]["created_at"].is_i64());
    assert!(data["account"]["last_active_day"].is_string());
    assert_eq!(
        data["classroom_memberships"],
        json!([{"classroom_id":s.class,"classroom_name":"4b","school_year":"2026/27","role":"owner"}])
    );
    assert_eq!(data["timetable_entries"][0]["room"], "R 12");
    assert_eq!(data["lessons"][0]["topic"], "Brüche");
    let invitations = data["invitations_created"].as_array().unwrap();
    assert_eq!(invitations.len(), 2);
    assert_eq!(invitations[0]["revoked"], false);
    assert!(invitations[0].get("used_by").is_none());
    for foreign in [
        "Mia",
        "NOTE_",
        "OBSERVATION",
        "CONFERENCE",
        "export-editor@",
        "export-outsider@",
        "argon2",
        "hash",
    ] {
        assert!(!text.contains(foreign), "account export contains {foreign}");
    }
    let editor = s.editor.get("/auth/me/export").await;
    assert_eq!(editor["account"]["is_admin"], false);
    assert_eq!(editor["classroom_memberships"][0]["role"], "editor");
    assert_eq!(editor["invitations_created"], json!([]));
    assert_eq!(editor["timetable_entries"], json!([]));
    Client::new(app)
        .call("/auth/me/export", "GET", Value::Null, 401)
        .await;
}

#[tokio::test]
async fn school_export_returns_all_records_without_secrets_and_cleans_up() {
    let root = std::env::temp_dir().join(format!("tamara-school-export-{}", id()));
    std::fs::create_dir_all(&root).unwrap();
    let database = root.join("tamara.sqlite");
    let pool = SqlitePoolOptions::new()
        .connect_with(
            SqliteConnectOptions::new()
                .filename(&database)
                .create_if_missing(true)
                .journal_mode(sqlx::sqlite::SqliteJournalMode::Wal),
        )
        .await
        .unwrap();
    let (app, db) = fixture_database(pool).await;
    let mut s = school(app.clone(), db.clone()).await;
    seed(&mut s).await;
    // Columns and tables for second factors must never leave the server.
    sqlx::query("ALTER TABLE teachers ADD COLUMN totp_secret TEXT")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE teachers SET totp_secret='TOTP_SEED_VALUE'")
        .execute(&db)
        .await
        .unwrap();
    // The real two-factor tables (migration 0015) are excluded as a whole.
    sqlx::query(
        "INSERT INTO totp_credentials(teacher_id, secret_ciphertext)
         SELECT id, CAST('TOTP_CIPHERTEXT_VALUE' AS BLOB) FROM teachers LIMIT 1;
         INSERT INTO totp_recovery_codes(teacher_id, code_hash)
         SELECT id, 'RECOVERY_CODE_VALUE' FROM teachers LIMIT 1;",
    )
    .execute(&db)
    .await
    .unwrap();
    let editor_id: String =
        sqlx::query_scalar("SELECT id FROM teachers WHERE email='export-editor@example.test'")
            .fetch_one(&db)
            .await
            .unwrap();
    s.owner
        .call(
            &format!("/admin/accounts/{editor_id}/password-reset"),
            "POST",
            Value::Null,
            200,
        )
        .await;
    let mut secrets: Vec<String> = sqlx::query_scalar(
        "SELECT password_hash FROM teachers UNION ALL SELECT token_hash FROM sessions
         UNION ALL SELECT token_hash FROM registration_tokens UNION ALL SELECT token_hash FROM password_resets",
    )
    .fetch_all(&db)
    .await
    .unwrap();
    assert!(secrets.len() >= 7);
    secrets.extend([
        "TOTP_SEED_VALUE".into(),
        "RECOVERY_CODE_VALUE".into(),
        "TOTP_CIPHERTEXT_VALUE".into(),
        "$argon2".into(),
    ]);

    let password = json!({"password":"long-test-password-123"});
    s.editor
        .call("/admin/export", "POST", password.clone(), 403)
        .await;
    s.owner
        .raw("/admin/export", "POST", password.clone(), 403, false)
        .await;
    s.owner
        .call(
            "/admin/export",
            "POST",
            json!({"password":"wrong-password-123"}),
            403,
        )
        .await;
    Client::new(app.clone())
        .call("/admin/export", "POST", password.clone(), 401)
        .await;

    let response = send(
        &s.owner,
        "/admin/export",
        "POST",
        Body::from(password.to_string()),
        true,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CONTENT_TYPE], "application/zip");
    let length: usize = response.headers()[header::CONTENT_LENGTH]
        .to_str()
        .unwrap()
        .parse()
        .unwrap();
    let archive = bytes(response).await;
    assert_eq!(archive.len(), length);
    // The archive was streamed from a private staging directory that is gone.
    let exports = root.join("tamara.sqlite.exports");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&exports).unwrap().permissions().mode() & 0o777,
            0o700
        );
    }
    assert_eq!(std::fs::read_dir(&exports).unwrap().count(), 0);

    let files = unzip(&archive);
    assert_safe_entries(&files);
    assert!(String::from_utf8_lossy(&files["README.txt"]).contains("tables/<name>.json"));
    let manifest = json_entry(&files, "manifest.json");
    let tables: HashSet<&str> = manifest["tables"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["table"].as_str().unwrap())
        .collect();
    for expected in [
        "teachers",
        "classrooms",
        "classroom_teachers",
        "students",
        "periods",
        "math_assessments",
        "attendance",
        "subjects",
        "homework",
        "homework_submissions",
        "homework_worksheets",
        "student_notes",
        "timetable_entries",
        "lessons",
        "lesson_performances",
        "class_tasks",
        "class_task_pupils",
        "conferences",
        "parent_conferences",
        "parent_conference_documents",
        "registration_tokens",
        "usage_counters",
        "math_criteria",
    ] {
        assert!(tables.contains(expected), "missing table {expected}");
        assert!(files.contains_key(&format!("tables/{expected}.json")));
    }
    for excluded in [
        "sessions",
        "password_resets",
        "totp_recovery_codes",
        "_sqlx_migrations",
    ] {
        assert!(!tables.contains(excluded), "exported {excluded}");
    }
    let teachers = json_entry(&files, "tables/teachers.json");
    assert_eq!(teachers.as_array().unwrap().len(), 3);
    for teacher in teachers.as_array().unwrap() {
        let keys: HashSet<&str> = teacher
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            keys,
            HashSet::from(["id", "name", "email", "created_at", "is_admin"])
        );
    }
    let invitations = json_entry(&files, "tables/registration_tokens.json");
    assert_eq!(invitations.as_array().unwrap().len(), 2);
    assert!(invitations[0].get("token_hash").is_none());
    assert!(invitations[0]["label"].is_string());
    let notes = json_entry(&files, "tables/student_notes.json");
    assert_eq!(notes.as_array().unwrap().len(), 2);
    let worksheets = json_entry(&files, "tables/homework_worksheets.json");
    let worksheet = worksheets[0]["content"]["file"].as_str().unwrap();
    assert_eq!(files[worksheet], b"%PDF");
    assert_eq!(worksheets[0]["content"]["size"], 4);
    assert!(worksheet.ends_with("-content-blatt.pdf"));
    let documents = json_entry(&files, "tables/parent_conference_documents.json");
    let mut contents: Vec<&[u8]> = documents
        .as_array()
        .unwrap()
        .iter()
        .map(|d| files[d["content"]["file"].as_str().unwrap()].as_slice())
        .collect();
    contents.sort();
    assert_eq!(
        contents,
        vec![
            b"DOTS".as_slice(),
            b"EDITOR_DOC",
            b"OWNER_DOC_1",
            b"OWNER_DOC_2"
        ]
    );
    let conferences = json_entry(&files, "tables/parent_conferences.json");
    assert_eq!(conferences.as_array().unwrap().len(), 3);
    let everything: Vec<u8> = files.values().flatten().copied().collect();
    let everything = String::from_utf8_lossy(&everything);
    for secret in &secrets {
        assert!(
            !everything.contains(secret.as_str()),
            "secret exported: {secret}"
        );
    }
    assert!(everything.contains("TWIN_CONFERENCE") && everything.contains("NOTE_PUPIL"));
    db.close().await;
    std::fs::remove_dir_all(root).unwrap();
}
