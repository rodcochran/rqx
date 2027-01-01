use bytes::Bytes;
use std::collections::HashMap;

use crate::error::*;
use crate::query_params::QueryParams;

pub enum UrlComponentValue {
    String(String),
    Bytes(Bytes),
    Int(u16),
    QueryParams(QueryParams),
}

impl std::fmt::Display for UrlComponentValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::String(s) => f.write_str(s),
            Self::Bytes(b) => f.write_str(&String::from_utf8_lossy(b)),
            Self::Int(i) => write!(f, "{i}"),
            Self::QueryParams(qp) => write!(f, "{qp}"),
        }
    }
}

impl From<&str> for UrlComponentValue {
    fn from(value: &str) -> Self {
        UrlComponentValue::String(value.to_string())
    }
}

impl UrlComponentValue {
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::String(_) => "str",
            Self::Bytes(_) => "bytes",
            Self::Int(_) => "int",
            Self::QueryParams(_) => "QueryParams",
        }
    }
}
#[derive(Default)]
pub struct UrlComponents {
    pub scheme: Option<String>,
    pub username: Option<String>,
    pub password: Option<String>,
    pub host: Option<String>,
    pub port: Option<Option<u16>>,
    pub path: Option<String>,
    pub query: Option<String>,
    pub fragment: Option<String>,
}

