pub mod operator;

use application::authentication::{EmailChallenge, LoginMailer};
use async_trait::async_trait;
use domain::Error;
use lettre::{
    AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor,
    message::{Mailbox, header::ContentType},
    transport::smtp::authentication::Credentials,
};
use std::time::Duration;

pub struct SmtpMailer {
    transport: AsyncSmtpTransport<Tokio1Executor>,
    origin: String,
    from: Mailbox,
}
impl SmtpMailer {
    async fn send_message(&self, email: &str, subject: &str, body: String) -> Result<(), Error> {
        let message = Message::builder()
            .from(self.from.clone())
            .to(email.parse().map_err(|_| Error::Invalid)?)
            .subject(subject)
            .header(ContentType::TEXT_PLAIN)
            .body(body)
            .map_err(|_| Error::Invalid)?;
        self.transport.send(message).await.map_err(|_| {
            tracing::error!(operation = "smtp.send", "mail delivery failed");
            Error::Unavailable
        })?;
        Ok(())
    }
    /// Plain SMTP is restricted to an explicitly selected loopback capture endpoint.
    /// # Errors
    /// Returns `Invalid` for non-loopback capture hosts.
    pub fn local_capture(host: &str, port: u16, origin: &str) -> Result<Self, Error> {
        if !matches!(host, "127.0.0.1" | "localhost" | "::1") {
            return Err(Error::Invalid);
        }
        Ok(Self {
            transport: AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(host)
                .port(port)
                .timeout(Some(Duration::from_secs(10)))
                .build(),
            origin: origin.into(),
            from: "login@example.test".parse().map_err(|_| Error::Invalid)?,
        })
    }
    /// Production SMTP requires STARTTLS with certificate verification.
    /// # Errors
    /// Returns `Invalid` for an invalid sender, TLS configuration or non-HTTPS public origin.
    pub fn production(
        host: &str,
        username: String,
        password: String,
        from: &str,
        origin: String,
    ) -> Result<Self, Error> {
        Self::production_endpoint(host, 587, username, password, from, origin, None)
    }
    /// Configure verified STARTTLS with an optional additional trust root.
    ///
    /// # Errors
    /// Returns `Invalid` for an invalid sender, origin, host, certificate or TLS configuration.
    pub fn production_endpoint(
        host: &str,
        port: u16,
        username: String,
        password: String,
        from: &str,
        origin: String,
        ca: Option<&[u8]>,
    ) -> Result<Self, Error> {
        use lettre::transport::smtp::client::{Certificate, Tls, TlsParameters};
        if !origin.starts_with("https://") {
            return Err(Error::Invalid);
        }
        let from = from.parse().map_err(|_| Error::Invalid)?;
        let mut tls = TlsParameters::builder(host.into());
        if let Some(ca) = ca {
            tls = tls.add_root_certificate(Certificate::from_pem(ca).map_err(|_| Error::Invalid)?);
        }
        let tls = tls.build().map_err(|_| Error::Invalid)?;
        let transport = AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(host)
            .map_err(|_| Error::Invalid)?
            .port(port)
            .tls(Tls::Required(tls))
            .credentials(Credentials::new(username, password))
            .timeout(Some(Duration::from_secs(10)))
            .build();
        Ok(Self {
            transport,
            origin,
            from,
        })
    }
}
#[async_trait]
impl application::invitations::InvitationMailer for SmtpMailer {
    async fn send_invitation(
        &self,
        delivery: &application::invitations::InvitationDelivery,
    ) -> Result<(), Error> {
        use application::authentication::LoginAudience;
        let org = &delivery.organization_name;
        let (subject, instructions) = match delivery.audience {
            LoginAudience::New => (
                format!("Welcome to Project desk — join {org}"),
                "Welcome to Project desk! Confirm your email to create your account.",
            ),
            LoginAudience::Returning => (
                format!("You’re invited to join {org}"),
                "Sign in to review your invitation.",
            ),
        };
        self.send_message(
            &delivery.email,
            &subject,
            format!(
                "{inviter} invited you to join {org}.\n\n{instructions}\n{origin}/sign-in?next=invites#{token}\n\nOr enter this code on the sign-in page: {code}\n\nUse {email} to sign in. The link and code expire in 10 minutes. Signing in does not join the organization. Open {origin}/invites to accept or decline.",
                inviter = delivery.inviter_name,
                origin = self.origin,
                token = delivery.challenge.token,
                email = delivery.email,
                code = delivery.challenge.code,
            ),
        )
        .await
    }
}
#[async_trait]
impl LoginMailer for SmtpMailer {
    async fn send_login(
        &self,
        email: &str,
        challenge: &EmailChallenge,
        audience: application::authentication::LoginAudience,
    ) -> Result<(), Error> {
        use application::authentication::LoginAudience;
        let (subject, introduction) = match audience {
            LoginAudience::New => (
                "Welcome to Project desk",
                "Welcome! Confirm your email to create your Project desk account.",
            ),
            LoginAudience::Returning => (
                "Sign in to Project desk",
                "Use this link to sign in to your Project desk account.",
            ),
        };
        self.send_message(
            email,
            subject,
            format!(
                "{introduction}\n{}/sign-in#{}\n\nOr enter this code on the sign-in page: {}\n\nUse either option within 10 minutes. If you didn’t request this email, you can ignore it.",
                self.origin, challenge.token, challenge.code
            ),
        )
        .await
    }
    async fn send_email_change(
        &self,
        email: &str,
        challenge: &EmailChallenge,
    ) -> Result<(), Error> {
        self.send_message(
            email,
            "Confirm your new sign-in email",
            format!(
                "Confirm your new sign-in email for Project desk:\n{}/account/settings#email-change={}\n\nOr enter this code in Account settings: {}\n\nUse either option within 10 minutes, in the browser where you requested the change. You’ll stay signed in on all your devices.\n\nIf you didn’t request this change, ignore this email and don’t share the code.",
                self.origin, challenge.token, challenge.code
            ),
        )
        .await
    }
}

#[async_trait]
impl operator::OperatorMailer for SmtpMailer {
    async fn send_operator_code(&self, email: &str, code: &str) -> Result<(), Error> {
        self.send_message(
            email,
            "Platform operator sign-in code",
            format!(
                "Your platform operator sign-in code is: {code}\n\nEnter it on the Administration sign-in page within 10 minutes. If you didn’t request this code, do not share it."
            ),
        )
        .await
    }
}
