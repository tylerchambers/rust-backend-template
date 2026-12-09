#![allow(
    clippy::unwrap_used,
    reason = "Unexpected test results must fail immediately"
)]

use application::operator_auth::OperatorCodeDelivery;
use async_trait::async_trait;
use domain::{EmailAddress, Error};
use infrastructure::smtp::operator::{OperatorMailQueue, OperatorMailer};
use std::{
    io::Write,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::Notify;

const MAILBOX: &str = "private@example.test";
const STALLED: &str = "010234";
const REJECTED: &str = "020345";
const DELIVERED: &str = "030456";

#[derive(Default)]
struct Mail(Notify);

#[async_trait]
impl OperatorMailer for Mail {
    async fn send_operator_code(&self, _: &str, code: &str) -> Result<(), Error> {
        match code {
            STALLED => std::future::pending().await,
            REJECTED => Err(Error::Unavailable),
            DELIVERED => {
                self.0.notify_one();
                Ok(())
            }
            _ => unreachable!(),
        }
    }
}

#[derive(Clone, Default)]
struct Capture(Arc<Mutex<Vec<u8>>>);

impl Write for Capture {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().write(bytes)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

// This integration target has its own process and subscriber, including for spawned senders.
#[tokio::test(start_paused = true)]
async fn delivery_timeout_and_transport_failure_have_private_redacted_outcomes() {
    let logs = Capture::default();
    let writer = logs.clone();
    let subscriber = tracing_subscriber::fmt()
        .json()
        .without_time()
        .with_writer(move || writer.clone())
        .finish();
    tracing::subscriber::set_global_default(subscriber).unwrap();
    let mail = Arc::new(Mail::default());
    let queue = OperatorMailQueue::start(mail.clone());
    for code in [STALLED, REJECTED, DELIVERED] {
        let submit = queue.try_reserve().unwrap();
        submit(EmailAddress::parse(MAILBOX).unwrap(), code.to_owned());
    }
    // The last send starts only after the sender reports both prior outcomes.
    tokio::time::timeout(Duration::from_secs(60), mail.0.notified())
        .await
        .unwrap();

    let logs = String::from_utf8(logs.0.lock().unwrap().clone()).unwrap();
    for sensitive in [MAILBOX, STALLED, REJECTED, DELIVERED] {
        assert!(!logs.contains(sensitive));
    }
    let reasons: Vec<_> = serde_json::Deserializer::from_str(&logs)
        .into_iter::<serde_json::Value>()
        .map(|line| line.unwrap()["fields"]["reason"].clone())
        .collect();
    assert_eq!(reasons, ["timeout", "smtp"]);
}
