use application::Authentication;
use application::Organizations;
use application::Projects;
use application::administration::Administration;
use application::invitations::Invitations;
use application::memberships::Memberships;
use bootstrap::{Config, Failure};
use infrastructure::postgres::Database;
use infrastructure::redis::RedisAdapters;
use infrastructure::system::{SystemClock, SystemIds, SystemSecrets};
use sqlx::PgPool;
use std::sync::Arc;

pub(crate) struct ServerServices {
    pub(crate) db: Arc<Database>,
    pub(crate) state: api::State,
    pub(crate) redis: Option<Arc<RedisAdapters>>,
}

impl ServerServices {
    pub(crate) async fn build(config: &Config, pool: &PgPool) -> Result<Self, Failure> {
        let db = Arc::new(Database::new(pool.clone()).map_err(|_| Failure::Dependency)?);
        let secrets = Arc::new(SystemSecrets);
        let mail = config.mail().map_err(|_| Failure::Configuration)?;
        let mut auth = Authentication::new(db.clone(), mail, secrets.clone());
        let mut projects = Projects::new(db.clone(), Arc::new(SystemIds));
        let mut redis_metrics = None;
        if let Ok(url) = std::env::var("REDIS_URL") {
            let redis = Arc::new(
                RedisAdapters::connect(
                    &url,
                    &std::env::var("ENVIRONMENT").map_err(|_| Failure::Configuration)?,
                )
                .await
                .map_err(|_| Failure::Dependency)?,
            );
            auth = auth.with_limiter(redis.clone());
            redis_metrics = Some(redis.clone());
            projects = projects.with_cache(redis);
        }
        let state = api::State::new(
            Arc::new(auth),
            Arc::new(Organizations::new(db.clone(), Arc::new(SystemIds))),
            Arc::new(projects),
            secrets,
            config.origin().to_owned(),
            Arc::new(Memberships::new(db.clone())),
            Arc::new(Invitations::new(
                db.clone(),
                Arc::new(SystemIds),
                Arc::new(SystemClock),
            )),
            Arc::new(Administration::new(db.clone())),
        );
        Ok(Self {
            db,
            state,
            redis: redis_metrics,
        })
    }
}
