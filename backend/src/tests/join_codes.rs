use super::*;
use crate::auth::{REGISTRATIONS_PER_CLIENT, REGISTRATIONS_PER_CODE, canonical_code};
use axum::extract::ConnectInfo;
use std::net::SocketAddr;

const SETUP: &str = "fixture-setup-token-at-least-24-characters";
const GENERIC: &str = "Der Registrierungscode ist ungültig, abgelaufen oder bereits verwendet.";

async fn admin() -> (Router, SqlitePool, Client) {
    let (app, pool) = fixture().await;
    let mut admin = Client::new(app.clone());
    admin
        .call(
            "/auth/register",
            "POST",
            registration("admin@example.test", SETUP),
            200,
        )
        .await;
    (app, pool, admin)
}

/// Registers from `ip` and returns status and error message.
async fn register_from(app: &Router, ip: &str, email: &str, code: &str) -> (u16, String) {
    let mut request = Request::builder()
        .method("POST")
        .uri("/api/auth/register")
        .header("content-type", "application/json")
        .header("x-tamara-request", "1")
        .body(Body::from(registration(email, code).to_string()))
        .unwrap();
    request.extensions_mut().insert(ConnectInfo(
        format!("{ip}:4000").parse::<SocketAddr>().unwrap(),
    ));
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status().as_u16();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    let message = serde_json::from_slice::<Value>(&body)
        .ok()
        .and_then(|v| v["error"].as_str().map(str::to_owned))
        .unwrap_or_default();
    (status, message)
}

fn code<'a>(list: &'a Value, id: &Value) -> &'a Value {
    list.as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == *id)
        .unwrap()
}

#[tokio::test]
async fn reusable_codes_are_readable_hashed_and_count_redemptions() {
    let (app, pool, mut admin) = admin().await;
    let created = admin
        .call(
            "/admin/invitations",
            "POST",
            json!({"label":"Kollegium","kind":"reusable","max_uses":3}),
            200,
        )
        .await;
    let token = created["token"].as_str().unwrap();
    assert_eq!(created["kind"], "reusable");
    assert_eq!(created["max_uses"], 3);
    assert_eq!(
        created["expires_at"].as_i64().unwrap() - created["valid_from"].as_i64().unwrap(),
        7 * 86_400
    );
    // 7 groups of 4 Crockford base32 characters: 140 bits.
    let groups: Vec<&str> = token.split('-').collect();
    assert_eq!(groups.len(), 7);
    assert!(groups.iter().all(|g| {
        g.len() == 4
            && g.bytes()
                .all(|b| b"0123456789ABCDEFGHJKMNPQRSTVWXYZ".contains(&b))
    }));
    let stored: String = sqlx::query_scalar("SELECT token_hash FROM registration_tokens")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored, hash(&canonical_code(token)));
    assert!(!stored.contains(&token[..4]));

    let first = register_from(&app, "10.0.0.1", "one@example.test", token).await;
    assert_eq!(first.0, 200, "{}", first.1);
    // Typing is forgiving: lowercase, spaces instead of dashes.
    let relaxed = token.to_lowercase().replace('-', " ");
    assert_eq!(
        register_from(&app, "10.0.0.2", "two@example.test", &relaxed)
            .await
            .0,
        200
    );
    let list = admin.get("/admin/invitations").await;
    let entry = code(&list, &created["id"]);
    assert!(entry.get("token").is_none() && entry.get("token_hash").is_none());
    assert_eq!(entry["uses"], 2);
    assert_eq!(entry["status"], "active");
    let names: Vec<&str> = entry["redemptions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Lehrkraft Test", "Lehrkraft Test"]);
    assert!(entry["redemptions"][0]["redeemed_at"].as_i64().unwrap() > 0);

    // Single-use codes keep the long hexadecimal format.
    let single = admin
        .call(
            "/admin/invitations",
            "POST",
            json!({"label":"Einzeln"}),
            200,
        )
        .await;
    assert_eq!(single["kind"], "single");
    assert_eq!(single["max_uses"], 1);
    assert_eq!(single["token"].as_str().unwrap().len(), 64);
}

