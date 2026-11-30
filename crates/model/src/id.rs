use std::fmt;

use serde::{Deserialize, Serialize};

/// A card's id: its owner's GitHub login in lower case, or a slug of the
/// name they commit under. It names the card's page (`c/<id>/`) and files,
/// so it is one non-empty path segment.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct CardId(String);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CardIdError {
    #[error("a card id is not empty")]
    Empty,
    #[error("a card id is at most {MAX_LEN} bytes, this one is {0}")]
    TooLong(usize),
    #[error("a card id is in lower case")]
    NotLowercase,
    #[error("a card id is one path segment and cannot contain {0:?}")]
    Forbidden(char),
    #[error("a card id cannot start with a dot")]
    LeadingDot,
}

const MAX_LEN: usize = 100;

impl CardId {
    pub fn new(s: impl Into<String>) -> Result<Self, CardIdError> {
        let s = s.into();
        if s.is_empty() {
            return Err(CardIdError::Empty);
        }
        if s.len() > MAX_LEN {
            return Err(CardIdError::TooLong(s.len()));
        }
        if let Some(c) = s
            .chars()
            .find(|&c| c.is_whitespace() || c.is_control() || "/\\?#%&\"'<>:*|".contains(c))
        {
            return Err(CardIdError::Forbidden(c));
        }
        if s.starts_with('.') {
            return Err(CardIdError::LeadingDot);
        }
        if s.chars().any(|c| c.to_lowercase().ne(std::iter::once(c))) {
            return Err(CardIdError::NotLowercase);
        }
        Ok(Self(s))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for CardId {
    type Error = CardIdError;

    fn try_from(s: String) -> Result<Self, Self::Error> {
        Self::new(s)
    }
}

impl From<CardId> for String {
    fn from(id: CardId) -> Self {
        id.0
    }
}

impl fmt::Display for CardId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<str> for CardId {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_logins_and_slugs() {
        for ok in ["xuanwo", "tison", "a-b-1", "张三", "jose"] {
            assert!(CardId::new(ok).is_ok(), "{ok}");
        }
    }

    #[test]
    fn refuses_what_is_not_one_segment() {
        assert_eq!(CardId::new(""), Err(CardIdError::Empty));
        assert_eq!(CardId::new("a/b"), Err(CardIdError::Forbidden('/')));
        assert_eq!(CardId::new("a b"), Err(CardIdError::Forbidden(' ')));
        assert_eq!(CardId::new(".."), Err(CardIdError::LeadingDot));
        assert_eq!(CardId::new("Xuanwo"), Err(CardIdError::NotLowercase));
        assert_eq!(CardId::new("x".repeat(101)), Err(CardIdError::TooLong(101)));
    }

    #[test]
    fn decoding_goes_through_the_check() {
        let bytes = postcard::to_allocvec("Upper").expect("encodes");
        assert!(postcard::from_bytes::<CardId>(&bytes).is_err());
    }
}
