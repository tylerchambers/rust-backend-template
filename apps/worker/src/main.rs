use bootstrap::{Config, Failure, enforce_runtime_role, logging, shutdown};
use infrastructure::postgres::Database;
use std::sync::Arc;

#[tokio::main]
async fn main() {
    if let Err(error) = worker().await {
        eprintln!("{{\"level\":\"error\",\"code\":\"{}\"}}", error.category());
        std::process::exit(1);
    }
}

async fn worker() -> Result<(), Failure> {
    if std::env::args_os().nth(1).is_some() {
        return Err(Failure::InvalidCommand);
    }
    logging();
    let config = Config::load().map_err(|_| Failure::Configuration)?;
    let pool = config.pool().await.map_err(|_| Failure::DatabaseConnect)?;
    enforce_runtime_role(&pool)
        .await
        .map_err(|_| Failure::RuntimeRole)?;
    let client = infrastructure::river::client::worker_client(
        Database::new(pool.clone(), config.login_code_key()).map_err(|_| Failure::Dependency)?,
        config.mail().map_err(|_| Failure::Configuration)?,
        Arc::new(infrastructure::system::SystemSecrets),
    )
    .map_err(|_| Failure::WorkerStart)?;
    let mut run = client
        .start_with_graceful_stop(shutdown())
        .map_err(|_| Failure::WorkerStart)?;
    tracing::info!(operation = "worker.ready");
    run.wait().await.map_err(|_| Failure::WorkerRun)?;
    pool.close().await;
    Ok(())
}