#[tokio::test]
async fn concurrent_registrations_cannot_exceed_the_last_remaining_use() {
    let (app, pool, mut admin) = admin().await;
    let created = admin
        .call(
            "/admin/invitations",
            "POST",
            json!({"label":"Race","kind":"reusable","max_uses":2}),
            200,
        )
        .await;
    let token = created["token"].as_str().unwrap().to_owned();
    assert_eq!(
        register_from(&app, "10.0.0.1", "first@example.test", &token)
            .await
            .0,
        200
    );
    let mut tasks = vec![];
    for i in 0..4 {
        let (app, token) = (app.clone(), token.clone());
        tasks.push(tokio::spawn(async move {
            register_from(
                &app,
                &format!("10.0.1.{i}"),
                &format!("race{i}@example.test"),
                &token,
            )
            .await
        }));
    }
    let mut statuses = vec![];
    for task in tasks {
        let (status, message) = task.await.unwrap();
        if status == 400 {
            assert_eq!(message, GENERIC);
        }
        statuses.push(status);
    }
    statuses.sort();
    assert_eq!(statuses, [200, 400, 400, 400]);
    let redemptions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM registration_redemptions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(redemptions, 2);
    // Admin + 2 teachers.
    let teachers: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM teachers")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(teachers, 3);
    let list = admin.get("/admin/invitations").await;
    assert_eq!(code(&list, &created["id"])["status"], "exhausted");
    // Exhausted, unknown and other states share one message.
    assert_eq!(
        register_from(&app, "10.0.2.1", "late@example.test", &token).await,
        (400, GENERIC.into())
    );
    assert_eq!(
        register_from(&app, "10.0.2.1", "late@example.test", "AAAA-BBBB").await,
        (400, GENERIC.into())
    );
    // Used-up codes cannot be revoked.
    admin
        .call(
            &format!("/admin/invitations/{}", created["id"].as_str().unwrap()),
            "DELETE",
            Value::Null,
            404,
        )
        .await;
}

#[tokio::test]
async fn validity_window_includes_its_start_and_excludes_its_end() {
    let (app, pool, mut admin) = admin().await;
    let now = now() as i64;
    let scheduled = admin
        .call(
            "/admin/invitations",
            "POST",
            json!({"label":"Später","kind":"reusable","valid_from":now + 3600,"expires_at":now + 7200}),
            200,
        )
        .await;
    let token = scheduled["token"].as_str().unwrap();
    assert_eq!(
        register_from(&app, "10.0.0.1", "early@example.test", token).await,
        (400, GENERIC.into())
    );
    let list = admin.get("/admin/invitations").await;
    assert_eq!(code(&list, &scheduled["id"])["status"], "scheduled");
    // Exactly at its start the code works.
    sqlx::query("UPDATE registration_tokens SET valid_from=unixepoch() WHERE id=?")
        .bind(scheduled["id"].as_str().unwrap())
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        register_from(&app, "10.0.0.1", "start@example.test", token)
            .await
            .0,
        200
    );
    // At its end it no longer does.
    sqlx::query("UPDATE registration_tokens SET expires_at=unixepoch() WHERE id=?")
        .bind(scheduled["id"].as_str().unwrap())
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        register_from(&app, "10.0.0.1", "end@example.test", token).await,
        (400, GENERIC.into())
    );
    let list = admin.get("/admin/invitations").await;
    assert_eq!(code(&list, &scheduled["id"])["status"], "expired");

    // A past start means now; the window may last 90 days but not longer.
    let past = admin
        .call(
            "/admin/invitations",
            "POST",
            json!({"label":"Jetzt","valid_from":now - 600,"expires_at":now + 90 * 86_400}),
            200,
        )
        .await;
    assert!(past["valid_from"].as_i64().unwrap() >= now);
    for invalid in [
        json!({"label":"Zu lang","valid_from":now + 60,"expires_at":now + 60 + 90 * 86_400 + 1}),
        json!({"label":"Verkehrt","valid_from":now + 600,"expires_at":now + 600}),
        json!({"label":"Vergangen","expires_at":now - 1}),
        json!({"label":"Zu früh","valid_from":now + 91 * 86_400}),
        json!({"label":"Mehrfach","kind":"single","max_uses":2}),
        json!({"label":"Null","kind":"reusable","max_uses":0}),
        json!({"label":"Zu viele","kind":"reusable","max_uses":1001}),
        json!({"label":"Art","kind":"many"}),
    ] {
        admin.call("/admin/invitations", "POST", invalid, 400).await;
    }
}

