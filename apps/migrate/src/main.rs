use sqlx::postgres::PgPoolOptions;
use std::{process::ExitCode, time::Duration};

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(code) => {
            eprintln!("{{\"level\":\"error\",\"code\":\"{code}\"}}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), &'static str> {
    if std::env::args_os().nth(1).is_some() {
        return Err("invalid_command");
    }
    let database = std::env::var("DATABASE_URL").map_err(|_| "configuration")?;
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(Duration::from_secs(5))
        .connect(&database)
        .await
        .map_err(|_| "database_connect")?;
    migrate::migrate(&pool).await.map_err(|_| "migration")?;
    pool.close().await;
    Ok(())
}
