use super::*;
use crate::totp::{STEP, code_at};
use data_encoding::BASE32_NOPAD;

const PASSWORD: &str = "long-test-password-123";
/// The frozen TOTP clock, so tests never straddle a 30-second step.
const TIME: u64 = 1_700_000_015;

/// Administrator and teacher clients, the pool, and their account IDs.
async fn accounts(auth: Auth) -> (Client, Client, SqlitePool, String, String) {
    auth.freeze_totp_clock(TIME);
    let db = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    Database::new(db.clone()).initialize().await.unwrap();
    let app = routes(AppState {
        db: Database::new(db.clone()),
        backups: None,
        auth,
        privacy: Default::default(),
    });
    let mut admin = Client::new(app.clone());
    let a = admin
        .call(
            "/auth/register",
            "POST",
            registration(
                "admin@example.test",
                "fixture-setup-token-at-least-24-characters",
            ),
            200,
        )
        .await;
    let invitation = admin
        .call("/admin/invitations", "POST", json!({"label":"T"}), 200)
        .await;
    let mut user = Client::new(app);
    let u = user
        .call(
            "/auth/register",
            "POST",
            registration("user@example.test", invitation["token"].as_str().unwrap()),
            200,
        )
        .await;
    (
        admin,
        user,
        db,
        a["id"].as_str().unwrap().into(),
        u["id"].as_str().unwrap().into(),
    )
}

async fn setup() -> (Client, Client, SqlitePool, String, String) {
    accounts(Auth::new(Some(hash(
        "fixture-setup-token-at-least-24-characters",
    ))))
    .await
}

fn code(secret: &[u8], steps: i64) -> String {
    code_at(secret, (TIME as i64 + steps * STEP as i64) as u64)
}

/// Lets the next code use any step again, as if time had passed.
async fn forget_used_step(pool: &SqlitePool) {
    sqlx::query("UPDATE totp_credentials SET last_used_step=NULL")
        .execute(pool)
        .await
        .unwrap();
}

