/// Install the shared JSON logger without enabling third-party dependency logs.
pub fn logging() {
    let _ = tracing_subscriber::fmt()
        .json()
        .with_writer(std::io::stderr)
        .with_env_filter("bootstrap=info,server=info,worker=info,api=info,infrastructure=info")
        .try_init();
}

/// Wait for Ctrl-C or, on Unix, SIGTERM.
///
/// # Panics
/// Panics if the Unix SIGTERM handler cannot be installed.
#[expect(
    clippy::expect_used,
    reason = "Failure to install the OS shutdown handler is a fatal runtime defect"
)]
pub async fn shutdown() {
    #[cfg(unix)]
    {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("signal handler");
        tokio::select! {_ = tokio::signal::ctrl_c()=>{},_ = term.recv()=>{}}
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}
