use crate::{Error, OrganizationId, ProjectId, validate_name};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Project {
    pub id: ProjectId,
    pub organization_id: OrganizationId,
    pub name: String,
    pub version: i64,
    pub archived: bool,
}
impl Project {
    /// Create an active project at version one.
    ///
    /// # Errors
    /// Returns `Invalid` when the name is empty, too long or contains control characters.
    pub fn new(
        id: ProjectId,
        organization_id: OrganizationId,
        name: String,
    ) -> Result<Self, Error> {
        validate_name(&name)?;
        Ok(Self {
            id,
            organization_id,
            name,
            version: 1,
            archived: false,
        })
    }
    /// Verify that a change refers to the reviewed version.
    ///
    /// # Errors
    /// Returns `Conflict` if another change has superseded that version.
    pub fn expect_version(&self, expected: i64) -> Result<(), Error> {
        if self.version == expected {
            Ok(())
        } else {
            Err(Error::Conflict)
        }
    }
    /// Rename an active project only at the expected version.
    ///
    /// # Errors
    /// Returns `Conflict` for an archived project or stale/exhausted version,
    /// and `Invalid` for an invalid name.
    pub fn rename(&mut self, expected: i64, name: String) -> Result<(), Error> {
        self.expect_version(expected)?;
        if self.archived {
            return Err(Error::Conflict);
        }
        validate_name(&name)?;
        let next_version = self.version.checked_add(1).ok_or(Error::Conflict)?;
        self.name = name;
        self.version = next_version;
        Ok(())
    }
    /// Archive an active project, or restore an archived one.
    ///
    /// # Errors
    /// Returns `Conflict` for a stale/exhausted version or redundant transition.
    pub fn set_archived(&mut self, expected: i64, archived: bool) -> Result<(), Error> {
        self.expect_version(expected)?;
        if self.archived == archived {
            return Err(Error::Conflict);
        }
        self.version = self.version.checked_add(1).ok_or(Error::Conflict)?;
        self.archived = archived;
        Ok(())
    }
}
