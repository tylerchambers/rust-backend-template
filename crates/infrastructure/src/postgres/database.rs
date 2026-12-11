use crate::InfraResult;
use riverqueue::Client;
use sqlx::PgPool;

#[derive(Clone)]
pub struct Database {
    pub(crate) pool: PgPool,
    pub jobs: Client,
    pub(super) login_code_key: std::sync::Arc<ring::hmac::Key>,
}

impl Database {
    /// Construct database adapters and a River client over the supplied pool.
    ///
    /// # Errors
    /// Propagates River client configuration errors.
    pub fn new(pool: PgPool, login_code_key: &[u8; 32]) -> InfraResult<Self> {
        let jobs = Client::builder(pool.clone()).build()?;
        Ok(Self {
            pool,
            jobs,
            login_code_key: std::sync::Arc::new(ring::hmac::Key::new(
                ring::hmac::HMAC_SHA256,
                login_code_key,
            )),
        })
    }
}
