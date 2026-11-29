mod config;
mod metrics;
mod services;

use bootstrap::{Failure, enforce_runtime_role, logging, shutdown};
use config::ServerConfig;
use metrics::monitored_router;
use services::ServerServices;

#[tokio::main]
async fn main() {
    if let Err(error) = server().await {
        eprintln!("{{\"level\":\"error\",\"code\":\"{}\"}}", error.category());
        std::process::exit(1);
    }
}

async fn server() -> Result<(), Failure> {
    if std::env::args_os().nth(1).is_some() {
        return Err(Failure::InvalidCommand);
    }
    logging();
    let config = ServerConfig::load().map_err(|_| Failure::Configuration)?;
    let pool = config
        .runtime
        .pool()
        .await
        .map_err(|_| Failure::DatabaseConnect)?;
    enforce_runtime_role(&pool)
        .await
        .map_err(|_| Failure::RuntimeRole)?;
    let services = ServerServices::build(&config.runtime, &pool).await?;
    let state = services.state.with_trusted_proxies(config.trusted_proxies);
    let listener = tokio::net::TcpListener::bind(config.bind)
        .await
        .map_err(|_| Failure::ListenerBind)?;
    tracing::info!(operation = "server.ready");
    let router = monitored_router(state, services.db, services.redis);
    axum::serve(
        listener,
        router.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown())
    .await
    .map_err(|_| Failure::Serve)?;
    pool.close().await;
    Ok(())
}
