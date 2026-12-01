#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "Test setup and assertions must fail immediately on unexpected errors"
)]

use application::Authentication;
use application::authentication::{LoginMailer, SecurityLimiter};
use async_trait::async_trait;
use domain::Error;
use infrastructure::postgres::Database;
use infrastructure::system::SystemSecrets;
use std::sync::{Arc, Mutex};
use uuid::Uuid;
#[derive(Default)]
struct Capture(Mutex<Vec<String>>);
#[async_trait]
impl LoginMailer for Capture {
    async fn send_login(&self, _email: &str, token: &str) -> Result<(), Error> {
        self.0.lock().unwrap().push(token.into());
        Ok(())
    }
    async fn send_email_change(&self, email: &str, proof: &str) -> Result<(), Error> {
        self.0.lock().unwrap().push(format!("{email}:{proof}"));
        Ok(())
    }
}
#[tokio::test]
async fn magic_tokens_are_single_use_identity_is_unique_and_logout_revokes() {
    let pool = sqlx::PgPool::connect(&std::env::var("TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    migrate::migrate(&pool).await.unwrap();
    let db = Arc::new(Database::new(pool.clone()).unwrap());
    let mail = Arc::new(Capture::default());
    let auth = Authentication::new(db.clone(), mail.clone(), Arc::new(SystemSecrets));
    let memberships = application::invitations::Invitations::new(
        db,
        Arc::new(infrastructure::system::SystemIds),
        Arc::new(infrastructure::system::SystemClock),
    );
    let actor = application::Actor {
        user_id: Uuid::now_v7().into(),
        session_id: Uuid::now_v7().into(),
        correlation_id: Uuid::now_v7(),
    };
    for invalid in ["@", "a@@b", "a@", "@example.test", "a..b@example.test"] {
        let before: (i64, Option<i32>) = sqlx::query_as("SELECT (SELECT count(*) FROM magic_links WHERE email=$1), (SELECT attempts FROM auth_limits WHERE key_hash=$2)")
            .bind(invalid).bind(infrastructure::postgres::token_hash(invalid)).fetch_one(&pool).await.unwrap();
        assert_eq!(auth.request(invalid).await, Err(Error::Invalid));
        let after: (i64, Option<i32>) = sqlx::query_as("SELECT (SELECT count(*) FROM magic_links WHERE email=$1), (SELECT attempts FROM auth_limits WHERE key_hash=$2)")
            .bind(invalid).bind(infrastructure::postgres::token_hash(invalid)).fetch_one(&pool).await.unwrap();
        assert_eq!(
            before, after,
            "invalid mailbox mutated credentials or budget"
        );
        assert_eq!(
            memberships
                .invite(&actor, Uuid::now_v7().into(), invalid, false)
                .await,
            Err(Error::Invalid)
        );
    }
    assert!(mail.0.lock().unwrap().is_empty());
    let email = format!("{}@example.test", Uuid::now_v7());
    auth.request(&email).await.unwrap();
    let token = mail.0.lock().unwrap()[0].clone();
    let (a, b) = tokio::join!(auth.confirm(&token), auth.confirm(&token));
    assert_eq!(usize::from(a.is_ok()) + usize::from(b.is_ok()), 1);
    let session = a.or(b).unwrap();
    assert_eq!(
        auth.authenticate(&session.token).await.unwrap().user_id,
        session.user_id
    );
    auth.request(&format!(" {} ", email.to_ascii_uppercase()))
        .await
        .unwrap();
    let next = mail.0.lock().unwrap()[1].clone();
    let second_session = auth.confirm(&next).await.unwrap();
    assert_eq!(second_session.user_id, session.user_id);
    auth.logout(&session.token).await.unwrap();
    assert!(matches!(
        auth.authenticate(&session.token).await,
        Err(Error::Unauthenticated)
    ));
    sqlx::query("UPDATE users SET disabled=true WHERE id=$1")
        .bind(session.user_id.into_uuid())
        .execute(&pool)
        .await
        .unwrap();
    assert!(matches!(
        auth.current_account(&second_session.token).await,
        Err(Error::Unauthenticated)
    ));
    auth.request(&email).await.unwrap();
    let blocked = mail.0.lock().unwrap()[2].clone();
    assert!(matches!(
        auth.confirm(&blocked).await,
        Err(Error::Unauthenticated)
    ));
    assert!(auth.confirm("invalid").await.is_err());
}

#[tokio::test]
async fn email_change_code_goes_only_to_the_normalized_new_address() {
    let pool = sqlx::PgPool::connect(&std::env::var("TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    migrate::migrate(&pool).await.unwrap();
    let mail = Arc::new(Capture::default());
    let auth = Authentication::new(
        Arc::new(Database::new(pool).unwrap()),
        mail.clone(),
        Arc::new(SystemSecrets),
    );
    let old = format!("{}@example.test", Uuid::now_v7());
    let new = format!("{}@example.test", Uuid::now_v7());
    auth.request(&old).await.unwrap();
    let login = mail.0.lock().unwrap()[0].clone();
    let session = auth.confirm(&login).await.unwrap();
    assert_eq!(
        auth.request_email_change(&session.token, "@").await,
        Err(Error::Invalid)
    );
    assert_eq!(
        auth.request_email_change("not-a-session", &new).await,
        Err(Error::Unauthenticated)
    );
    auth.request_email_change(&session.token, &format!(" {} ", new.to_ascii_uppercase()))
        .await
        .unwrap();
    let delivery = {
        let deliveries = mail.0.lock().unwrap();
        assert_eq!(deliveries.len(), 2);
        deliveries[1].clone()
    };
    let (recipient, code) = delivery.split_once(':').unwrap();
    assert_eq!(recipient, new);
    assert_eq!(
        auth.current_account(&session.token).await.unwrap().email,
        old
    );
    auth.confirm_email_change(&session.token, code, Uuid::now_v7())
        .await
        .unwrap();
    assert!(matches!(
        auth.authenticate(&session.token).await,
        Err(Error::Unauthenticated)
    ));
}

#[tokio::test]
async fn only_authorized_email_changes_charge_redis_and_never_debit_the_login_key() {
    let pool = sqlx::PgPool::connect(&std::env::var("TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    migrate::migrate(&pool).await.unwrap();
    let mail = Arc::new(Capture::default());
    let auth = Authentication::new(
        Arc::new(Database::new(pool.clone()).unwrap()),
        mail.clone(),
        Arc::new(SystemSecrets),
    );
    let owner = format!("{}@example.test", Uuid::now_v7());
    let target = format!("{}@example.test", Uuid::now_v7());
    auth.request(&owner).await.unwrap();
    let proof = mail.0.lock().unwrap()[0].clone();
    let fresh = auth.confirm(&proof).await.unwrap();
    auth.request(&owner).await.unwrap();
    let proof = mail.0.lock().unwrap()[1].clone();
    let stale = auth.confirm(&proof).await.unwrap();
    sqlx::query(
        "UPDATE sessions SET created_at=clock_timestamp()-interval '11 minutes' WHERE id=$1",
    )
    .bind(stale.id.into_uuid())
    .execute(&pool)
    .await
    .unwrap();

    let limiter = Arc::new(
        infrastructure::redis::RedisAdapters::connect(
            &std::env::var("TEST_REDIS_URL").unwrap(),
            "integration",
        )
        .await
        .unwrap(),
    );
    let caller_key = format!("change-email:{}", fresh.user_id);
    // Leave exactly one admission in each independent bucket.
    for _ in 0..4 {
        limiter.admit(&target).await.unwrap();
        limiter.admit(&caller_key).await.unwrap();
    }
    let auth = auth.with_limiter(limiter);
    for (session, email, error) in [
        ("no-session", target.as_str(), Error::Unauthenticated),
        (
            stale.token.as_str(),
            target.as_str(),
            Error::RecentSignInRequired,
        ),
        (fresh.token.as_str(), owner.as_str(), Error::Invalid),
    ] {
        assert_eq!(auth.request_email_change(session, email).await, Err(error));
    }
    auth.request_email_change(&fresh.token, &target)
        .await
        .unwrap();
    auth.request(&target).await.unwrap();
    assert_eq!(
        auth.request_email_change(&fresh.token, &target).await,
        Err(Error::RateLimited)
    );
    let sent = mail.0.lock().unwrap();
    assert_eq!(sent.len(), 4);
    assert!(sent[2].starts_with(&format!("{target}:")));
}