impl UrlComponents {
    pub fn from_hash_map(
        map: HashMap<String, Option<UrlComponentValue>>,
    ) -> Result<Self, RqxCoreError> {
        let mut components = Self::default();
        for (key, value) in &map {
            match key.as_str() {
                "scheme" => components.with_scheme(value),
                "username" => components.with_username(value),
                "password" => components.with_password(value),
                "host" => components.with_host(value),
                "port" => components.with_port(value)?,
                "path" => components.with_path(value),
                "query" => components.with_query(value),
                "fragment" => components.with_fragment(value),
                "params" => components.with_params(value),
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

    // `None` clears the component; `compose` reads an empty string as "not set".
    fn component_field_str(v: &Option<UrlComponentValue>) -> Option<String> {
        match v {
            Some(value) => Some(value.to_string()),
            None => Some(String::new()),
        }
    }

    fn component_field_u16(v: &Option<UrlComponentValue>) -> Result<Option<u16>, RqxCoreError> {
        match v {
            None => Ok(None),
            Some(UrlComponentValue::Int(n)) => Ok(Some(*n)),
            Some(_v) => Err(RqxCoreError::InvalidURL(format!(
                "Component value must be u16 for u16 field, but got {}",
                _v.type_name()
            ))),
        }
    }

    fn with_scheme(&mut self, v: &Option<UrlComponentValue>) {
        self.scheme = Self::component_field_str(v);
    }

    fn with_username(&mut self, v: &Option<UrlComponentValue>) {
        self.username = Self::component_field_str(v);
    }

    fn with_password(&mut self, v: &Option<UrlComponentValue>) {
        self.password = Self::component_field_str(v);
    }

    fn with_host(&mut self, v: &Option<UrlComponentValue>) {
        self.host = Self::component_field_str(v);
    }

    fn with_port(&mut self, v: &Option<UrlComponentValue>) -> Result<(), RqxCoreError> {
        self.port = Some(Self::component_field_u16(v)?);
        Ok(())
    }

    fn with_path(&mut self, v: &Option<UrlComponentValue>) {
        self.path = Self::component_field_str(v);
    }

    fn with_query(&mut self, v: &Option<UrlComponentValue>) {
        self.query = Self::component_field_str(v);
    }

    fn with_fragment(&mut self, v: &Option<UrlComponentValue>) {
        self.fragment = Self::component_field_str(v);
    }

    fn with_params(&mut self, v: &Option<UrlComponentValue>) {
        self.query = Self::component_field_str(v);
    }
}

/*
Core requirements
    - RFC 3986, Uniform Resource Identifier (URI): Generic Syntax. Governs the syntax,
    resolution and comparison of URLs.
        - Section 2: permitted characters and percent-encoding.
        - Section 3: scheme, authority, path, query and fragment components.
        - Section 4.2: relative references.
        - Section 5.2: resolution of a reference against a base URI, including
        dot-segment removal.
        - Section 6: normalization and comparison.
    - RFC 9110, HTTP Semantics.
        - Section 4.2: requirements for the http and https schemes, including default
        ports and the rejection of empty hosts.
        - Section 10.2.2: resolution of the Location header field, including fragment
        inheritance.
    - RFC 9112, HTTP/1.1.
        - Section 3.2: form of the request target, which excludes the fragment and
        userinfo.

Internationalization
    - RFC 3987, Internationalized Resource Identifiers (IRIs). Defines IRI syntax and
    the mapping of IRIs to URIs.
    - RFC 5890 and RFC 5891, Internationalized Domain Names for Applications (IDNA 2008).
    Define the terminology and protocol for internationalized domain names.
    - RFC 3492, Punycode. Defines the ASCII encoding used in internationalized domain
    labels.

Address representation
    - RFC 5952, A Recommendation for IPv6 Address Text Representation. Defines the canonical
    text form of IPv6 addresses.

Related non-RFC standards
    - WHATWG URL Standard. Implemented by the url crate. Differs from RFC 3986 in certain
    cases, including the characters accepted in a query.
    - WHATWG application/x-www-form-urlencoded. Defines the serialization of query parameters,
    including the encoding of a space as +.
    - Unicode Technical Standard #46. Defines the hostname processing applied by the url crate
    in place of strict IDNA 2008.

Implementation policy
    - RFC 3986 defines valid syntax but does not require the correction of invalid input.
    Whether to encode or reject such input is a decision for the implementation.
*/

/*
- Scheme:
    Take the text before the first : if no /, ? or # comes before it, lowercase it,
    and reject it unless it is a letter followed by letters, digits, +, - or ., as
    RFC 3986 §3.1 requires, using only the standard library.
- Username:
    Take the text between // and the last @ in the authority (the WHATWG rule), up to
    the first :, and percent-encode every character that RFC 3986 §3.2.1 doesn't allow
    there, using the percent-encoding crate with our own character set and % check.
- Password:
    Take the text after that first : up to the last @, and percent-encode every character
    that RFC 3986 §3.2.1 doesn't allow there, using the percent-encoding crate with our
    own character set and % check.
- Host:
    Take the text after the last @ (or after // if there is none) up to the port, /, ? or #,
    treating anything in [ ] as one piece as in RFC 3986 §3.2.2, then lowercase it, convert
    Unicode to punycode and validate it by the WHATWG host parsing rules, all done by
    url::Host::parse.
- Port:
    Take the text after the : that follows the host, treat empty as no port as RFC 3986 §3.2.3
    allows, and reject anything that isn't a number from 0 to 65535, the limit set by WHATWG,
    using the standard library.
- Path:
    Take the text after the authority (or after the scheme if there is none) up to the first ?
    or #, and percent-encode every character that RFC 3986 §3.3 doesn't allow there while
    keeping /, using the percent-encoding crate with our own character set and % check.
- Query:
    Take the text after the first ? up to the first #, and percent-encode every character that
    RFC 3986 §3.4 doesn't allow there while keeping ?, &, = and +, using the percent-encoding
    crate with our own character set and % check.
- Fragment:
    Take everything after the first #, and percent-encode every character that RFC 3986 §3.5
    doesn't allow there, using the percent-encoding crate with our own character set and % check.
*/

impl<'a> TryFrom<&'a str> for UrlComponents {
    type Error = RqxCoreError;

    /// Method for parsing a raw Url string into components.
    ///
    /// Invariants:
    /// 1. It must follow standards in RFC.
    /// 2. It must copy each part only once.
    /// 3. It must be queryable from the python side.
    /// 4. It must be sendable through reqwest
    fn try_from(value: &str) -> Result<Self, RqxCoreError> {
        let mut parser = UrlParser::new(value);

        let fragment = parser.split_and_attach_fragment();
        let query = parser.split_and_attach_query();
        let scheme = parser.split_and_attach_scheme();
        let path = parser.split_and_attach_path();
        let (user, password) = parser.split_and_attach_authority_info();
        let (host, port) = parser.split_and_attach_host_and_port()?;

        return Ok(parser.url_components);
    }
}

/// State machine for parsing the url from a string
///
/// We'll need a way to track what's been called to make things idempotent.
pub struct UrlParser<'a> {
    raw_str: &'a str,
    url_components: UrlComponents,
    // For tracking state. Must be called in a specific order.
    fragment_parsed: bool,
    query_parsed: bool,
    scheme_parsed: bool,
    path_parsed: bool,
    authority_parsed: bool,
    host_and_port_parsed: bool,
}

impl<'a> UrlParser<'a> {
    fn new(s: &'a str) -> Self {
        UrlParser {
            raw_str: s,
            url_components: UrlComponents::default(),
            fragment_parsed: false,
            query_parsed: false,
            scheme_parsed: false,
            path_parsed: false,
            authority_parsed: false,
            host_and_port_parsed: false,
        }
    }

    /// Part 1 of state machine.
    /// before function
    ///     "http://bob:pw@x.com:80/a b?q=1#top"
    /// after:
    ///     "http://bob:pw@x.com:80/a b?q=1"
    fn split_and_attach_fragment(&mut self) -> Option<&'a str> {
        if self.fragment_parsed {
            return None;
        }

        match self.raw_str.split_once('#') {
            Some(s) => {
                self.url_components.fragment = Some(s.1.to_owned());
                self.raw_str = s.0;
                self.fragment_parsed = true;
                Some(s.1)
            }
            None => {
                self.fragment_parsed = true;
                None
            }
        }
    }

    /// Part 2 of state machine.
    /// before function
    ///     "http://bob:pw@x.com:80/a b?q=1"
    /// after:
    ///     "http://bob:pw@x.com:80/a b"
    fn split_and_attach_query(&mut self) -> Option<&'a str> {
        if !self.fragment_parsed {
            self.split_and_attach_fragment();
        }

        match self.raw_str.split_once('?') {
            Some(s) => {
                self.url_components
                    .with_query(&Some(UrlComponentValue::from(s.1)));
                self.raw_str = s.0;
                self.query_parsed = true;
                Some(s.1)
            }
            None => {
                self.query_parsed = true;
                None
            }
        }
    }

