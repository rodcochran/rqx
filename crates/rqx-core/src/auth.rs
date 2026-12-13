use base64::prelude::*;
use percent_encoding::percent_decode_str;
use reqwest::Url;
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

    pub fn take_from_url(url: &mut Url) -> Result<Option<Self>, RqxCoreError> {
        if url.username().is_empty() && url.password().is_none() {
            return Ok(None);
        }

        let decode = |part: &str| percent_decode_str(part).decode_utf8_lossy().into_owned();
        let username = decode(url.username());
        let password = url.password().map(decode).unwrap_or_default();

        url.set_username("").map_err(|_| {
            RqxCoreError::InvalidArgument("Could not remove the username from the URL".to_string())
        })?;
        url.set_password(None).map_err(|_| {
            RqxCoreError::InvalidArgument("Could not remove the password from the URL".to_string())
        })?;

        Ok(Some(Self::Basic { username, password }))
    }
}
