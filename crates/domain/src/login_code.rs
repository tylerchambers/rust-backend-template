use crate::Error;

/// Validated six-digit one-time mailbox login code, preserving leading zeroes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoginCode<'a>(&'a str);

impl<'a> LoginCode<'a> {
    /// Validate that the input consists of exactly six ASCII digits.
    ///
    /// # Errors
    /// Returns `Invalid` for any other length or non-digit character.
    pub fn parse(raw: &'a str) -> Result<Self, Error> {
        if raw.len() != 6 || !raw.bytes().all(|b| b.is_ascii_digit()) {
            return Err(Error::Invalid);
        }
        Ok(Self(raw))
    }

    #[must_use]
    pub const fn as_str(&self) -> &'a str {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::LoginCode;
    use crate::Error;

    #[test]
    fn login_code_preserves_leading_zeroes_and_rejects_malformed_inputs() {
        assert_eq!(LoginCode::parse("004219").map(|c| c.as_str()), Ok("004219"));
        for bad in [
            "",
            "12345",
            "1234567",
            "12345a",
            " 12345",
            "12345 ",
            "١٢٣٤٥٦",
        ] {
            assert_eq!(LoginCode::parse(bad), Err(Error::Invalid), "{bad:?}");
        }
    }
}
