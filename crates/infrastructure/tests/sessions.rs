#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "Test setup and assertions must fail immediately on unexpected errors"
)]

use application::Secrets;
use application::authentication::IdentityRepository;
use application::authentication::LoginProof;
use infrastructure::postgres::Database;
use infrastructure::system::SystemSecrets;
use uuid::Uuid;

async fn session(db: &Database, email: &str) -> (application::Actor, String) {
    let token = SystemSecrets.token();
    let link = db.issue_login(email, &SystemSecrets).await.unwrap().0.token;
    (
        db.consume_login(
            LoginProof::Token(&link),
            &token,
            application::authentication::SignInDetails::UNKNOWN,
        )
        .await
        .unwrap(),
        token,
    )
}

async fn revocation_record(db: &Database, id: domain::SessionId) -> (jiff_sqlx::Timestamp, i64) {
    sqlx::query_as(
        "SELECT revoked_at, (SELECT count(*) FROM identity_audit
         WHERE session_id=$1 AND action='session.revoked') FROM sessions WHERE id=$1",
    )
    .bind(id.into_uuid())
    .fetch_one(&db.pool)
    .await
    .unwrap()
}

async fn waiting_session(pool: &sqlx::PgPool, blocker: i32, exclude: i32) -> i32 {
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let waiting = sqlx::query_scalar(
                "SELECT pid FROM pg_stat_activity WHERE pid<>$2
                 AND ($1=ANY(pg_blocking_pids(pid)) OR $2=ANY(pg_blocking_pids(pid))) LIMIT 1",
            )
            .bind(blocker)
            .bind(exclude)
            .fetch_optional(pool)
            .await
            .unwrap();
            if let Some(pid) = waiting {
                return pid;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("operation waited for the database lock")
}

#[tokio::test]
async fn confirmation_replays_share_a_mailbox_budget() {
    let pool = sqlx::PgPool::connect(&std::env::var("TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    migrate::migrate(&pool).await.unwrap();
    let db = Database::new(pool, &[17; 32]).unwrap();
    let link = db
        .issue_login(&format!("{}@example.test", Uuid::now_v7()), &SystemSecrets)
        .await
        .unwrap()
        .0
        .token;
    db.consume_login(
        LoginProof::Token(&link),
        &SystemSecrets.token(),
        application::authentication::SignInDetails::UNKNOWN,
    )
    .await
    .unwrap();
    for _ in 0..4 {
        assert!(matches!(
            db.consume_login(
                LoginProof::Token(&link),
                &SystemSecrets.token(),
                application::authentication::SignInDetails::UNKNOWN
            )
            .await,
            Err(domain::Error::Unauthenticated)
        ));
    }
    assert!(matches!(
        db.consume_login(
            LoginProof::Token(&link),
            &SystemSecrets.token(),
            application::authentication::SignInDetails::UNKNOWN
        )
        .await,
        Err(domain::Error::RateLimited)
    ));
}

#[tokio::test]
async fn logout_waiting_on_rotation_retires_replacement() {
    let pool = sqlx::PgPool::connect(&std::env::var("TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    migrate::migrate(&pool).await.unwrap();
    let db = Database::new(pool.clone(), &[17; 32]).unwrap();
    let old = SystemSecrets.token();
    let new = SystemSecrets.token();
    let login = db
        .issue_login(&format!("{}@example.test", Uuid::now_v7()), &SystemSecrets)
        .await
        .unwrap()
        .0
        .token;
    let actor = db
        .consume_login(
            LoginProof::Token(&login),
            &old,
            application::authentication::SignInDetails::UNKNOWN,
        )
        .await
        .unwrap();
    let mut rotation = pool.begin().await.unwrap();
    let pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *rotation)
        .await
        .unwrap();
    sqlx::query("UPDATE sessions SET token_hash=$1 WHERE id=$2")
        .bind(infrastructure::postgres::token_hash(&new))
        .bind(actor.session_id.into_uuid())
        .execute(&mut *rotation)
        .await
        .unwrap();
    sqlx::query("INSERT INTO session_revocation_handles(token_hash,session_id) VALUES($1,$2)")
        .bind(infrastructure::postgres::token_hash(&old))
        .bind(actor.session_id.into_uuid())
        .execute(&mut *rotation)
        .await
        .unwrap();
    let logout_db = db.clone();
    let replay = old.clone();
    let logout = tokio::spawn(async move { logout_db.revoke(&replay).await });
    waiting_session(&pool, pid, 0).await;
    rotation.commit().await.unwrap();
    logout.await.unwrap().unwrap();
    assert!(
        db.authenticate(&new).await.is_err(),
        "replacement survived logout"
    );
    let record = revocation_record(&db, actor.session_id).await;
    assert_eq!(record.1, 1);
    db.revoke(&old).await.unwrap();
    assert_eq!(revocation_record(&db, actor.session_id).await, record);
}

#[tokio::test]
async fn rotation_retires_old_token_and_account_revocation_retires_all() {
    let pool = sqlx::PgPool::connect(&std::env::var("TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    migrate::migrate(&pool).await.unwrap();
    let db = Database::new(pool, &[17; 32]).unwrap();
    let secrets = SystemSecrets;
    let old = secrets.token();
    let new = secrets.token();
    let login = db
        .issue_login(&format!("{}@example.test", Uuid::now_v7()), &secrets)
        .await
        .unwrap()
        .0
        .token;
    let actor = db
        .consume_login(
            LoginProof::Token(&login),
            &old,
            application::authentication::SignInDetails::UNKNOWN,
        )
        .await
        .unwrap();
    let listed = db.list_sessions(&old, None).await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, actor.session_id);
    assert!(listed[0].is_current);
    let rotated = db.rotate(&old, &new).await.unwrap();
    assert_eq!(rotated.user_id, actor.user_id);
    assert_eq!(rotated.session_id, actor.session_id);
    assert!(db.authenticate(&old).await.is_err());
    assert_eq!(
        db.revoke_all(&old).await,
        Err(domain::Error::Unauthenticated)
    );
    assert!(db.authenticate(&new).await.is_ok());
    db.revoke_all(&new).await.unwrap();
    assert!(db.authenticate(&new).await.is_err());
    assert_eq!(
        db.revoke_all(&new).await,
        Err(domain::Error::Unauthenticated)
    );
}

#[tokio::test]
async fn targeted_revocation_is_owner_scoped_and_preserves_other_sessions() {
    let pool = sqlx::PgPool::connect(&std::env::var("TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    migrate::migrate(&pool).await.unwrap();
    let db = Database::new(pool, &[17; 32]).unwrap();
    let email = format!("{}@example.test", Uuid::now_v7());
    let mut identities = Vec::new();
    for address in [
        email.clone(),
        email.clone(),
        email,
        format!("{}@example.test", Uuid::now_v7()),
    ] {
        identities.push(session(&db, &address).await);
    }
    let (actor, first) = &identities[0];
    let (second, second_token) = &identities[1];
    let (third, third_token) = &identities[2];
    let (stranger, stranger_token) = &identities[3];
    assert_eq!(
        db.revoke_session(first, stranger.session_id).await,
        Err(domain::Error::NotFound)
    );
    assert!(db.authenticate(stranger_token).await.is_ok());
    assert!(!db.revoke_session(first, second.session_id).await.unwrap());
    assert!(db.authenticate(second_token).await.is_err());
    let record = revocation_record(&db, second.session_id).await;
    assert_eq!(record.1, 1);
    assert!(!db.revoke_session(first, second.session_id).await.unwrap());
    assert_eq!(revocation_record(&db, second.session_id).await, record);
    assert!(db.authenticate(first).await.is_ok());
    let mut expected_live = vec![actor.session_id, third.session_id];
    expected_live.sort_unstable();
    let listed = db.list_sessions(first, None).await.unwrap();
    assert_eq!(
        listed.iter().map(|s| s.id).collect::<Vec<_>>(),
        expected_live
    );
    assert_eq!(
        listed
            .iter()
            .map(|s| (s.id, s.is_current))
            .collect::<Vec<_>>(),
        expected_live
            .iter()
            .map(|id| (*id, *id == actor.session_id))
            .collect::<Vec<_>>()
    );
    // Revoked callers fail with Unauthenticated (not NotFound or sibling leakage).
    assert_eq!(
        db.list_sessions(second_token, None).await,
        Err(domain::Error::Unauthenticated)
    );
    assert_eq!(
        db.revoke_session(second_token, third.session_id).await,
        Err(domain::Error::Unauthenticated)
    );
    sqlx::query(
        "UPDATE sessions SET last_seen_at=clock_timestamp()-interval '31 minutes' WHERE id=$1",
    )
    .bind(actor.session_id.into_uuid())
    .execute(&db.pool)
    .await
    .unwrap();
    assert_eq!(
        db.list_sessions(first, None).await,
        Err(domain::Error::Unauthenticated)
    );
    let remaining = db.list_sessions(third_token, None).await.unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].id, third.session_id);
    assert!(remaining[0].is_current);
    assert_eq!(
        db.revoke_all(first).await,
        Err(domain::Error::Unauthenticated)
    );
    assert_eq!(
        db.rotate(first, &SystemSecrets.token()).await.err(),
        Some(domain::Error::Unauthenticated)
    );
    assert!(
        db.revoke_session(third_token, third.session_id)
            .await
            .unwrap()
    );
    assert!(db.authenticate(third_token).await.is_err());
}

#[tokio::test]
async fn revoke_all_includes_preceding_login_without_rewriting_prior_revocations() {
    let pool = sqlx::PgPool::connect(&std::env::var("TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    migrate::migrate(&pool).await.unwrap();
    let db = Database::new(pool.clone(), &[17; 32]).unwrap();
    let email = format!("{}@example.test", Uuid::now_v7());
    let (caller, token) = session(&db, &email).await;
    let (retired, old) = session(&db, &email).await;
    db.revoke(&old).await.unwrap();
    let record = revocation_record(&db, retired.session_id).await;
    assert_eq!(record.1, 1);
    assert_eq!(
        db.revoke_all(&old).await,
        Err(domain::Error::Unauthenticated)
    );

    let link = db
        .issue_login(&email, &SystemSecrets)
        .await
        .unwrap()
        .0
        .token;
    let mut barrier = pool.begin().await.unwrap();
    let blocker = sqlx::query_scalar("SELECT pg_backend_pid() FROM users WHERE id=$1 FOR UPDATE")
        .bind(caller.user_id.into_uuid())
        .fetch_one(&mut *barrier)
        .await
        .unwrap();
    let login_db = db.clone();
    let login = tokio::spawn(async move {
        login_db
            .consume_login(
                LoginProof::Token(&link),
                &SystemSecrets.token(),
                application::authentication::SignInDetails::UNKNOWN,
            )
            .await
    });
    let login_pid = waiting_session(&pool, blocker, 0).await;
    let revoke_db = db.clone();
    let revoke = tokio::spawn(async move { revoke_db.revoke_all(&token).await });
    waiting_session(&pool, blocker, login_pid).await;
    barrier.commit().await.unwrap();

    let added = login.await.unwrap().unwrap();
    revoke.await.unwrap().unwrap();
    assert_eq!(revocation_record(&db, added.session_id).await.1, 1);
    assert_eq!(revocation_record(&db, caller.session_id).await.1, 1);
    assert_eq!(revocation_record(&db, retired.session_id).await, record);
}

#[tokio::test]
async fn revoke_all_rechecks_token_and_identity_after_lock_waits() {
    let pool = sqlx::PgPool::connect(&std::env::var("TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    migrate::migrate(&pool).await.unwrap();
    let db = Database::new(pool.clone(), &[17; 32]).unwrap();
    let email = format!("{}@example.test", Uuid::now_v7());
    let (caller, old) = session(&db, &email).await;
    let (_, sibling) = session(&db, &email).await;
    let mut rotation = pool.begin().await.unwrap();
    let new = SystemSecrets.token();
    let blocker = sqlx::query_scalar(
        "UPDATE sessions SET token_hash=$1 WHERE id=$2 RETURNING pg_backend_pid()",
    )
    .bind(infrastructure::postgres::token_hash(&new))
    .bind(caller.session_id.into_uuid())
    .fetch_one(&mut *rotation)
    .await
    .unwrap();
    let revoke_db = db.clone();
    let revoke = tokio::spawn(async move { revoke_db.revoke_all(&old).await });
    waiting_session(&pool, blocker, 0).await;
    rotation.commit().await.unwrap();

    assert_eq!(revoke.await.unwrap(), Err(domain::Error::Unauthenticated));
    assert!(db.authenticate(&new).await.is_ok());
    assert!(db.authenticate(&sibling).await.is_ok());

    let mut disable = pool.begin().await.unwrap();
    let blocker =
        sqlx::query_scalar("UPDATE users SET disabled=true WHERE id=$1 RETURNING pg_backend_pid()")
            .bind(caller.user_id.into_uuid())
            .fetch_one(&mut *disable)
            .await
            .unwrap();
    let revoke_db = db.clone();
    let revoke = tokio::spawn(async move { revoke_db.revoke_all(&new).await });
    waiting_session(&pool, blocker, 0).await;
    disable.commit().await.unwrap();

    assert_eq!(revoke.await.unwrap(), Err(domain::Error::Unauthenticated));
    let retired: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM sessions WHERE user_id=$1 AND revoked_at IS NOT NULL",
    )
    .bind(caller.user_id.into_uuid())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(retired, 0);
}

#[tokio::test]
async fn rotate_blocks_on_concurrent_disable_and_rejects_disabled_account() {
    let pool = sqlx::PgPool::connect(&std::env::var("TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    migrate::migrate(&pool).await.unwrap();
    let db = Database::new(pool.clone(), &[17; 32]).unwrap();
    let email = format!("{}@example.test", Uuid::now_v7());
    let (caller, old) = session(&db, &email).await;
    let replacement = SystemSecrets.token();
    let mut disable = pool.begin().await.unwrap();
    let blocker =
        sqlx::query_scalar("UPDATE users SET disabled=true WHERE id=$1 RETURNING pg_backend_pid()")
            .bind(caller.user_id.into_uuid())
            .fetch_one(&mut *disable)
            .await
            .unwrap();
    let rotate_db = db.clone();
    let old_token = old.clone();
    let new_token = replacement.clone();
    let rotate = tokio::spawn(async move { rotate_db.rotate(&old_token, &new_token).await });
    waiting_session(&pool, blocker, 0).await;
    disable.commit().await.unwrap();

    assert_eq!(
        rotate.await.unwrap().err(),
        Some(domain::Error::Unauthenticated)
    );
    let (hash, rotated_events): (Vec<u8>, i64) = sqlx::query_as(
        "SELECT token_hash, (SELECT count(*) FROM identity_audit WHERE session_id=$1 AND action='session.rotated') FROM sessions WHERE id=$1",
    )
    .bind(caller.session_id.into_uuid())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(hash, infrastructure::postgres::token_hash(&old));
    assert_eq!(rotated_events, 0);
}
