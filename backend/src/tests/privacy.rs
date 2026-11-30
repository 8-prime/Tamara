use super::*;
use crate::privacy::Privacy;

const SETUP: &str = "fixture-setup-token-at-least-24-characters";

fn app_with(pool: &SqlitePool, privacy: Privacy) -> Router {
    routes(AppState {
        db: Database::new(pool.clone()),
        backups: None,
        auth: Auth::new(Some(hash(SETUP))),
        privacy: Arc::new(privacy),
    })
}

/// An administrator and a teacher, registered through the default fixture.
async fn accounts(app: &Router) -> (Client, Client, String) {
    let mut admin = Client::new(app.clone());
    admin
        .call(
            "/auth/register",
            "POST",
            registration("privacy-admin@example.test", SETUP),
            200,
        )
        .await;
    let invitation = admin
        .call(
            "/admin/invitations",
            "POST",
            json!({"label":"Lehrkraft"}),
            200,
        )
        .await;
    let mut teacher = Client::new(app.clone());
    let id = teacher
        .call(
            "/auth/register",
            "POST",
            registration(
                "privacy-teacher@example.test",
                invitation["token"].as_str().unwrap(),
            ),
            200,
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    (admin, teacher, id)
}

#[tokio::test]
async fn legal_pages_are_public_and_operator_markdown_is_sanitized() {
    let (_, pool) = fixture().await;
    let mut anonymous = Client::new(app_with(&pool, Privacy::default()));
    let notice = anonymous.get("/legal/privacy").await;
    assert_eq!(notice["is_default"], true);
    assert_eq!(notice["version"].as_str().unwrap().len(), 64);
    let html = notice["html"].as_str().unwrap();
    assert!(html.contains("<h1>Datenschutzhinweise für Tamara</h1>"));
    assert!(html.contains("[Name der Schule]"));
    assert_eq!(anonymous.get("/legal/imprint").await["is_default"], true);

    let hostile = "# Hinweise\n\n<script>alert('x')</script>\n\n<img src=x onerror=alert(1)>\n\n[Kontakt](javascript:alert(2)) [Schule](https://schule.example)";
    let mut anonymous = Client::new(app_with(
        &pool,
        Privacy::new(
            Some(hostile.into()),
            Some("# Impressum\n\n<b>Schule</b>".into()),
            true,
        ),
    ));
    let notice = anonymous.get("/legal/privacy").await;
    assert_eq!(notice["is_default"], false);
    let html = notice["html"].as_str().unwrap();
    for forbidden in ["<script", "<img", "javascript:", "onerror=alert(1)>"] {
        assert!(!html.contains(forbidden), "{forbidden}: {html}");
    }
    assert!(html.contains("&lt;script&gt;"));
    assert!(html.contains("<a href=\"https://schule.example\""));
    let imprint = anonymous.get("/legal/imprint").await;
    assert!(
        imprint["html"]
            .as_str()
            .unwrap()
            .contains("&lt;b&gt;Schule&lt;/b&gt;")
    );
}

#[tokio::test]
async fn registration_requires_and_records_the_privacy_acknowledgement() {
    let (app, pool) = fixture().await;
    let mut admin = Client::new(app.clone());
    let mut form = registration("first@example.test", SETUP);
    form["privacy_accepted"] = json!(false);
    let refused = admin
        .call("/auth/register", "POST", form.clone(), 400)
        .await;
    assert!(
        refused["error"]
            .as_str()
            .unwrap()
            .contains("Datenschutzhinweise")
    );
    form.as_object_mut().unwrap().remove("privacy_accepted");
    admin
        .call("/auth/register", "POST", form.clone(), 400)
        .await;
    // A form that showed an outdated notice must be reloaded.
    form["privacy_accepted"] = json!(true);
    form["privacy_version"] = json!("0".repeat(64));
    admin
        .call("/auth/register", "POST", form.clone(), 409)
        .await;
    assert_eq!(admin.get("/auth/status").await["setup_required"], true);

    let version = admin.get("/legal/privacy").await["version"].clone();
    form["privacy_version"] = version.clone();
    let teacher = admin.call("/auth/register", "POST", form, 200).await;
    let stored: (String, i64) = sqlx::query_as(
        "SELECT version, acknowledged_at FROM privacy_acknowledgements WHERE teacher_id=?",
    )
    .bind(teacher["id"].as_str().unwrap())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(json!(stored.0), version);
    assert!((stored.1 - now() as i64).abs() < 60);
    let notices = admin.get("/auth/me/notices").await;
    assert_eq!(notices["privacy"]["version"], version);
    assert_eq!(notices["privacy"]["acknowledged_at"], json!(stored.1));
    assert_eq!(notices["admin_actions"], json!([]));
}

#[tokio::test]
async fn a_changed_notice_is_shown_until_acknowledged_without_blocking_access() {
    let (app, pool) = fixture().await;
    let (_, mut teacher, id) = accounts(&app).await;
    let first = teacher.get("/auth/me/notices").await["privacy"].clone();
    assert!(first["acknowledged_at"].is_i64());

    // The operator publishes a new text; the same session now sees a new version.
    let updated = app_with(
        &pool,
        Privacy::new(Some("# Neue Fassung".into()), None, true),
    );
    teacher.app = updated;
    let pending = teacher.get("/auth/me/notices").await["privacy"].clone();
    assert_ne!(pending["version"], first["version"]);
    assert!(pending["acknowledged_at"].is_null());
    assert_eq!(pending["previously_acknowledged"], true);
    // Data stays available while the acknowledgement is outstanding.
    teacher.get("/classrooms").await;
    teacher
        .call(
            "/auth/me/privacy",
            "PUT",
            json!({"version": first["version"]}),
            409,
        )
        .await;
    teacher
        .call(
            "/auth/me/privacy",
            "PUT",
            json!({"version": pending["version"]}),
            204,
        )
        .await;
    teacher
        .call(
            "/auth/me/privacy",
            "PUT",
            json!({"version": pending["version"]}),
            204,
        )
        .await;
    assert!(teacher.get("/auth/me/notices").await["privacy"]["acknowledged_at"].is_i64());
    let versions: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM privacy_acknowledgements WHERE teacher_id=?")
            .bind(&id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(versions, 2, "earlier acknowledgements are kept");
}

#[tokio::test]
async fn administrator_actions_are_shown_to_the_teacher_until_dismissed() {
    let (app, pool) = fixture().await;
    let (mut admin, mut teacher, id) = accounts(&app).await;
    let admin_id = admin.get("/auth/me").await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let account = format!("/admin/accounts/{id}");
    admin
        .call(
            &format!("{account}/password-reset"),
            "POST",
            Value::Null,
            200,
        )
        .await;
    admin
        .call(
            &format!("{account}/email"),
            "PUT",
            json!({"email":"renamed@example.test"}),
            200,
        )
        .await;
    // Saving the unchanged address or role is not an action worth reporting.
    admin
        .call(
            &format!("{account}/email"),
            "PUT",
            json!({"email":"renamed@example.test"}),
            200,
        )
        .await;
    admin
        .call(&account, "PATCH", json!({"is_admin":true}), 204)
        .await;
    admin
        .call(&account, "PATCH", json!({"is_admin":true}), 204)
        .await;
    admin
        .call(&account, "PATCH", json!({"is_admin":false}), 204)
        .await;
    // An administrator's changes to their own account need no notice.
    admin
        .call(
            &format!("/admin/accounts/{admin_id}"),
            "PATCH",
            json!({"is_admin":true}),
            204,
        )
        .await;
    assert_eq!(
        admin.get("/auth/me/notices").await["admin_actions"],
        json!([])
    );

    let notices = teacher.get("/auth/me/notices").await["admin_actions"].clone();
    let kinds: Vec<_> = notices
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["kind"].as_str().unwrap())
        .collect();
    assert_eq!(
        kinds,
        [
            "password_reset_issued",
            "email_changed",
            "admin_granted",
            "admin_revoked"
        ]
    );
    let serialized = notices.to_string();
    assert!(
        !serialized.contains(&admin_id),
        "no administrator identity: {serialized}"
    );
    assert!(notices[0]["created_at"].is_i64());

    let first = notices[0]["id"].as_str().unwrap();
    admin
        .call(
            &format!("/auth/me/notices/{first}"),
            "DELETE",
            Value::Null,
            404,
        )
        .await;
    teacher
        .call(
            &format!("/auth/me/notices/{first}"),
            "DELETE",
            Value::Null,
            204,
        )
        .await;
    teacher
        .call(
            &format!("/auth/me/notices/{first}"),
            "DELETE",
            Value::Null,
            404,
        )
        .await;
    let remaining = teacher.get("/auth/me/notices").await["admin_actions"].clone();
    assert_eq!(remaining.as_array().unwrap().len(), 3);
    // Notices disappear with the account.
    sqlx::query("DELETE FROM teachers WHERE id=?")
        .bind(&id)
        .execute(&pool)
        .await
        .unwrap();
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM account_notices")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(left, 0);
}

#[derive(Clone)]
struct Captured(Arc<std::sync::Mutex<Vec<u8>>>);
impl std::io::Write for Captured {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for Captured {
    type Writer = Self;
    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

/// Reads every logged pupil-level endpoint and returns the captured log.
async fn read_everything(log_reads: bool) -> (String, String) {
    let buffer = Captured(Arc::new(std::sync::Mutex::new(Vec::new())));
    let subscriber = tracing_subscriber::fmt()
        .without_time()
        .with_ansi(false)
        .with_writer(buffer.clone())
        .finish();
    // tokio::test runs on one thread, so the scoped subscriber sees every event.
    let _guard = tracing::subscriber::set_default(subscriber);
    let (_, pool) = fixture().await;
    let app = app_with(&pool, Privacy::new(None, None, log_reads));
    let (_, mut teacher, _) = accounts(&app).await;
    let class = teacher
        .call(
            "/classrooms",
            "POST",
            json!({"name":"Lesen 1a","school_year":"2026/27"}),
            200,
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let prefix = format!("/classrooms/{class}");
    teacher
        .call(
            &format!("{prefix}/students"),
            "POST",
            json!({"names":["Geheimname Kind"]}),
            200,
        )
        .await;
    let pupil = teacher.get(&format!("{prefix}/workspace")).await["students"][0]["id"].clone();
    teacher
        .call(
            &format!("{prefix}/notes"),
            "POST",
            json!({"student_id":pupil,"content":"GEHEIMER_NOTIZINHALT"}),
            200,
        )
        .await;
    let subject = teacher
        .call(
            &format!("{prefix}/subjects"),
            "POST",
            json!({"name":"Mathematik"}),
            200,
        )
        .await["id"]
        .clone();
    let lesson = teacher
        .call(
            "/lessons",
            "POST",
            json!({"classroom_id":class,"subject_id":subject,"lesson_date":"2026-10-29","starts_at":"08:00","ends_at":"08:45"}),
            200,
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    teacher
        .call(
            "/parent-conferences/meeting",
            "PUT",
            json!({"student_id":pupil,"date":"2026-11-03","content":"GEHEIMES_GESPRAECH","attendees":["Mutter"]}),
            204,
        )
        .await;
    teacher
        .raw(
            "/parent-conferences/meeting/documents?name=protokoll.txt",
            "POST",
            json!("GEHEIMES_DOKUMENT"),
            204,
            true,
        )
        .await;

    let homework = teacher
        .call(
            &format!("{prefix}/homework"),
            "POST",
            json!({"subject_id":subject,"title":"Übung","due_date":"2026-11-05"}),
            200,
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();

    teacher.get(&format!("{prefix}/pupil-history")).await;
    teacher
        .get(&format!("{prefix}/attendance/2026-10-29"))
        .await;
    teacher.get(&format!("{prefix}/homework/{homework}")).await;
    teacher.get(&format!("{prefix}/notes")).await;
    teacher
        .get(&format!("/lessons/{lesson}/performances"))
        .await;
    teacher.get("/parent-conferences").await;
    let document = teacher.get("/parent-conferences/meeting/documents").await[0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    teacher
        .raw(
            &format!("/parent-conferences/meeting/documents/{document}"),
            "GET",
            Value::Null,
            200,
            true,
        )
        .await;
    let logs = String::from_utf8(buffer.0.lock().unwrap().clone()).unwrap();
    (logs, class)
}

#[tokio::test]
async fn reads_of_pupil_data_are_logged_with_opaque_ids_only() {
    let (logs, class) = read_everything(true).await;
    let reads: Vec<&str> = logs
        .lines()
        .filter(|l| l.contains("event=\"pupil_data_read\"") || l.contains("event=pupil_data_read"))
        .collect();
    for route in [
        "/api/classrooms/{class}/pupil-history",
        "/api/classrooms/{class}/notes",
        "/api/classrooms/{class}/workspace",
        "/api/classrooms/{class}/attendance/{date}",
        "/api/classrooms/{class}/homework/{homework}",
        "/api/lessons/{lesson}/performances",
        "/api/parent-conferences",
        "/api/parent-conferences/{id}/documents",
        "/api/parent-conferences/{id}/documents/{document}",
    ] {
        let line = reads
            .iter()
            .find(|l| l.ends_with(&format!("route={route}")))
            .unwrap_or_else(|| panic!("missing read of {route}: {logs}"));
        assert!(line.contains("actor_id="), "{line}");
        let expected = if route == "/api/parent-conferences" {
            "-"
        } else {
            class.as_str()
        };
        assert!(line.contains(&format!("classroom_id={expected}")), "{line}");
    }
    assert_eq!(reads.len(), 9, "{logs}");
    for secret in [
        "Geheimname",
        "GEHEIMER_NOTIZINHALT",
        "GEHEIMES_GESPRAECH",
        "GEHEIMES_DOKUMENT",
        "protokoll.txt",
        "privacy-teacher@example.test",
    ] {
        assert!(!logs.contains(secret), "{secret} leaked: {logs}");
    }
}

#[tokio::test]
async fn read_logging_can_be_disabled() {
    let (logs, _) = read_everything(false).await;
    assert!(!logs.contains("pupil_data_read"), "{logs}");
    // Other security events are unaffected.
    assert!(logs.contains("login_succeeded") || logs.contains("account_registered"));
}
