use ring::hmac;
use sha2::{Digest, Sha256};

/// Compute a 32-byte SHA-256 digest of a bearer secret or rate-limit key.
#[must_use]
pub(crate) fn token_hash_bytes(value: &str) -> [u8; 32] {
    Sha256::digest(value.as_bytes()).into()
}

/// Compute the SHA-256 digest as a `Vec<u8>` for storage bindings and tests.
#[must_use]
pub fn token_hash(value: &str) -> Vec<u8> {
    token_hash_bytes(value).to_vec()
}

/// Compute a domain-separated HMAC-SHA256 tag binding a short code to its mailbox and purpose.
#[must_use]
pub(crate) fn code_mac(key: &hmac::Key, domain: &[u8], email: &str, code: &str) -> hmac::Tag {
    let mut ctx = hmac::Context::with_key(key);
    ctx.update(domain);
    ctx.update(email.as_bytes());
    ctx.update(&[0]);
    ctx.update(code.as_bytes());
    ctx.sign()
}

#[cfg(test)]
mod tests {
    use super::{code_mac, token_hash, token_hash_bytes};
    use ring::hmac;

    #[test]
    fn code_mac_separates_domains_mailboxes_and_codes() {
        let key = hmac::Key::new(hmac::HMAC_SHA256, &[7; 32]);
        let login = code_mac(&key, b"login-code-v1\0", "a@example.test", "004219");
        let operator = code_mac(
            &key,
            b"platform-operator-code-v1\0",
            "a@example.test",
            "004219",
        );
        let other_email = code_mac(&key, b"login-code-v1\0", "b@example.test", "004219");
        let other_code = code_mac(&key, b"login-code-v1\0", "a@example.test", "004218");
        assert_ne!(login.as_ref(), operator.as_ref());
        assert_ne!(login.as_ref(), other_email.as_ref());
        assert_ne!(login.as_ref(), other_code.as_ref());
        assert_eq!(token_hash("abc"), token_hash_bytes("abc").to_vec());
    }
}
