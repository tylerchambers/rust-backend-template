#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "Test setup and assertions must fail immediately on unexpected errors"
)]

use application::authentication::{RateLimitKey, SecurityLimiter};
use application::projects::ProjectCache;
use domain::{EmailAddress, Project};
use infrastructure::redis::RedisAdapters;
use uuid::Uuid;
#[tokio::test]
async fn cache_is_tenant_scoped_and_security_limiter_fails_closed() {
    let url = std::env::var("TEST_REDIS_URL").unwrap();
    let redis = RedisAdapters::connect(&url, "integration").await.unwrap();
    let raw = redis::Client::open(url).unwrap();
    let mut connection = raw.get_multiplexed_async_connection().await.unwrap();
    let a = domain::OrganizationId::from(Uuid::now_v7());
    let b = domain::OrganizationId::from(Uuid::now_v7());
    let p = Project::new(Uuid::now_v7().into(), a, "cached".into()).unwrap();
    redis.put(a, std::slice::from_ref(&p)).await.unwrap();
    let ttl: i64 = redis::cmd("PTTL")
        .arg(format!(
            "rust-backend-template:integration:tenant:{a}:projects:v1"
        ))
        .query_async(&mut connection)
        .await
        .unwrap();
    assert!((1..=30_000).contains(&ttl));
    assert_eq!(redis.get(a).await.unwrap().unwrap()[0].id, p.id);
    assert!(redis.get(b).await.unwrap().is_none());
    redis.invalidate(a).await.unwrap();
    assert!(redis.get(a).await.unwrap().is_none());
    let email = EmailAddress::parse(&format!("{}@example.test", Uuid::now_v7())).unwrap();
    for _ in 0..5 {
        redis.admit(RateLimitKey::Login(&email)).await.unwrap();
    }
    assert!(redis.admit(RateLimitKey::Login(&email)).await.is_err());
    let broken = EmailAddress::parse(&format!("broken-{}@example.test", Uuid::now_v7())).unwrap();
    let redis_key = format!(
        "rust-backend-template:integration:auth:{}",
        hex::encode(infrastructure::postgres::token_hash(broken.as_str()))
    );
    redis::cmd("SET")
        .arg(&redis_key)
        .arg("not-an-integer")
        .query_async::<()>(&mut connection)
        .await
        .unwrap();
    assert!(redis.admit(RateLimitKey::Login(&broken)).await.is_err());
    let mut registry = prometheus_client::registry::Registry::default();
    redis.register_metrics(&mut registry);
    let mut metrics = String::new();
    prometheus_client::encoding::text::encode(&mut metrics, &registry).unwrap();
    assert!(metrics.contains("redis_errors_total 1\n"));
    assert!(metrics.contains("redis_operation_duration_seconds_sum "));
    assert!(metrics.contains("# TYPE redis_operation_duration_seconds histogram"));
    assert!(metrics.contains("redis_operation_duration_seconds_count 12"));
    redis::cmd("DEL")
        .arg(redis_key)
        .query_async::<()>(&mut connection)
        .await
        .unwrap();
    assert!(
        RedisAdapters::connect("redis://127.0.0.1:1", "integration")
            .await
            .is_err()
    );
}
