/// Application wall-clock time; adapters retain authoritative security-validity time.
pub trait Clock: Send + Sync {
    fn now(&self) -> jiff::Timestamp;
}
