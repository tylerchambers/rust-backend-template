#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "Test setup and assertions must fail immediately on unexpected errors"
)]

use application::Organizations;
use application::Projects;
use application::Secrets;
use application::authentication::IdentityRepository;
use application::authentication::LoginProof;
use infrastructure::postgres::Database;
use infrastructure::system::SystemIds;
use infrastructure::system::SystemSecrets;
use std::sync::Arc;
use uuid::Uuid;
#[path = "../../application/tests/support/project_contract.rs"]
mod contract;
#[tokio::test]
async fn postgres_obeys_shared_project_contract() {
    let pool = sqlx::PgPool::connect(&std::env::var("TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    migrate::migrate(&pool).await.unwrap();
    let runtime = sqlx::PgPool::connect(&std::env::var("DATABASE_URL").unwrap())
        .await
        .unwrap();
    let db = Arc::new(Database::new(runtime, &[17; 32]).unwrap());
    let mut actors = Vec::new();
    for _ in 0..3 {
        let session = SystemSecrets.token();
        let link = db
            .issue_login(&format!("{}@example.test", Uuid::now_v7()), &SystemSecrets)
            .await
            .unwrap()
            .0
            .token;
        actors.push(
            db.consume_login(
                LoginProof::Token(&link),
                &session,
                application::authentication::SignInDetails::UNKNOWN,
            )
            .await
            .unwrap(),
        );
    }
    let org = Organizations::new(db.clone(), Arc::new(SystemIds))
        .create(&actors[0], "Contract".into())
        .await
        .unwrap();
    sqlx::query("INSERT INTO memberships(organization_id,user_id,is_admin) VALUES($1,$2,false)")
        .bind(org.into_uuid())
        .bind(actors[1].user_id.into_uuid())
        .execute(&pool)
        .await
        .unwrap();
    contract::project_contract(
        &Projects::new(
            db,
            Arc::new(SystemIds),
            Arc::new(infrastructure::system::SystemClock),
        ),
        &actors[1],
        &actors[2],
        org,
    )
    .await;
}
