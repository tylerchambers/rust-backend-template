#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "Test setup and assertions must fail immediately on unexpected errors"
)]

use application::Secrets;
use application::authentication::IdentityRepository;
use application::authentication::LoginProof;
use domain::Error;
use infrastructure::postgres::Database;
use infrastructure::system::SystemSecrets;
use uuid::Uuid;
#[tokio::test]
async fn expiry_limits_and_hashed_storage_are_enforced() {
    let pool = sqlx::PgPool::connect(&std::env::var("TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    migrate::migrate(&pool).await.unwrap();
    let db = Database::new(pool.clone(), &[17; 32]).unwrap();
    let secret = SystemSecrets;
    let email = format!("{}@example.test", Uuid::now_v7());
    let (expired, _) = db.issue_login(&email, &secret).await.unwrap();
    sqlx::query(
        "UPDATE magic_links SET expires_at=clock_timestamp()-interval '1 second' WHERE email=$1",
    )
    .bind(&email)
    .execute(&pool)
    .await
    .unwrap();
    assert!(
        db.consume_login(
            LoginProof::Token(&expired.token),
            &secret.token(),
            application::authentication::SignInDetails::UNKNOWN
        )
        .await
        .is_err()
    );
    assert!(matches!(
        db.consume_login(
            LoginProof::code(&email, &expired.code).unwrap(),
            &secret.token(),
            application::authentication::SignInDetails::UNKNOWN,
        )
        .await,
        Err(Error::Unauthenticated)
    ));
    for _ in 0..4 {
        db.issue_login(&email, &secret).await.unwrap();
    }
    assert!(matches!(
        db.issue_login(&email, &secret).await,
        Err(Error::RateLimited)
    ));
    let email = format!("{}@example.test", Uuid::now_v7());
    let session = secret.token();
    let token = db.issue_login(&email, &secret).await.unwrap().0.token;
    let actor = db
        .consume_login(
            LoginProof::Token(&token),
            &session,
            application::authentication::SignInDetails::UNKNOWN,
        )
        .await
        .unwrap();
    let hash: Vec<u8> = sqlx::query_scalar("SELECT token_hash FROM sessions WHERE id=$1")
        .bind(actor.session_id.into_uuid())
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(hash.len(), 32);
    assert_ne!(hash, session.as_bytes());
    sqlx::query(
        "UPDATE sessions SET last_seen_at=clock_timestamp()-interval '31 minutes' WHERE id=$1",
    )
    .bind(actor.session_id.into_uuid())
    .execute(&pool)
    .await
    .unwrap();
    assert!(db.authenticate(&session).await.is_err());
    assert!(matches!(
        db.current_account(&session).await,
        Err(Error::Unauthenticated)
    ));
    sqlx::query("UPDATE sessions SET last_seen_at=clock_timestamp(),expires_at=clock_timestamp()-interval '1 second' WHERE id=$1").bind(actor.session_id.into_uuid()).execute(&pool).await.unwrap();
    assert!(db.authenticate(&session).await.is_err());
    assert!(matches!(
        db.current_account(&session).await,
        Err(Error::Unauthenticated)
    ));
}

struct TestCodes(std::sync::Mutex<std::vec::IntoIter<&'static str>>);

impl Secrets for TestCodes {
    fn token(&self) -> String {
        SystemSecrets.token()
    }
    fn login_code(&self) -> String {
        self.0.lock().unwrap().next().unwrap().to_owned()
    }
}

#[tokio::test]
async fn only_latest_mailbox_challenge_works_and_using_the_code_spends_the_link() {
    use application::authentication::SignInDetails;
    let pool = sqlx::PgPool::connect(&std::env::var("TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    migrate::migrate(&pool).await.unwrap();
    let db = Database::new(pool.clone(), &[19; 32]).unwrap();
    let email = format!("{}@example.test", Uuid::now_v7());
    // Simulate a random collision when replacing the first challenge.
    let codes = TestCodes(std::sync::Mutex::new(
        vec!["000001", "000001", "000002"].into_iter(),
    ));
    let (old, _) = db.issue_login(&email, &codes).await.unwrap();
    let (current, _) = db.issue_login(&email, &codes).await.unwrap();
    assert_eq!(current.code, "000002");
    let other = format!("{}@example.test", Uuid::now_v7());
    let session = SystemSecrets.token();
    for rejected in [
        LoginProof::Token(&old.token),
        LoginProof::code(&email, &old.code).unwrap(),
        LoginProof::code(&other, &current.code).unwrap(),
    ] {
        assert!(matches!(
            db.consume_login(rejected, &session, SignInDetails::UNKNOWN)
                .await,
            Err(Error::Unauthenticated)
        ));
    }
    // Access to the same database without the external HMAC key does not
    // suffice to verify a code, even if that code is known.
    let wrong_key = Database::new(pool, &[27; 32]).unwrap();
    assert!(matches!(
        wrong_key
            .consume_login(
                LoginProof::code(&email, &current.code).unwrap(),
                &session,
                SignInDetails::UNKNOWN
            )
            .await,
        Err(Error::Unauthenticated)
    ));
    let actor = db
        .consume_login(
            LoginProof::code(&format!(" {} ", email.to_ascii_uppercase()), &current.code).unwrap(),
            &session,
            SignInDetails::UNKNOWN,
        )
        .await
        .unwrap();
    assert_eq!(
        db.current_account(&session).await.unwrap().user_id,
        actor.user_id
    );
    assert!(matches!(
        db.consume_login(
            LoginProof::Token(&current.token),
            &SystemSecrets.token(),
            SignInDetails::UNKNOWN
        )
        .await,
        Err(Error::Unauthenticated)
    ));
}

#[tokio::test]
async fn rejected_code_attempts_persist_across_new_issuance_and_mailbox_spellings() {
    use application::authentication::SignInDetails;
    let pool = sqlx::PgPool::connect(&std::env::var("TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    migrate::migrate(&pool).await.unwrap();
    let db = Database::new(pool, &[31; 32]).unwrap();
    let email = format!("{}@example.test", Uuid::now_v7());
    let spelling = format!(" {} ", email.to_ascii_uppercase());
    let session = SystemSecrets.token();
    // All five attempts fail before there is a challenge or user, yet the
    // sixth attempt on an actually issued, correct code must be rate limited.
    for i in 0..5 {
        let address = if i % 2 == 0 { &email } else { &spelling };
        assert!(matches!(
            db.consume_login(
                LoginProof::code(address, "123456").unwrap(),
                &session,
                SignInDetails::UNKNOWN
            )
            .await,
            Err(Error::Unauthenticated)
        ));
    }
    let (challenge, _) = db.issue_login(&email, &SystemSecrets).await.unwrap();
    assert!(matches!(
        db.consume_login(
            LoginProof::code(&email, &challenge.code).unwrap(),
            &session,
            SignInDetails::UNKNOWN
        )
        .await,
        Err(Error::RateLimited)
    ));
}
