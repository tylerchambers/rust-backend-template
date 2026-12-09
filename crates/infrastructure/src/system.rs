use application::{Secrets, authentication::SessionCountryLookup};
use rand::RngExt;
use std::net::IpAddr;
use std::path::Path;
use uuid::Uuid;

/// Local `MaxMind` country reader; never contacts any network service.
pub struct MaxMindCountryLookup {
    reader: maxminddb::Reader<Vec<u8>>,
}

impl MaxMindCountryLookup {
    /// Load the local country database file once at startup.
    ///
    /// # Errors
    /// Returns an error if the configured file cannot be opened as a `MaxMind` database.
    pub fn open(path: &Path) -> Result<Self, maxminddb::MaxMindDbError> {
        Ok(Self {
            reader: maxminddb::Reader::open_readfile(path)?,
        })
    }
}

impl SessionCountryLookup for MaxMindCountryLookup {
    fn country_code(&self, source: IpAddr) -> Option<String> {
        self.reader
            .lookup(source)
            .ok()?
            .decode_path::<&str>(&maxminddb::path!["country", "iso_code"])
            .ok()?
            .filter(|code| code.len() == 2 && code.bytes().all(|byte| byte.is_ascii_uppercase()))
            .map(str::to_owned)
    }
}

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