    /// Part 3 of state machine.
    /// before function
    ///     "http://bob:pw@x.com:80/a b"
    /// after:
    ///     "//bob:pw@x.com:80/a b"
    fn split_and_attach_scheme(&mut self) -> Option<&'a str> {
        if !self.query_parsed {
            self.split_and_attach_query();
        };

        match self.raw_str.split_once(':') {
            // A colon after a slash belongs to the path, not the scheme.
            Some(s) if !s.0.is_empty() && !s.0.contains('/') => {
                self.raw_str = s.1;
                self.url_components
                    .with_scheme(&Some(UrlComponentValue::from(s.0)));
                self.scheme_parsed = true;
                Some(s.1)
            }
            _ => {
                self.scheme_parsed = true;
                None
            }
        }
    }

    /// Part 4 of state machine.
    /// before function
    ///     "//bob:pw@x.com:80/a b"
    /// after:
    ///     "bob:pw@x.com:80"
    fn split_and_attach_path(&mut self) -> Option<&'a str> {
        if !self.scheme_parsed {
            self.split_and_attach_scheme();
        };

        match self.raw_str.strip_prefix("//") {
            Some(r) => {
                let path_start_index = r.find('/').unwrap_or(r.len());
                let (authority, path) = r.split_at(path_start_index);

                self.url_components
                    .with_path(&Some(UrlComponentValue::from(path)));

                self.raw_str = authority;
                self.path_parsed = true;
                Some(path)
            }
            None => {
                let path = self.raw_str;
                self.url_components
                    .with_path(&Some(UrlComponentValue::from(path)));
                self.raw_str = "";
                self.path_parsed = true;
                Some(path)
            }
        }
    }

    /// Part 4 of state machine.
    /// before function
    ///     "bob:pw@x.com:80"
    /// after:
    ///     "x.com:80"
    fn split_and_attach_authority_info(&mut self) -> (Option<&'a str>, Option<&'a str>) {
        if !self.path_parsed {
            self.split_and_attach_path();
        };

        match self.raw_str.rsplit_once('@') {
            Some((userinfo, host_port)) => {
                let (user, password) = match userinfo.split_once(':') {
                    Some((u, p)) => {
                        self.url_components
                            .with_username(&Some(UrlComponentValue::from(u)));
                        self.url_components
                            .with_password(&Some(UrlComponentValue::from(p)));
                        (Some(u), Some(p))
                    }
                    None => {
                        self.url_components
                            .with_username(&Some(UrlComponentValue::from(userinfo)));
                        (Some(userinfo), None)
                    }
                };
                self.raw_str = host_port;
                self.authority_parsed = true;
                (user, password)
            }
            None => {
                self.authority_parsed = true;
                (None, None)
            }
        }
    }

    /// Part 5 of state machine.
    /// before function
    ///     "x.com:80"
    /// after:
    ///     ""
    fn split_and_attach_host_and_port(
        &mut self,
    ) -> Result<(Option<&'a str>, Option<u16>), RqxCoreError> {
        if !self.authority_parsed {
            self.split_and_attach_authority_info();
        };

        if self.raw_str.is_empty() {
            return Ok((None, None));
        };

        let after_ipv6_index = self.raw_str.find(']').map_or(0, |i| i + 1);

        match self.raw_str[after_ipv6_index..].find(':') {
            Some(i) => {
                let colon = after_ipv6_index + i;

                let (raw_host, raw_port) = (&self.raw_str[..colon], &self.raw_str[colon + 1..]);

                let host = if !raw_host.is_empty() {
                    Some(raw_host)
                } else {
                    None
                };

                let port = if !raw_port.is_empty() {
                    let trimmed: String = raw_port.chars().filter(char::is_ascii_digit).collect();
                    let parsed_port = trimmed.parse::<u16>().map_err(|e| {
                        RqxCoreError::InvalidURL(format!(
                            "Could not parse port into valid u16, {}",
                            e
                        ))
                    })?;
                    Some(parsed_port)
                } else {
                    None
                };

                match (host, port) {
                    (Some(h), Some(p)) => {
                        self.url_components
                            .with_host(&Some(UrlComponentValue::from(h)));
                        self.url_components
                            .with_port(&Some(UrlComponentValue::Int(p)))?;
                    }
                    (Some(h), None) => {
                        self.url_components
                            .with_host(&Some(UrlComponentValue::from(h)));
                    }
                    (None, Some(p)) => {
                        self.url_components
                            .with_port(&Some(UrlComponentValue::Int(p)))?;
                    }
                    _ => {}
                }
                self.host_and_port_parsed = true;
                Ok((host, port))
            }
            None => {
                self.url_components
                    .with_host(&Some(UrlComponentValue::from(self.raw_str)));
                self.host_and_port_parsed = true;
                Ok((Some(self.raw_str), None))
            }
        }
    }
}

/*
Idea:
struct EncodeState {
    raw_value: str
    encoded: bool
    encode_method: ?

} */
