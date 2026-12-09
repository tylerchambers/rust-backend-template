use crate::Error;

/// Validate the shared organization/project name contract.
///
/// # Errors
/// Returns `Invalid` for blank names, control characters or more than 120 characters.
pub fn validate_name(name: &str) -> Result<(), Error> {
    if name.trim().is_empty() || name.chars().count() > 120 || name.chars().any(char::is_control) {
        Err(Error::Invalid)
    } else {
        Ok(())
    }
}

/// Validated operator-supplied audit note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AuditReason<'a>(&'a str);

impl<'a> AuditReason<'a> {
    /// Trim and validate an audit note at the command boundary.
    ///
    /// # Errors
    /// Returns `Invalid` for blank, multiline, control-character, or >500-character notes.
    pub fn parse(raw: &'a str) -> Result<Self, Error> {
        let reason = raw.trim();
        if reason.is_empty() || reason.chars().count() > 500 || reason.chars().any(char::is_control)
        {
            return Err(Error::Invalid);
        }
        Ok(Self(reason))
    }

    #[must_use]
    pub const fn as_str(&self) -> &'a str {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::AuditReason;
    use crate::Error;

    #[test]
    fn audit_reason_trims_and_rejects_blank_control_and_overlong_notes() {
        assert_eq!(
            AuditReason::parse("  Ticket #42  ").map(|r| r.as_str()),
            Ok("Ticket #42")
        );
        assert_eq!(AuditReason::parse("   "), Err(Error::Invalid));
        assert_eq!(AuditReason::parse("line1\nline2"), Err(Error::Invalid));
        assert_eq!(AuditReason::parse(&"a".repeat(501)), Err(Error::Invalid));
        assert!(AuditReason::parse(&"a".repeat(500)).is_ok());
    }
}
