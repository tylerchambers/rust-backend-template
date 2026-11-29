/// Closed executable-boundary diagnostics; never retains dependency messages.
#[derive(Debug, Clone, Copy)]
pub enum Failure {
    Configuration,
    DatabaseConnect,
    RuntimeRole,
    Dependency,
    ListenerBind,
    Serve,
    WorkerStart,
    WorkerRun,
    InvalidCommand,
}
impl Failure {
    /// Stable safe category for structured process diagnostics.
    #[must_use]
    pub const fn category(self) -> &'static str {
        match self {
            Self::Configuration => "configuration",
            Self::DatabaseConnect => "database_connect",
            Self::RuntimeRole => "runtime_role",
            Self::Dependency => "dependency",
            Self::ListenerBind => "listener_bind",
            Self::Serve => "serve",
            Self::WorkerStart => "worker_start",
            Self::WorkerRun => "worker_run",
            Self::InvalidCommand => "invalid_command",
        }
    }
}
