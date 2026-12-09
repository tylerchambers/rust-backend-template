#[cfg(test)]
mod tests;

use application::operator_auth::{OperatorCodeDelivery, ReservedOperatorDelivery};
use async_trait::async_trait;
use domain::{EmailAddress, Error};
use std::{sync::Arc, time::Duration};
use tokio::{sync::mpsc, task::JoinHandle, time::timeout};

const QUEUE_CAPACITY: usize = 8;
const SEND_TIMEOUT: Duration = Duration::from_secs(10);

#[async_trait]
pub trait OperatorMailer: Send + Sync {
    async fn send_operator_code(&self, email: &str, code: &str) -> Result<(), Error>;
}

/// API-local, best-effort delivery. No repository, issuer credentials or durable job payload.
/// One send is active at a time; pending sends and reservations share the bounded queue.
pub struct OperatorMailQueue {
    sender: mpsc::Sender<(EmailAddress, String)>,
    task: JoinHandle<()>,
}

impl OperatorMailQueue {
    /// Start on the API's Tokio runtime. Each committed proof is attempted at most once:
    /// a timeout may mean SMTP accepted the message without acknowledging it.
    pub fn start(mailer: Arc<dyn OperatorMailer>) -> Self {
        let (sender, mut receiver) = mpsc::channel::<(EmailAddress, String)>(QUEUE_CAPACITY);
        let task = tokio::spawn(async move {
            while let Some((email, code)) = receiver.recv().await {
                let send = mailer.send_operator_code(email.as_str(), &code);
                let reason = match timeout(SEND_TIMEOUT, send).await {
                    Ok(Ok(())) => continue,
                    Ok(Err(_)) => "smtp",
                    Err(_) => "timeout",
                };
                tracing::warn!(operation = "operator.mail", reason);
            }
        });
        Self { sender, task }
    }
}

impl OperatorCodeDelivery for OperatorMailQueue {
    fn try_reserve(&self) -> Result<ReservedOperatorDelivery<'_>, Error> {
        let slot = self.sender.try_reserve().map_err(|err| {
            let reason = match err {
                mpsc::error::TrySendError::Full(()) => "overloaded",
                mpsc::error::TrySendError::Closed(()) => "stopped",
            };
            tracing::warn!(operation = "operator.mail", reason);
            Error::Unavailable
        })?;
        Ok(Box::new(move |email, code| slot.send((email, code))))
    }
}

impl Drop for OperatorMailQueue {
    fn drop(&mut self) {
        // Shutdown discards queued proofs and cancels the active send rather than
        // detaching work or delaying API shutdown. The operator can request a new code.
        self.task.abort();
    }
}