#[tokio::test]
async fn revoking_stops_both_code_types_but_keeps_previous_registrations() {
    let (app, _, mut admin) = admin().await;
    let reusable = admin
        .call(
            "/admin/invitations",
            "POST",
            json!({"label":"Team","kind":"reusable"}),
            200,
        )
        .await;
    let single = admin
        .call("/admin/invitations", "POST", json!({"label":"Eine"}), 200)
        .await;
    let token = reusable["token"].as_str().unwrap();
    let mut teacher = Client::new(app.clone());
    teacher
        .call(
            "/auth/register",
            "POST",
            registration("kept@example.test", token),
            200,
        )
        .await;
    for created in [&reusable, &single] {
        admin
            .call(
                &format!("/admin/invitations/{}", created["id"].as_str().unwrap()),
                "DELETE",
                Value::Null,
                204,
            )
            .await;
        assert_eq!(
            register_from(
                &app,
                "10.0.0.1",
                "revoked@example.test",
                created["token"].as_str().unwrap()
            )
            .await,
            (400, GENERIC.into())
        );
        admin
            .call(
                &format!("/admin/invitations/{}", created["id"].as_str().unwrap()),
                "DELETE",
                Value::Null,
                404,
            )
            .await;
    }
    let list = admin.get("/admin/invitations").await;
    let entry = code(&list, &reusable["id"]);
    assert_eq!(entry["status"], "revoked");
    assert_eq!(entry["uses"], 1);
    assert!(entry["revoked_at"].as_i64().is_some());
    assert_eq!(code(&list, &single["id"])["status"], "revoked");
    // The account created before the revocation still works.
    teacher.get("/auth/me").await;
}

#[tokio::test]
async fn account_deletion_keeps_redemptions_without_the_account() {
    let (app, pool, mut admin) = admin().await;
    let created = admin
        .call(
            "/admin/invitations",
            "POST",
            json!({"label":"Team","kind":"reusable"}),
            200,
        )
        .await;
    let mut teacher = Client::new(app.clone());
    let account = teacher
        .call(
            "/auth/register",
            "POST",
            registration("leaving@example.test", created["token"].as_str().unwrap()),
            200,
        )
        .await;
    let id = account["id"].as_str().unwrap();
    // The leaving teacher is an administrator who issued a code of their own.
    admin
        .call(
            &format!("/admin/accounts/{id}"),
            "PATCH",
            json!({"is_admin":true}),
            204,
        )
        .await;
    let issued = teacher
        .call(
            "/admin/invitations",
            "POST",
            json!({"label":"Von der Kollegin","kind":"reusable"}),
            200,
        )
        .await;
    admin
        .call(
            &format!("/admin/accounts/{id}"),
            "DELETE",
            json!({"password":"long-test-password-123","owned_classroom_ids":[]}),
            204,
        )
        .await;
    let rows: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT token_id, teacher_id FROM registration_redemptions")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(rows, [(created["id"].as_str().unwrap().to_owned(), None)]);
    let list = admin.get("/admin/invitations").await;
    let entry = code(&list, &created["id"]);
    assert_eq!(entry["uses"], 1);
    assert_eq!(entry["redemptions"][0]["teacher_id"], Value::Null);
    assert_eq!(entry["redemptions"][0]["name"], Value::Null);
    // Codes issued by a deleted account stop working.
    assert_eq!(code(&list, &issued["id"])["status"], "revoked");
    assert_eq!(
        register_from(
            &app,
            "10.0.0.1",
            "after@example.test",
            issued["token"].as_str().unwrap()
        )
        .await,
        (400, GENERIC.into())
    );
}

#[tokio::test]
async fn legacy_tokens_become_single_use_codes_after_migration() {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    let mut old = sqlx::migrate!("./migrations");
    old.migrations = std::borrow::Cow::Owned(
        old.migrations
            .iter()
            .filter(|m| m.version < 16)
            .cloned()
            .collect(),
    );
    old.run(&pool).await.unwrap();
    let open = crate::auth::token();
    sqlx::query(
        "INSERT INTO teachers(id,name,email,password_hash,is_admin) VALUES('admin','Admin','admin@example.test','hash',1);
         INSERT INTO teachers(id,name,email,password_hash,is_admin) VALUES('used','Used','used@example.test','hash',0);
         INSERT INTO registration_tokens(id,label,token_hash,created_by,created_at,expires_at) VALUES('open','Open',?,'admin',unixepoch()-60,unixepoch()+3600);
         INSERT INTO registration_tokens(id,label,token_hash,created_by,created_at,expires_at,used_by,used_at) VALUES('done','Done','x','admin',100,200,'used',150);",
    )
    .bind(hash(&open))
    .execute(&pool)
    .await
    .unwrap();
    let (app, pool) = fixture_database(pool).await;
    let rows: Vec<(String, String, Option<i64>, i64, i64)> = sqlx::query_as(
        "SELECT id, kind, max_uses, valid_from, created_at FROM registration_tokens ORDER BY id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    for (_, kind, max_uses, valid_from, created_at) in &rows {
        assert_eq!((kind.as_str(), *max_uses), ("single", Some(1)));
        assert_eq!(valid_from, created_at);
    }
    let redemption: (String, Option<String>, i64) =
        sqlx::query_as("SELECT token_id, teacher_id, redeemed_at FROM registration_redemptions")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(redemption, ("done".into(), Some("used".into()), 150));
    assert_eq!(
        register_from(&app, "10.0.0.1", "legacy@example.test", &open)
            .await
            .0,
        200
    );
    assert_eq!(
        register_from(&app, "10.0.0.2", "again@example.test", &open).await,
        (400, GENERIC.into())
    );
    let statuses: Vec<String> =
        sqlx::query_scalar("SELECT t.id FROM registration_redemptions r JOIN registration_tokens t ON t.id=r.token_id ORDER BY t.id")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(statuses, ["done", "open"]);
}

