use bytes::Bytes;
use std::collections::HashMap;

use crate::error::*;
use crate::query_params::QueryPairs;

pub enum UrlComponentValue {
    // TODO: determine if this needs go first
    // - I think so because everthing else can be parsed as string or
    // bytes and not get here.
    QueryPairs(QueryPairs),
    String(String),
    Bytes(Bytes),
    Int(u16),
}

impl UrlComponentValue {
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::QueryPairs(_) => "QueryPairs",
            Self::String(_) => "str",
            Self::Bytes(_) => "bytes",
            Self::Int(_) => "int",
        }
    }
}

impl TryFrom<UrlComponentValue> for String {
    type Error = RqxCoreError;

    fn try_from(value: UrlComponentValue) -> Result<Self, Self::Error> {
        match value {
            UrlComponentValue::String(s) => Ok(s),
            _v => Err(RqxCoreError::InvalidArgument(format!(
                "Component value must be string for string field, but got {}",
                _v.type_name()
            ))),
        }
    }
}

impl TryFrom<UrlComponentValue> for Bytes {
    type Error = RqxCoreError;

    fn try_from(value: UrlComponentValue) -> Result<Self, Self::Error> {
        match value {
            UrlComponentValue::Bytes(b) => Ok(b),
            _v => Err(RqxCoreError::InvalidArgument(format!(
                "Component value must be bytes for bytes field, but got {}",
                _v.type_name()
            ))),
        }
    }
}

impl TryFrom<UrlComponentValue> for u16 {
    type Error = RqxCoreError;

    fn try_from(value: UrlComponentValue) -> Result<Self, Self::Error> {
        match value {
            UrlComponentValue::Int(n) => Ok(n),
            _v => Err(RqxCoreError::InvalidArgument(format!(
                "Component value must be bytes for bytes field, but got {}",
                _v.type_name()
            ))),
        }
    }
}

impl TryFrom<UrlComponentValue> for QueryPairs {
    type Error = RqxCoreError;

    fn try_from(value: UrlComponentValue) -> Result<Self, Self::Error> {
        match value {
            UrlComponentValue::QueryPairs(qp) => Ok(qp),
            _v => Err(RqxCoreError::InvalidArgument(format!(
                "Component value must be bytes for bytes field, but got {}",
                _v.type_name()
            ))),
        }
    }
}

/*

- None: not passed. Keep the base URL's value.
- Some(None): passed as None. Clear it.
- Some(Some(v)): set it to v.

*/

#[derive(Default)]
pub struct UrlComponents {
    // protocol, like https
    pub scheme: Option<Option<String>>,
    pub username: Option<Option<String>>,
    pub password: Option<Option<String>>,
    pub host: Option<Option<String>>,
    pub port: Option<Option<u16>>,
    pub path: Option<Option<String>>,
    pub query: Option<Option<Bytes>>,
    pub fragment: Option<Option<String>>,
    pub params: Option<QueryPairs>,
}

impl UrlComponents {
    fn component_field_str(
        key: &str,
        v: Option<UrlComponentValue>,
    ) -> Result<Option<String>, RqxCoreError> {
        match v {
            None => Ok(None),
            Some(UrlComponentValue::String(s)) => Ok(Some(s)),
            Some(_v) => Err(RqxCoreError::InvalidArgument(format!(
                "Component value must be string for string field ({}), but got {}",
                key,
                _v.type_name()
            ))),
        }
    }

    fn component_field_bytes(
        key: &str,
        v: Option<UrlComponentValue>,
    ) -> Result<Option<Bytes>, RqxCoreError> {
        match v {
            None => Ok(None),
            Some(UrlComponentValue::Bytes(b)) => Ok(Some(b)),
            Some(_v) => Err(RqxCoreError::InvalidURL(format!(
                "Component value must be bytes for bytes field ({}), but got {}",
                key,
                _v.type_name()
            ))),
        }
    }

    fn component_field_u16(
        key: &str,
        v: Option<UrlComponentValue>,
    ) -> Result<Option<u16>, RqxCoreError> {
        match v {
            None => Ok(None),
            Some(UrlComponentValue::Int(n)) => Ok(Some(n)),
            Some(_v) => Err(RqxCoreError::InvalidURL(format!(
                "Component value must be u16 for u16 field ({}), but got {}",
                key,
                _v.type_name()
            ))),
        }
    }

    fn component_field_query_pairs(
        key: &str,
        v: Option<UrlComponentValue>,
    ) -> Result<QueryPairs, RqxCoreError> {
        match v {
            None => Ok(QueryPairs::default()),
            Some(UrlComponentValue::QueryPairs(qp)) => Ok(qp),
            Some(_v) => Err(RqxCoreError::InvalidURL(format!(
                "Component value must be QueryPairs for QueryPairs field ({}), but got {}",
                key,
                _v.type_name()
            ))),
        }
    }
}

impl TryFrom<HashMap<String, Option<UrlComponentValue>>> for UrlComponents {
    type Error = RqxCoreError;

    fn try_from(map: HashMap<String, Option<UrlComponentValue>>) -> Result<Self, Self::Error> {
        let mut components = Self::default();
        for (key, value) in map {
            match key.as_str() {
                "scheme" => components.scheme = Some(Self::component_field_str(&key, value)?),
                "username" => components.username = Some(Self::component_field_str(&key, value)?),
                "password" => components.password = Some(Self::component_field_str(&key, value)?),
                "host" => components.host = Some(Self::component_field_str(&key, value)?),
                "port" => components.port = Some(Self::component_field_u16(&key, value)?),
                "path" => components.path = Some(Self::component_field_str(&key, value)?),
                "query" => components.query = Some(Self::component_field_bytes(&key, value)?),
                "fragment" => components.fragment = Some(Self::component_field_str(&key, value)?),
                "params" => {
                    components.params = Some(Self::component_field_query_pairs(&key, value)?)
                }
                k => {
                    return Err(RqxCoreError::UnknownKeyword(format!(
                        "'{}' is an invalid keyword argument for URL()",
                        k
                    )));
                }
            }
        }
        Ok(components)
    }
}
