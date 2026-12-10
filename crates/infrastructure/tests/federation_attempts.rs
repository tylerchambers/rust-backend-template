#![allow(
    clippy::unwrap_used,
    reason = "Unexpected fixture setup or authorization results fail the test"
)]
use application::{
    Secrets,
    federation::FederationRepository,
    federation_flow::{Attempt, AttemptStore, Connection, Purpose},
};
use domain::Error;
use infrastructure::{
    postgres::{Database, token_hash},
    system::SystemSecrets,
};
use uuid::Uuid;

#[tokio::test]
async fn only_one_redeemer_gets_the_bound_verifier_and_expired_attempts_are_never_returned() {
    let owner = sqlx::PgPool::connect(&std::env::var("TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    migrate::migrate(&owner).await.unwrap();
    let runtime = sqlx::PgPool::connect(&std::env::var("DATABASE_URL").unwrap())
        .await
        .unwrap();
    let db = Database::new(runtime, &[7; 32]).unwrap();
    let connection = Connection {
        id: format!("test-{}", Uuid::now_v7()),
        label: "Test".into(),
        namespace: "https://accounts.example.test".into(),
        organization: None,
    };
    db.register_connection(&connection).await.unwrap();
    let browser = SystemSecrets.token();
    for expired in [false, true] {
        let state = SystemSecrets.token();
        let expected = db
            .save(Attempt {
                connection: &connection,
                purpose: Purpose::SignIn,
                actor: None,
                state: &state,
                browser: &browser,
            })
            .await
            .unwrap();
        assert_ne!(token_hash(&expected.nonce), token_hash(&expected.verifier));
        assert!(matches!(
            db.claim("other", &state, &browser).await,
            Err(Error::Unauthenticated)
        ));
        assert!(matches!(
            db.claim(&connection.id, &state, "other").await,
            Err(Error::Unauthenticated)
        ));
        if expired {
            sqlx::query(
                "UPDATE federation_attempts SET expires_at=clock_timestamp() WHERE state_hash=$1",
            )
            .bind(token_hash(&state))
            .execute(&owner)
            .await
            .unwrap();
            assert!(matches!(
                db.claim(&connection.id, &state, &browser).await,
                Err(Error::Unauthenticated)
            ));
        } else {
            let (a, b) = tokio::join!(
                db.claim(&connection.id, &state, &browser),
                db.claim(&connection.id, &state, &browser)
            );
            let ((Ok(won), Err(Error::Unauthenticated)) | (Err(Error::Unauthenticated), Ok(won))) =
                (a, b)
            else {
                panic!("exactly one valid callback must claim the state");
            };
            assert!(
                won.secrets.verifier == expected.verifier && won.secrets.nonce == expected.nonce
            );
        }
    }
}
