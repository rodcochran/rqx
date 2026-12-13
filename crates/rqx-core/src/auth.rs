use base64::prelude::BASE64_STANDARD;
use base64::write::EncoderWriter;
use std::fmt;
use std::io::Write;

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
}

/// Vendored from reqwest util
pub fn basic_auth<U, P>(username: U, password: Option<P>) -> HeaderValue
where
    U: fmt::Display,
    P: fmt::Display,
{
    let mut buf = b"Basic ".to_vec();
    {
        let mut encoder = EncoderWriter::new(&mut buf, &BASE64_STANDARD);
        let _ = write!(encoder, "{username}:");
        if let Some(password) = password {
            let _ = write!(encoder, "{password}");
        }
    }
    let mut header = HeaderValue::from_maybe_shared(bytes::Bytes::from(buf))
        .expect("base64 is always valid HeaderValue");
    header.set_sensitive(true);
    header
}