/// Enrolls the client's account; returns the raw secret and recovery codes.
async fn enroll(client: &mut Client) -> (Vec<u8>, Vec<String>) {
    let enrollment = client
        .call(
            "/auth/me/two-factor/enrollment",
            "POST",
            json!({"password":PASSWORD}),
            200,
        )
        .await;
    let secret = BASE32_NOPAD
        .decode(enrollment["secret"].as_str().unwrap().as_bytes())
        .unwrap();
    let confirmed = client
        .call(
            "/auth/me/two-factor/enrollment/confirm",
            "POST",
            json!({"code":code(&secret, -1)}),
            200,
        )
        .await;
    let codes = confirmed["recovery_codes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c.as_str().unwrap().to_owned())
        .collect();
    (secret, codes)
}

async fn challenge(client: &mut Client, email: &str, password: &str) -> String {
    client.cookie.clear();
    let response = client
        .call(
            "/auth/login",
            "POST",
            json!({"email":email,"password":password}),
            200,
        )
        .await;
    assert_eq!(response["second_factor_required"], true);
    assert!(
        client.cookie.is_empty(),
        "no session before the second factor"
    );
    response["challenge"].as_str().unwrap().into()
}

async fn second_factor(client: &mut Client, challenge: &str, code: &str, status: u16) -> Value {
    client
        .call(
            "/auth/login/second-factor",
            "POST",
            json!({"challenge":challenge,"code":code}),
            status,
        )
        .await
}

#[tokio::test]
async fn enrollment_login_replay_and_recovery_codes() {
    let (mut admin, mut user, pool, _, uid) = setup().await;
    let status = user.get("/auth/me/two-factor").await;
    assert_eq!(
        status,
        json!({"enabled":false,"pending":false,"recovery_codes_remaining":0,"required":false})
    );
    user.call(
        "/auth/me/two-factor/enrollment",
        "POST",
        json!({"password":"wrong-password-123"}),
        403,
    )
    .await;
    let enrollment = user
        .call(
            "/auth/me/two-factor/enrollment",
            "POST",
            json!({"password":PASSWORD}),
            200,
        )
        .await;
    let base32 = enrollment["secret"].as_str().unwrap();
    // 160 bits encode to 32 base32 characters.
    assert_eq!(base32.len(), 32);
    let uri = enrollment["otpauth_uri"].as_str().unwrap();
    assert!(uri.starts_with("otpauth://totp/Tamara:user@example.test?"));
    assert!(uri.contains(&format!("secret={base32}")) && uri.contains("issuer=Tamara"));
    assert!(enrollment["qr_svg"].as_str().unwrap().contains("<svg"));
    assert_eq!(user.get("/auth/me/two-factor").await["pending"], true);
    // Pending enrollment is not active: login still needs only the password.
    let mut other = Client::new(user.app.clone());
    let login = other
        .call(
            "/auth/login",
            "POST",
            json!({"email":"user@example.test","password":PASSWORD}),
            200,
        )
        .await;
    assert_eq!(login["id"], uid.as_str());

    let secret = BASE32_NOPAD.decode(base32.as_bytes()).unwrap();
    let stored: Vec<u8> = sqlx::query_scalar("SELECT secret_ciphertext FROM totp_credentials")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(!stored.windows(secret.len()).any(|w| w == secret));
    user.call(
        "/auth/me/two-factor/enrollment/confirm",
        "POST",
        json!({"code":code(&secret, 3)}),
        403,
    )
    .await;
    let confirmed = user
        .call(
            "/auth/me/two-factor/enrollment/confirm",
            "POST",
            json!({"code":code(&secret, -1)}),
            200,
        )
        .await;
    let codes: Vec<String> = confirmed["recovery_codes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c.as_str().unwrap().to_owned())
        .collect();
    assert_eq!(codes.len(), 10);
    assert_eq!(codes.iter().collect::<HashSet<_>>().len(), 10);
    let hashes: Vec<String> = sqlx::query_scalar("SELECT code_hash FROM totp_recovery_codes")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert!(codes.iter().all(|c| !hashes.contains(c)));
    assert_eq!(
        user.get("/auth/me/two-factor").await,
        json!({"enabled":true,"pending":false,"recovery_codes_remaining":10,"required":false})
    );
    assert_eq!(user.get("/auth/me").await["two_factor_enabled"], true);
    user.call(
        "/auth/me/two-factor/enrollment",
        "POST",
        json!({"password":PASSWORD}),
        409,
    )
    .await;
    let list = admin.get("/admin/accounts").await;
    let listed = |id: &str| {
        list.as_array()
            .unwrap()
            .iter()
            .find(|a| a["id"] == id)
            .unwrap()["two_factor_enabled"]
            .clone()
    };
    assert_eq!(listed(&uid), true);

    // The code used to confirm enrollment cannot be replayed for login.
    let first = challenge(&mut user, "user@example.test", PASSWORD).await;
    second_factor(&mut user, &first, &code(&secret, -1), 401).await;
    user.call("/auth/me", "GET", Value::Null, 401).await;
    let me = second_factor(&mut user, &first, &code(&secret, 0), 200).await;
    assert_eq!(me["id"], uid.as_str());
    assert!(!user.cookie.is_empty());
    user.get("/auth/me").await;
    // The challenge works once.
    second_factor(&mut user, &first, &code(&secret, 1), 401).await;
    // Same time step again on a fresh challenge: rejected as a replay.
    let replay = challenge(&mut user, "user@example.test", PASSWORD).await;
    second_factor(&mut user, &replay, &code(&secret, 0), 401).await;
    // A code more than one step away is outside the window.
    second_factor(&mut user, &replay, &code(&secret, 2), 401).await;
    second_factor(&mut user, &replay, &code(&secret, -2), 401).await;
    second_factor(&mut user, &replay, &code(&secret, 1), 200).await;

    // Recovery codes work once, in any case and without hyphens.
    let recovery = codes[0].replace('-', "").to_lowercase();
    let next = challenge(&mut user, "user@example.test", PASSWORD).await;
    second_factor(&mut user, &next, &recovery, 200).await;
    let again = challenge(&mut user, "user@example.test", PASSWORD).await;
    second_factor(&mut user, &again, &recovery, 401).await;
    second_factor(&mut user, &again, &codes[1], 200).await;
    assert_eq!(
        user.get("/auth/me/two-factor").await["recovery_codes_remaining"],
        8
    );
    // Malformed challenge tokens are rejected without a session.
    second_factor(&mut user, "not-a-challenge", &codes[2], 401).await;
}

#[tokio::test]
async fn second_factor_attempts_are_throttled_per_challenge_and_account() {
    let (_, mut user, pool, _, _) = setup().await;
    let (secret, _) = enroll(&mut user).await;
    forget_used_step(&pool).await;
    let first = challenge(&mut user, "user@example.test", PASSWORD).await;
    for _ in 0..5 {
        second_factor(&mut user, &first, "000000", 401).await;
    }
    second_factor(&mut user, &first, &code(&secret, 0), 429).await;
    // The challenge was discarded after too many attempts.
    second_factor(&mut user, &first, &code(&secret, 0), 401).await;
    let second = challenge(&mut user, "user@example.test", PASSWORD).await;
    for _ in 0..4 {
        second_factor(&mut user, &second, "000000", 401).await;
    }
    // Ten failed attempts per account within ten minutes, across challenges.
    let third = challenge(&mut user, "user@example.test", PASSWORD).await;
    second_factor(&mut user, &third, "000000", 401).await;
    second_factor(&mut user, &third, &code(&secret, 0), 429).await;
}

#[tokio::test]
async fn password_reset_keeps_two_factor_and_voids_pending_challenges() {
    let (mut admin, mut user, pool, _, uid) = setup().await;
    let (secret, _) = enroll(&mut user).await;
    forget_used_step(&pool).await;
    let pending = challenge(&mut user, "user@example.test", PASSWORD).await;
    let reset = admin
        .call(
            &format!("/admin/accounts/{uid}/password-reset"),
            "POST",
            Value::Null,
            200,
        )
        .await;
    let new_password = "another-long-password-456";
    user.call(
        "/auth/reset-password",
        "POST",
        json!({"token":reset["token"],"password":new_password}),
        204,
    )
    .await;
    // The in-flight login used the old password and cannot create a session.
    second_factor(&mut user, &pending, &code(&secret, 0), 401).await;
    // 2FA remains: the reset link alone does not sign in.
    forget_used_step(&pool).await;
    let fresh = challenge(&mut user, "user@example.test", new_password).await;
    second_factor(&mut user, &fresh, &code(&secret, 0), 200).await;
    assert_eq!(user.get("/auth/me/two-factor").await["enabled"], true);
}

#[tokio::test]
async fn disable_and_regenerate_require_password_and_code() {
    let (_, mut user, pool, _, _) = setup().await;
    let (secret, codes) = enroll(&mut user).await;
    forget_used_step(&pool).await;
    // Regeneration needs a TOTP code; recovery codes are not accepted.
    user.call(
        "/auth/me/two-factor/recovery-codes",
        "POST",
        json!({"password":PASSWORD,"code":codes[0]}),
        403,
    )
    .await;
    user.call(
        "/auth/me/two-factor/recovery-codes",
        "POST",
        json!({"password":"wrong-password-123","code":code(&secret, 0)}),
        403,
    )
    .await;
    let renewed = user
        .call(
            "/auth/me/two-factor/recovery-codes",
            "POST",
            json!({"password":PASSWORD,"code":code(&secret, 0)}),
            200,
        )
        .await;
    let renewed: Vec<String> = renewed["recovery_codes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c.as_str().unwrap().into())
        .collect();
    assert_eq!(renewed.len(), 10);
    assert!(renewed.iter().all(|c| !codes.contains(c)));
    // Old recovery codes no longer work.
    user.call(
        "/auth/me/two-factor",
        "DELETE",
        json!({"password":PASSWORD,"code":codes[1]}),
        403,
    )
    .await;
    user.call(
        "/auth/me/two-factor",
        "DELETE",
        json!({"password":"wrong-password-123","code":renewed[0]}),
        403,
    )
    .await;
    user.call(
        "/auth/me/two-factor",
        "DELETE",
        json!({"password":PASSWORD,"code":renewed[0]}),
        204,
    )
    .await;
    assert_eq!(
        user.get("/auth/me/two-factor").await,
        json!({"enabled":false,"pending":false,"recovery_codes_remaining":0,"required":false})
    );
    let count: i64 = sqlx::query_scalar(
        "SELECT (SELECT COUNT(*) FROM totp_credentials)+(SELECT COUNT(*) FROM totp_recovery_codes)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(count, 0);
    // Without 2FA, the password alone signs in again.
    user.cookie.clear();
    user.call(
        "/auth/login",
        "POST",
        json!({"email":"user@example.test","password":PASSWORD}),
        200,
    )
    .await;
    user.get("/auth/me").await;
}

#[tokio::test]
async fn administrators_reset_other_accounts_with_their_password() {
    let (mut admin, mut user, pool, aid, uid) = setup().await;
    let path = format!("/admin/accounts/{uid}/two-factor");
    admin
        .call(&path, "DELETE", json!({"password":PASSWORD}), 400)
        .await;
    enroll(&mut user).await;
    user.call(
        &format!("/admin/accounts/{aid}/two-factor"),
        "DELETE",
        json!({"password":PASSWORD}),
        403,
    )
    .await;
    admin
        .call(
            &path,
            "DELETE",
            json!({"password":"wrong-password-123"}),
            403,
        )
        .await;
    admin
        .call(
            &format!("/admin/accounts/{aid}/two-factor"),
            "DELETE",
            json!({"password":PASSWORD}),
            403,
        )
        .await;
    admin
        .call(
            "/admin/accounts/missing/two-factor",
            "DELETE",
            json!({"password":PASSWORD}),
            404,
        )
        .await;
    admin
        .call(&path, "DELETE", json!({"password":PASSWORD}), 204)
        .await;
    assert_eq!(user.get("/auth/me/two-factor").await["enabled"], false);
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM totp_recovery_codes")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 0);
    user.cookie.clear();
    let login = user
        .call(
            "/auth/login",
            "POST",
            json!({"email":"user@example.test","password":PASSWORD}),
            200,
        )
        .await;
    assert_eq!(login["id"], uid.as_str());
}

#[tokio::test]
async fn required_two_factor_blocks_everything_but_enrollment() {
    let (mut admin, mut user, pool, _, _) = setup().await;
    user.call(
        "/admin/two-factor-policy",
        "PUT",
        json!({"required":true}),
        403,
    )
    .await;
    assert_eq!(
        admin.get("/admin/two-factor-policy").await,
        json!({"required":false,"required_by_environment":false})
    );
    // The administrator sets up their own 2FA before requiring it.
    admin
        .call(
            "/admin/two-factor-policy",
            "PUT",
            json!({"required":true}),
            400,
        )
        .await;
    enroll(&mut admin).await;
    let policy = admin
        .call(
            "/admin/two-factor-policy",
            "PUT",
            json!({"required":true}),
            200,
        )
        .await;
    assert_eq!(policy["required"], true);
    admin.get("/classrooms").await;

    let blocked = user.call("/classrooms", "GET", Value::Null, 403).await;
    assert_eq!(blocked["code"], "two_factor_setup_required");
    user.call(
        "/classrooms",
        "POST",
        json!({"name":"1a","school_year":"2025/26"}),
        403,
    )
    .await;
    user.call(
        "/auth/me/email",
        "PUT",
        json!({"email":"x@example.test","password":PASSWORD}),
        403,
    )
    .await;
    let me = user.get("/auth/me").await;
    assert_eq!(me["two_factor_setup_required"], true);
    assert_eq!(user.get("/auth/me/two-factor").await["required"], true);
    let (_, codes) = enroll(&mut user).await;
    assert_eq!(
        user.get("/auth/me").await["two_factor_setup_required"],
        false
    );
    user.get("/classrooms").await;
    // Required 2FA cannot be turned off by the account itself.
    forget_used_step(&pool).await;
    user.call(
        "/auth/me/two-factor",
        "DELETE",
        json!({"password":PASSWORD,"code":codes[0]}),
        403,
    )
    .await;
    assert_eq!(user.get("/auth/me/two-factor").await["enabled"], true);
    admin
        .call(
            "/admin/two-factor-policy",
            "PUT",
            json!({"required":false}),
            200,
        )
        .await;
}

#[tokio::test]
async fn environment_override_requires_two_factor() {
    let auth = Auth::with_secret_key(
        Some(hash("fixture-setup-token-at-least-24-characters")),
        crate::totp::SecretKey::random(),
        true,
    );
    auth.freeze_totp_clock(TIME);
    let db = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    Database::new(db.clone()).initialize().await.unwrap();
    let mut admin = Client::new(routes(AppState {
        db: Database::new(db),
        backups: None,
        auth,
        privacy: Default::default(),
    }));
    admin
        .call(
            "/auth/register",
            "POST",
            registration(
                "admin@example.test",
                "fixture-setup-token-at-least-24-characters",
            ),
            200,
        )
        .await;
    let blocked = admin.call("/admin/accounts", "GET", Value::Null, 403).await;
    assert_eq!(blocked["code"], "two_factor_setup_required");
    enroll(&mut admin).await;
    admin.get("/admin/accounts").await;
    assert_eq!(
        admin.get("/admin/two-factor-policy").await,
        json!({"required":false,"required_by_environment":true})
    );
}

#[tokio::test]
async fn account_deletion_removes_two_factor_data() {
    let (mut admin, mut user, pool, _, uid) = setup().await;
    enroll(&mut user).await;
    admin
        .call(
            &format!("/admin/accounts/{uid}"),
            "DELETE",
            json!({"password":PASSWORD,"owned_classroom_ids":[]}),
            204,
        )
        .await;
    let count: i64 = sqlx::query_scalar(
        "SELECT (SELECT COUNT(*) FROM totp_credentials)+(SELECT COUNT(*) FROM totp_recovery_codes)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(count, 0);
}
