use bytes::Bytes;
use http::HeaderValue;
use std::collections::HashMap;

use crate::error::*;

#[derive(Clone)]
pub enum RequestBody {
    Empty,
    Content(Bytes),
    Form(HashMap<String, String>),
    Json(serde_json::Value),
}

impl RequestBody {
    pub fn new(
        content: Option<&[u8]>,
        data: Option<HashMap<String, String>>,
        json: Option<serde_json::Value>,
    ) -> Result<Self, RqxCoreError> {
        match (content, data, json) {
            (None, None, None) => Ok(Self::Empty),
            (Some(content), None, None) => Ok(Self::Content(Bytes::copy_from_slice(content))),
            (None, Some(data), None) => Ok(Self::Form(data)),
            (None, None, Some(json)) => Ok(Self::Json(json)),
            _ => Err(RqxCoreError::InvalidArgument(
                "Only one of content, data, or json may be set".to_string(),
            )),
        }
    }

    pub fn into_reqwest_body(self) -> Result<Option<reqwest::Body>, RqxCoreError> {
        match self {
            RequestBody::Empty => Ok(None),
            RequestBody::Content(c) => Ok(Some(c.into())),
            RequestBody::Form(f) => {
                let body = serde_urlencoded::to_string(f).map_err(|e| {
                    RqxCoreError::InvalidArgument(format!("Could not serialize form body, {}", e))
                })?;
                Ok(Some(body.into()))
            }
            RequestBody::Json(j) => {
                let body = serde_json::to_vec(&j).map_err(|e| {
                    RqxCoreError::InvalidArgument(format!("Could not serialize json body, {}", e))
                })?;
                Ok(Some(body.into()))
            }
        }
    }

    pub fn content_type(&self) -> Option<HeaderValue> {
        match self {
            RequestBody::Form(_) => Some(HeaderValue::from_static(
                "application/x-www-form-urlencoded",
            )),
            RequestBody::Json(_) => Some(HeaderValue::from_static("application/json")),
            _ => None,
        }
    }
}
