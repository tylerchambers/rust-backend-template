/// Secret token generation is injected and never enters tracing fields.
pub trait Secrets: Send + Sync {
    fn token(&self) -> String;
    /// Uniformly random six-digit decimal string for mailbox verification.
    fn login_code(&self) -> String;
}
