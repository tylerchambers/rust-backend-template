use crate::config::{CaptchaConfig, ServerConfig};
use application::Authentication;
use application::Organizations;
use application::Projects;
use application::administration::Administration;
use application::captcha::CaptchaVerifier;
use application::invitations::Invitations;
use application::memberships::Memberships;
use bootstrap::Failure;
use infrastructure::captcha::{SimulatedVerifier, SiteVerifier};
use infrastructure::postgres::{Database, OperatorIdentity};
use infrastructure::redis::RedisAdapters;
use infrastructure::system::{SystemClock, SystemIds, SystemSecrets};
use sqlx::PgPool;
use std::sync::Arc;

pub(crate) struct ServerServices {
    pub(crate) db: Arc<Database>,
    pub(crate) operator_issuer: Option<PgPool>,
    pub(crate) state: api::State,
    pub(crate) redis: Option<Arc<RedisAdapters>>,
}

impl ServerServices {
    pub(crate) async fn build(config: &ServerConfig, pool: &PgPool) -> Result<Self, Failure> {
        let db = Arc::new(
            Database::new(pool.clone(), config.runtime.login_code_key())
                .map_err(|_| Failure::Dependency)?,
        );
        let secrets = Arc::new(SystemSecrets);
        let mail = config.runtime.mail().map_err(|_| Failure::Configuration)?;
        let operator_issuer = if let Some(password) = &config.operator_issuer_password {
            Some(
                bootstrap::operator_issuer_pool(pool, password)
                    .await
                    .map_err(|_| Failure::RuntimeRole)?,
            )
        } else {
            None
        };
        let operator_identity = Arc::new(OperatorIdentity::new(
            db.as_ref().clone(),
            operator_issuer.clone(),
        ));
        let operator_auth = application::OperatorAuthentication::new(
            operator_identity,
            Arc::new(infrastructure::smtp::operator::OperatorMailQueue::start(
                mail.clone(),
            )),
            secrets.clone(),
        );
        let mut platform = application::PlatformAdministration::new(db.clone());
        let mut auth = Authentication::new(db.clone(), mail, secrets.clone());
        let mut projects = Projects::new(db.clone(), Arc::new(SystemIds), Arc::new(SystemClock));
        let mut invitations =
            Invitations::new(db.clone(), Arc::new(SystemIds), Arc::new(SystemClock));
        let mut redis_metrics = None;
        if let Some(redis_config) = &config.redis {
            let redis = Arc::new(
                RedisAdapters::connect(&redis_config.url, &redis_config.environment)
                    .await
                    .map_err(|_| Failure::Dependency)?,
            );
            auth = auth.with_limiter(redis.clone());
            invitations = invitations.with_limiter(redis.clone());
            redis_metrics = Some(redis.clone());
            platform = platform.with_cache(redis.clone());
            projects = projects.with_cache(redis);
        }
        let captcha = Arc::new(application::HumanVerification::new(captcha_verifier(
            config,
        )?));
        let state = api::State::new(
            Arc::new(auth),
            Arc::new(Organizations::new(db.clone(), Arc::new(SystemIds))),
            Arc::new(projects),
            Arc::new(application::Notifications::new(db.clone())),
            secrets,
            config.runtime.origin().into(),
            config.admin_origin.as_str().into(),
            Arc::new(Memberships::new(db.clone())),
            Arc::new(invitations),
            Arc::new(Administration::new(db.clone())),
            Arc::new(platform),
            Arc::new(operator_auth),
            captcha,
        );
        Ok(Self {
            db,
            operator_issuer,
            state,
            redis: redis_metrics,
        })
    }
}

/// Select the single CAPTCHA adapter. Nothing outside this function names a vendor.
fn captcha_verifier(config: &ServerConfig) -> Result<Arc<dyn CaptchaVerifier>, Failure> {
    let clock = Arc::new(SystemClock);
    let host = || config.runtime.public_host().ok_or(Failure::Configuration);
    Ok(match &config.captcha {
        CaptchaConfig::Simulated => Arc::new(SimulatedVerifier::new(clock)),
        CaptchaConfig::Recaptcha { site_key, secret } => Arc::new(
            SiteVerifier::recaptcha(secret.clone(), site_key.clone(), &host()?, clock)
                .map_err(|_| Failure::Configuration)?,
        ),
        CaptchaConfig::Hcaptcha { site_key, secret } => Arc::new(
            SiteVerifier::hcaptcha(secret.clone(), site_key.clone(), &host()?, clock)
                .map_err(|_| Failure::Configuration)?,
        ),
    })
}