#[tokio::test]
async fn registration_attempts_are_throttled_per_client_and_per_code() {
    let (app, _, mut admin) = admin().await;
    let created = admin
        .call(
            "/admin/invitations",
            "POST",
            json!({"label":"Team","kind":"reusable"}),
            200,
        )
        .await;
    let valid = created["token"].as_str().unwrap();
    // Successful registrations from a shared school address are not counted.
    for i in 0..REGISTRATIONS_PER_CLIENT + 2 {
        assert_eq!(
            register_from(&app, "10.1.0.1", &format!("school{i}@example.test"), valid)
                .await
                .0,
            200
        );
    }
    for i in 0..REGISTRATIONS_PER_CLIENT {
        assert_eq!(
            register_from(
                &app,
                "10.1.0.2",
                &format!("guess{i}@example.test"),
                &format!("GUESS-{i}")
            )
            .await
            .0,
            400
        );
    }
    assert_eq!(
        register_from(&app, "10.1.0.2", "guess@example.test", "GUESS-X")
            .await
            .0,
        429
    );
    // Even a valid code is refused while the address is throttled.
    assert_eq!(
        register_from(&app, "10.1.0.2", "blocked@example.test", valid)
            .await
            .0,
        429
    );
    assert_eq!(
        register_from(&app, "10.1.0.3", "other@example.test", "GUESS-X")
            .await
            .0,
        400
    );
    // A single code is limited across all addresses.
    for i in 0..REGISTRATIONS_PER_CODE {
        assert_eq!(
            register_from(
                &app,
                &format!("10.2.{}.{}", i / 200, i % 200),
                &format!("spread{i}@example.test"),
                "SHARED-GUESS"
            )
            .await
            .0,
            400
        );
    }
    assert_eq!(
        register_from(&app, "10.3.0.1", "fresh@example.test", "shared guess")
            .await
            .0,
        429,
        "variants of the same code share one limit"
    );
    assert_eq!(
        register_from(&app, "10.3.0.1", "fresh@example.test", "OTHER-GUESS")
            .await
            .0,
        400
    );
}

#[test]
fn client_addresses_use_the_proxy_header_only_when_configured() {
    use crate::api::client_ip;
    let header = axum::http::HeaderName::from_static("x-forwarded-for");
    let mut headers = axum::http::HeaderMap::new();
    headers.insert(&header, "203.0.113.9, 198.51.100.7".parse().unwrap());
    let peer = Some("192.0.2.1:5000".parse().unwrap());
    assert_eq!(client_ip(&headers, None, peer), "192.0.2.1");
    assert_eq!(client_ip(&headers, Some(&header), peer), "198.51.100.7");
    headers.insert(&header, "garbage".parse().unwrap());
    assert_eq!(client_ip(&headers, Some(&header), peer), "192.0.2.1");
    assert_eq!(
        client_ip(
            &axum::http::HeaderMap::new(),
            None,
            Some("[2001:db8:1:2:3:4:5:6]:443".parse().unwrap())
        ),
        "2001:db8:1:2::/64"
    );
    assert_eq!(
        client_ip(
            &axum::http::HeaderMap::new(),
            None,
            Some("[::ffff:192.0.2.5]:443".parse().unwrap())
        ),
        "192.0.2.5"
    );
    assert_eq!(
        client_ip(&axum::http::HeaderMap::new(), None, None),
        "unknown"
    );
}
