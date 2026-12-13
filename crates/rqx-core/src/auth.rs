use base64::prelude::*;

use reqwest::header::HeaderValue;

use crate::error::RqxCoreError;

#[derive(Clone, Default)]
pub enum Auth {
    #[default]
    None,
    Basic {
        username: String,
        password: String,
    },
    Bearer(String),
}

impl Auth {
    pub fn new(
        basic: Option<(String, String)>,
        bearer: Option<String>,
    ) -> Result<Self, RqxCoreError> {
        match (basic, bearer) {
            (None, None) => Ok(Self::None),
            (Some((username, password)), None) => Ok(Self::Basic { username, password }),
            (None, Some(token)) => Ok(Self::Bearer(token)),
            (Some(_), Some(_)) => Err(RqxCoreError::InvalidArgument(
                "Cannot specify both basic auth and a bearer token.".to_string(),
            )),
        }
    }

    pub fn header_value(&self) -> Result<Option<HeaderValue>, RqxCoreError> {
        match self {
            Auth::Basic { username, password } => {
                let encoded = BASE64_STANDARD.encode(format!("{username}:{password}"));
                let mut value = HeaderValue::try_from(format!("Basic {encoded}"))?;
                value.set_sensitive(true);
                Ok(Some(value))
            }
            Auth::Bearer(token) => {
                let mut bearer_token = HeaderValue::from_str(&format!("Bearer {token}"))?;
                bearer_token.set_sensitive(true);
                Ok(Some(bearer_token))
            }
            Auth::None => Ok(None),
        }
    }
}
