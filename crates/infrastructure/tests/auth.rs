#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "Test setup and assertions must fail immediately on unexpected errors"
)]

mod support;

use application::Authentication;
use application::authentication::{
    EmailChallenge, EmailChangeProof, LoginMailer, LoginProof, SecurityLimiter,
};
use async_trait::async_trait;
use domain::Error;
use infrastructure::system::SystemSecrets;
use std::sync::{Arc, Mutex};
use uuid::Uuid;

/// A pass for exercising the workflow behind its CAPTCHA.
fn invite_pass() -> application::CaptchaPass {
    application::CaptchaPass::for_tests(application::CaptchaAction::Invitation)
}

/// A pass for exercising the workflow behind its CAPTCHA.
fn login_pass() -> application::CaptchaPass {
    application::CaptchaPass::for_tests(application::CaptchaAction::SignIn)
}

/// A pass for exercising the workflow behind its CAPTCHA.
fn change_pass() -> application::CaptchaPass {
    application::CaptchaPass::for_tests(application::CaptchaAction::EmailChange)
}
#[derive(Default)]
struct Capture {
    logins: Mutex<Vec<(String, String, application::authentication::LoginAudience)>>,
    changes: Mutex<Vec<(String, String, String)>>,
}
#[async_trait]
impl LoginMailer for Capture {
    async fn send_login(
        &self,
        _email: &str,
        challenge: &EmailChallenge,
        audience: application::authentication::LoginAudience,
    ) -> Result<(), Error> {
        self.logins.lock().unwrap().push((
            challenge.token.clone(),
            challenge.code.clone(),
            audience,
        ));
        Ok(())
    }
    async fn send_email_change(
        &self,
        email: &str,
        challenge: &EmailChallenge,
    ) -> Result<(), Error> {
        self.changes.lock().unwrap().push((
            email.into(),
            challenge.token.clone(),
            challenge.code.clone(),
        ));
        Ok(())
    }
}
#[tokio::test]
async fn magic_tokens_are_single_use_identity_is_unique_and_logout_revokes() {
    let support::TestDatabase {
        admin: pool, db, ..
    } = support::database().await;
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
        email_verified_at: jiff::Timestamp::UNIX_EPOCH,
        correlation_id: Uuid::now_v7(),
    };
    for invalid in ["@", "a@@b", "a@", "@example.test", "a..b@example.test"] {
        let before: (i64, Option<i32>) = sqlx::query_as("SELECT (SELECT count(*) FROM magic_links WHERE email=$1), (SELECT attempts FROM auth_limits WHERE key_hash=$2)")
            .bind(invalid).bind(infrastructure::postgres::token_hash(invalid)).fetch_one(&pool).await.unwrap();
        assert_eq!(
            auth.request(invalid, login_pass()).await,
            Err(Error::Invalid)
        );
        let after: (i64, Option<i32>) = sqlx::query_as("SELECT (SELECT count(*) FROM magic_links WHERE email=$1), (SELECT attempts FROM auth_limits WHERE key_hash=$2)")
            .bind(invalid).bind(infrastructure::postgres::token_hash(invalid)).fetch_one(&pool).await.unwrap();
        assert_eq!(
            before, after,
            "invalid mailbox mutated credentials or budget"
        );
        assert_eq!(
            memberships
                .invite(&actor, Uuid::now_v7().into(), invalid, false, invite_pass())
                .await,
            Err(Error::Invalid)
        );
    }
    assert!(mail.logins.lock().unwrap().is_empty());
    let email = format!("{}@example.test", Uuid::now_v7());
    auth.request(&email, login_pass()).await.unwrap();
    let (token, code, audience) = mail.logins.lock().unwrap()[0].clone();
    assert_eq!(audience, application::authentication::LoginAudience::New);
    let details = application::authentication::SignInDetails::UNKNOWN;
    let (a, b) = tokio::join!(
        auth.confirm(LoginProof::Token(&token), details),
        auth.confirm(LoginProof::code(&email, &code).unwrap(), details)
    );
    assert_eq!(usize::from(a.is_ok()) + usize::from(b.is_ok()), 1);
    let session = a.or(b).unwrap();
    assert_eq!(
        auth.authenticate(&session.token).await.unwrap().user_id,
        session.user_id
    );
    auth.request(&format!(" {} ", email.to_ascii_uppercase()), login_pass())
        .await
        .unwrap();
    let (next, _, audience) = mail.logins.lock().unwrap()[1].clone();
    assert_eq!(
        audience,
        application::authentication::LoginAudience::Returning
    );
    let second_session = auth
        .confirm(
            LoginProof::Token(&next),
            application::authentication::SignInDetails::UNKNOWN,
        )
        .await
        .unwrap();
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
    auth.request(&email, login_pass()).await.unwrap();
    let blocked = mail.logins.lock().unwrap()[2].1.clone();
    assert!(matches!(
        auth.confirm(LoginProof::code(&email, &blocked).unwrap(), details)
            .await,
        Err(Error::Unauthenticated)
    ));
    assert!(
        auth.confirm(LoginProof::Token("invalid"), details)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn email_change_link_and_code_go_only_to_the_normalized_new_address() {
    let support::TestDatabase { db, .. } = support::database().await;
    let mail = Arc::new(Capture::default());
    let auth = Authentication::new(db, mail.clone(), Arc::new(SystemSecrets));
    let old = format!("{}@example.test", Uuid::now_v7());
    let new = format!("{}@example.test", Uuid::now_v7());
    auth.request(&old, login_pass()).await.unwrap();
    let login = mail.logins.lock().unwrap()[0].0.clone();
    let session = auth
        .confirm(
            LoginProof::Token(&login),
            application::authentication::SignInDetails::UNKNOWN,
        )
        .await
        .unwrap();
    assert_eq!(
        auth.request_email_change(&session.token, "@", change_pass())
            .await,
        Err(Error::Invalid)
    );
    assert_eq!(
        auth.request_email_change("not-a-session", &new, change_pass())
            .await,
        Err(Error::Unauthenticated)
    );
    auth.request_email_change(
        &session.token,
        &format!(" {} ", new.to_ascii_uppercase()),
        change_pass(),
    )
    .await
    .unwrap();
    assert_eq!(
        auth.request_email_change(&session.token, &new, change_pass())
            .await,
        Err(Error::Conflict)
    );
    let (recipient, token, code) = {
        let changes = mail.changes.lock().unwrap();
        assert_eq!(changes.len(), 1);
        changes[0].clone()
    };
    assert_eq!(recipient, new);
    assert_eq!(
        auth.current_account(&session.token).await.unwrap().email,
        old
    );
    assert_eq!(token.len(), 64);
    auth.confirm_email_change(
        &session.token,
        EmailChangeProof::Code(domain::LoginCode::parse(&code).unwrap()),
        Uuid::now_v7(),
    )
    .await
    .unwrap();
    let current = auth.current_account(&session.token).await.unwrap();
    assert_eq!(current.user_id, session.user_id);
    assert_eq!(current.email, new);
    assert_eq!(
        auth.authenticate(&session.token).await.unwrap().session_id,
        session.id
    );
}

#[tokio::test]
async fn only_authorized_email_changes_charge_redis_and_never_debit_the_login_key() {
    let support::TestDatabase {
        admin: pool, db, ..
    } = support::database().await;
    let mail = Arc::new(Capture::default());
    let auth = Authentication::new(db, mail.clone(), Arc::new(SystemSecrets));
    let owner = format!("{}@example.test", Uuid::now_v7());
    let target = format!("{}@example.test", Uuid::now_v7());
    auth.request(&owner, login_pass()).await.unwrap();
    let proof = mail.logins.lock().unwrap()[0].0.clone();
    let fresh = auth
        .confirm(
            LoginProof::Token(&proof),
            application::authentication::SignInDetails::UNKNOWN,
        )
        .await
        .unwrap();
    auth.request(&owner, login_pass()).await.unwrap();
    let proof = mail.logins.lock().unwrap()[1].0.clone();
    let stale = auth
        .confirm(
            LoginProof::Token(&proof),
            application::authentication::SignInDetails::UNKNOWN,
        )
        .await
        .unwrap();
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
    let target_email = domain::EmailAddress::parse(&target).unwrap();
    // Leave exactly one admission in each independent bucket.
    for _ in 0..4 {
        limiter
            .admit(application::authentication::RateLimitKey::Login(
                &target_email,
            ))
            .await
            .unwrap();
        limiter
            .admit(application::authentication::RateLimitKey::EmailChange(
                fresh.user_id,
            ))
            .await
            .unwrap();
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
        assert_eq!(
            auth.request_email_change(session, email, change_pass())
                .await,
            Err(error)
        );
    }
    auth.request_email_change(&fresh.token, &target, change_pass())
        .await
        .unwrap();
    auth.request(&target, login_pass()).await.unwrap();
    assert_eq!(
        auth.request_email_change(&fresh.token, &target, change_pass())
            .await,
        Err(Error::Conflict)
    );
    sqlx::query("UPDATE email_change_proofs SET expires_at=clock_timestamp() WHERE user_id=$1")
        .bind(fresh.user_id.into_uuid())
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        auth.request_email_change(&fresh.token, &target, change_pass())
            .await,
        Err(Error::RateLimited)
    );
    let changes = mail.changes.lock().unwrap();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].0, target);
    assert_eq!(mail.logins.lock().unwrap().len(), 3);
}
