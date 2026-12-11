//! Shared fixtures for PostgreSQL-backed adapter tests.
//!
//! Adapters always run on the runtime role (`DATABASE_URL`), which is subject
//! to row-level security exactly as in production. The superuser pool
//! (`TEST_DATABASE_URL`) is only for migrations, seeding and assertions that
//! must see every tenant.
#![allow(
    dead_code,
    reason = "Each integration test crate uses a different subset of the fixtures"
)]
#![allow(
    clippy::unwrap_used,
    reason = "Fixture setup must fail the test immediately"
)]

use application::{
    Actor, Secrets,
    authentication::{IdentityRepository, LoginProof, SignInDetails},
};
use infrastructure::{postgres::Database, system::SystemSecrets};
use sqlx::PgPool;
use std::sync::Arc;

/// Login-code HMAC key used by every fixture-built adapter.
pub const LOGIN_CODE_KEY: [u8; 32] = [17; 32];

/// A migrated database: `admin` bypasses RLS for setup and assertions; `db`
/// is the production adapter on the runtime role.
pub struct TestDatabase {
    pub admin: PgPool,
    pub runtime: PgPool,
    pub db: Arc<Database>,
}

/// Superuser pool on a migrated database.
pub async fn admin_pool() -> PgPool {
    let admin = PgPool::connect(&std::env::var("TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    migrate::migrate(&admin).await.unwrap();
    admin
}

/// Runtime-role pool (subject to RLS). Call after [`admin_pool`] has migrated.
pub async fn runtime_pool() -> PgPool {
    PgPool::connect(&std::env::var("DATABASE_URL").unwrap())
        .await
        .unwrap()
}

pub async fn database() -> TestDatabase {
    let admin = admin_pool().await;
    let runtime = runtime_pool().await;
    let db = Arc::new(Database::new(runtime.clone(), &LOGIN_CODE_KEY).unwrap());
    TestDatabase { admin, runtime, db }
}

/// A unique mailbox that no other test run can collide with.
pub fn mailbox() -> String {
    format!("{}@example.test", uuid::Uuid::now_v7())
}

/// An account signed in through the real link flow.
pub struct SignedIn {
    pub actor: Actor,
    pub email: String,
    pub session: String,
}

pub async fn sign_in(db: &Database) -> SignedIn {
    sign_in_as(db, &mailbox()).await
}

pub async fn sign_in_as(db: &Database, email: &str) -> SignedIn {
    let link = db.issue_login(email, &SystemSecrets).await.unwrap().0.token;
    let session = SystemSecrets.token();
    let actor = db
        .consume_login(LoginProof::Token(&link), &session, SignInDetails::UNKNOWN)
        .await
        .unwrap();
    SignedIn {
        actor,
        email: email.to_owned(),
        session,
    }
}
