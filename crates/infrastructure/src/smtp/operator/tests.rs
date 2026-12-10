#![allow(
    clippy::unwrap_used,
    reason = "Unexpected test results must fail immediately"
)]

use super::*;
use application::{
    Secrets,
    operator_auth::{OperatorAuthentication, OperatorRepository},
    platform::PlatformOperator,
};
use std::sync::Mutex;
use tokio::sync::oneshot;
use uuid::Uuid;

const ACTIVE: &str = "active@example.test";
const UNKNOWN: &str = "unknown@example.test";

#[derive(Default)]
struct Directory(Mutex<u32>);

#[async_trait]
impl OperatorRepository for Directory {
    async fn issue_code(&self, email: &str, _: &dyn Secrets) -> Result<Option<String>, Error> {
        match email {
            ACTIVE => {
                let mut generation = self.0.lock().unwrap();
                *generation += 1;
                Ok(Some(format!("{:06}", *generation)))
            }
            "limited@example.test" => Err(Error::RateLimited),
            "unavailable@example.test" => Err(Error::Unavailable),
            _ => Ok(None),
        }
    }

    async fn consume_code(&self, email: &str, code: &str, _: &str) -> Result<(), Error> {
        if email == ACTIVE && code == format!("{:06}", *self.0.lock().unwrap()) {
            Ok(())
        } else {
            Err(Error::Unauthenticated)
        }
    }

    async fn current_operator(&self, _: &str) -> Result<PlatformOperator, Error> {
        unreachable!()
    }
    async fn logout_operator(&self, _: &str) -> Result<(), Error> {
        unreachable!()
    }
    async fn provision_operator(&self, _: &str, _: &str, _: Uuid, _: &str) -> Result<(), Error> {
        unreachable!()
    }
    async fn revoke_operator(
        &self,
        _: &str,
        _: domain::OperatorId,
        _: Uuid,
        _: &str,
    ) -> Result<(), Error> {
        unreachable!()
    }
}

struct Attempt {
    email: String,
    code: String,
    finish: oneshot::Sender<Result<(), Error>>,
}

struct Mail(mpsc::UnboundedSender<Attempt>);

#[async_trait]
impl OperatorMailer for Mail {
    async fn send_operator_code(&self, email: &str, code: &str) -> Result<(), Error> {
        let (finish, result) = oneshot::channel();
        self.0
            .send(Attempt {
                email: email.to_owned(),
                code: code.to_owned(),
                finish,
            })
            .map_err(|_| Error::Unavailable)?;
        result.await.unwrap()
    }
}

fn fixture() -> (
    OperatorAuthentication,
    Arc<OperatorMailQueue>,
    mpsc::UnboundedReceiver<Attempt>,
) {
    let (tx, rx) = mpsc::unbounded_channel();
    let queue = Arc::new(OperatorMailQueue::start(Arc::new(Mail(tx))));
    let auth = OperatorAuthentication::new(
        Arc::new(Directory::default()),
        queue.clone(),
        Arc::new(crate::system::SystemSecrets),
    );
    (auth, queue, rx)
}

#[tokio::test(start_paused = true)]
async fn smtp_outage_does_not_change_acceptance_or_hide_issuer_errors() {
    let (auth, _queue, mut attempts) = fixture();
    for email in [UNKNOWN, ACTIVE] {
        // Strictly shorter than the SMTP deadline: a hidden wait must fail the test.
        assert_eq!(
            timeout(SEND_TIMEOUT / 2, auth.request(email))
                .await
                .unwrap(),
            Ok(())
        );
    }
    let first = attempts.recv().await.unwrap();
    assert_eq!(first.email, ACTIVE);
    for email in [UNKNOWN, ACTIVE] {
        assert_eq!(
            timeout(SEND_TIMEOUT / 2, auth.request(email))
                .await
                .unwrap(),
            Ok(())
        );
    }
    first.finish.send(Err(Error::Unavailable)).unwrap();
    let second = attempts.recv().await.unwrap();
    assert_eq!(second.email, ACTIVE);
    assert_eq!(
        auth.request("limited@example.test").await,
        Err(Error::RateLimited)
    );
    assert_eq!(
        auth.request("unavailable@example.test").await,
        Err(Error::Unavailable)
    );
    for email in [UNKNOWN, ACTIVE] {
        assert_eq!(auth.request(email).await, Ok(()));
    }
    second.finish.send(Ok(())).unwrap();
    let recovered = attempts.recv().await.unwrap();
    assert_eq!(recovered.email, ACTIVE);
    recovered.finish.send(Ok(())).unwrap();
}

#[tokio::test(start_paused = true)]
async fn saturation_rejects_both_mailboxes_without_replacing_the_delivered_code() {
    let (auth, queue, mut attempts) = fixture();
    auth.request(ACTIVE).await.unwrap();
    let first = attempts.recv().await.unwrap();
    for _ in 0..QUEUE_CAPACITY {
        auth.request(ACTIVE).await.unwrap();
    }
    for email in [ACTIVE, UNKNOWN] {
        assert_eq!(auth.request(email).await, Err(Error::Unavailable));
    }
    first.finish.send(Ok(())).unwrap();
    let mut latest = first.code;
    for _ in 0..QUEUE_CAPACITY {
        let attempt = attempts.recv().await.unwrap();
        latest = attempt.code;
        attempt.finish.send(Ok(())).unwrap();
    }
    assert!(auth.confirm(ACTIVE, &latest).await.is_ok());
    assert_eq!(auth.request(ACTIVE).await, Ok(()));
    let mut pending = attempts.recv().await.unwrap();
    // Dropping the service cancels even an in-flight attempt without waiting for SMTP.
    drop(auth);
    drop(queue);
    timeout(SEND_TIMEOUT / 2, pending.finish.closed())
        .await
        .unwrap();
}
