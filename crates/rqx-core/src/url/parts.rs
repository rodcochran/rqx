use std::collections::HashMap;

use crate::error::*;
use crate::query_params::QueryPairs;
use crate::url::components::UrlComponentValue;

#[derive(Clone, Default)]
pub struct UrlParts {
    pub scheme: Option<String>,
    pub username: Option<String>,
    pub password: Option<String>,
    pub host: Option<String>,
    pub port: Option<u16>,
    pub path: String,
    pub query: Option<String>,
    pub fragment: Option<String>,
    pub params: Option<QueryPairs>,
}

impl UrlParts {
    pub fn set_scheme(&mut self, scheme: Option<String>) {
        self.scheme = scheme
    }
    pub fn set_username(&mut self, username: Option<String>) {
        self.username = username
    }
    pub fn set_password(&mut self, password: Option<String>) {
        self.password = password
    }
    pub fn set_host(&mut self, host: Option<String>) {
        self.host = host
    }
    pub fn set_port(&mut self, port: Option<u16>) {
        self.port = port
    }
    pub fn set_path(&mut self, path: String) {
        self.path = path
    }
    pub fn set_query(&mut self, query: Option<String>) {
        self.query = query
    }
    pub fn set_fragment(&mut self, fragment: Option<String>) {
        self.fragment = fragment
    }
    pub fn set_params(&mut self, params: QueryPairs) {
        self.params = Some(params)
    }
}

impl TryFrom<HashMap<String, Option<UrlComponentValue>>> for UrlParts {
    type Error = RqxCoreError;

    fn try_from(map: HashMap<String, Option<UrlComponentValue>>) -> Result<Self, Self::Error> {
        let mut components = Self::default();
        for (key, value) in map {
            match key.as_str() {
                "scheme" => components.set_scheme(value.map(String::try_from).transpose()?),
                "username" => components.set_username(value.map(String::try_from).transpose()?),
                "password" => components.set_password(value.map(String::try_from).transpose()?),
                "host" => components.set_host(value.map(String::try_from).transpose()?),
                "port" => components.set_port(value.map(u16::try_from).transpose()?),
                "path" => components.set_path(value.map(String::try_from).unwrap_or_default()?),
                "query" => components.set_query(value.map(String::try_from).transpose()?),
                "fragment" => components.set_fragment(value.map(String::try_from).transpose()?),
                "params" => components.set_params(
                    value
                        .map(QueryPairs::try_from)
                        .transpose()?
                        .unwrap_or(QueryPairs::default()),
                ),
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
