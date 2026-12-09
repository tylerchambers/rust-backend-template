use application::Secrets;
use rand::RngExt;
use uuid::Uuid;

pub struct SystemIds;
impl application::IdGenerator for SystemIds {
    fn organization(&self) -> domain::OrganizationId {
        Uuid::now_v7().into()
    }
    fn project(&self) -> domain::ProjectId {
        Uuid::now_v7().into()
    }
    fn invitation(&self) -> domain::InvitationId {
        Uuid::now_v7().into()
    }
    fn notification(&self) -> domain::NotificationId {
        Uuid::now_v7().into()
    }
}
pub struct SystemClock;
impl application::Clock for SystemClock {
    fn now(&self) -> jiff::Timestamp {
        jiff::Timestamp::now()
    }
}

pub struct SystemSecrets;
impl Secrets for SystemSecrets {
    fn token(&self) -> String {
        hex::encode(rand::rng().random::<[u8; 32]>())
    }
    fn login_code(&self) -> String {
        format!("{:06}", rand::rng().random_range(0..1_000_000u32))
    }
}
