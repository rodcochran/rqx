use bytes::Bytes;
use percent_encoding::{
    AsciiSet, CONTROLS, percent_decode_str, percent_encode, utf8_percent_encode,
};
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
    pub port: Option<u16>,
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

    fn component_field_str(v: &Option<UrlComponentValue>) -> Option<String> {
        v.as_ref().map(|value| value.to_string())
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
        self.port = Self::component_field_u16(v)?;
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
        parser.split_and_attach_fragment();
        parser.split_and_attach_query();
        parser.split_and_attach_scheme();
        parser.split_and_attach_path();
        parser.split_and_attach_authority_info();
        parser.split_and_attach_host_and_port()?;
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
    fn split_and_attach_fragment(&mut self) {
        if self.fragment_parsed {
            return;
        }

        match self.raw_str.split_once('#') {
            Some(s) => {
                // self.url_components.fragment = Some(s.1.to_owned());
                self.url_components.fragment = Some(Self::encode_fragment(s.1));
                self.raw_str = s.0;
                self.fragment_parsed = true;
            }
            None => {
                self.fragment_parsed = true;
            }
        }
    }

    fn encode_fragment(raw: &str) -> String {
        const ASCII_CHARACTERS_TO_PERCENT_ENCODE_IN_FRAGMENT: &AsciiSet = &CONTROLS
            .add(b' ')
            .add(b'"')
            .add(b'#')
            .add(b'<')
            .add(b'>')
            .add(b'[')
            .add(b'\\')
            .add(b']')
            .add(b'^')
            .add(b'`')
            .add(b'{')
            .add(b'|')
            .add(b'}');

        let replaced = Self::replace_bare_percents_with_percent_25(raw);
        utf8_percent_encode(&replaced, ASCII_CHARACTERS_TO_PERCENT_ENCODE_IN_FRAGMENT).to_string()
    }

    /// Turns "100%" into "100%25", and leaves "%20" alone.
    /// Method for taking a raw string and replacing raw percent chars
    /// with %25 for encoding, but doesnot replace already-encoded.
    /// Ex:
    /// "100%" becomes "100%25"
    /// "%20" is left unchanged
    fn replace_bare_percents_with_percent_25(raw: &str) -> String {
        let mut replaced = String::new();
        for (i, c) in raw.char_indices() {
            replaced.push(c);
            if c == '%' && !Self::starts_with_percent_and_two_hex_digits(&raw[i..]) {
                replaced.push_str("25");
            }
        }
        replaced
    }

    /// True if the text starts with a `%` and two hex digits, like "%20".
    fn starts_with_percent_and_two_hex_digits(text: &str) -> bool {
        match text.as_bytes() {
            [b'%', first, second, ..] => first.is_ascii_hexdigit() && second.is_ascii_hexdigit(),
            _ => false,
        }
    }

    /// Part 2 of state machine.
    /// before function
    ///     "http://bob:pw@x.com:80/a b?q=1"
    /// after:
    ///     "http://bob:pw@x.com:80/a b"
    fn split_and_attach_query(&mut self) {
        if self.query_parsed {
            return;
        }
        if !self.fragment_parsed {
            self.split_and_attach_fragment();
        }

        match self.raw_str.split_once('?') {
            Some(s) => {
                self.url_components.query = Some(Self::encode_query(s.1));
                self.raw_str = s.0;
                self.query_parsed = true;
            }
            None => {
                self.query_parsed = true;
            }
        }
    }

    fn encode_query(raw: &str) -> String {
        const ASCII_CHARACTERS_TO_PERCENT_ENCODE_IN_QUERY: &AsciiSet = &CONTROLS
            .add(b' ')
            .add(b'"')
            .add(b'#')
            .add(b'\'')
            .add(b'<')
            .add(b'>')
            .add(b'[')
            .add(b'\\')
            .add(b']')
            .add(b'^')
            .add(b'`')
            .add(b'{')
            .add(b'|')
            .add(b'}');

        let replaced = Self::replace_bare_percents_with_percent_25(raw);
        utf8_percent_encode(&replaced, ASCII_CHARACTERS_TO_PERCENT_ENCODE_IN_QUERY).to_string()
    }

    /// Part 3 of state machine.
    /// before function
    ///     "http://bob:pw@x.com:80/a b"
    /// after:
    ///     "//bob:pw@x.com:80/a b"
    fn split_and_attach_scheme(&mut self) -> Result<(), RqxCoreError> {
        if self.scheme_parsed {
            return Ok(());
        }

        if !self.query_parsed {
            self.split_and_attach_query();
        };

        match self.raw_str.split_once(':') {
            // A colon after a slash belongs to the path, not the scheme.
            Some(s) if !s.0.is_empty() && !s.0.contains('/') => {
                self.raw_str = s.1;
                self.url_components.scheme = Some(Self::lowercase_and_validate_scheme(s.0)?);
                self.scheme_parsed = true;
            }
            _ => {
                self.scheme_parsed = true;
            }
        }
        Ok(())
    }

    /// Lowercases the scheme, so "HTTP" becomes "http". Errors if it isn't a valid scheme.
    fn lowercase_and_validate_scheme(raw: &str) -> Result<String, RqxCoreError> {
        let starts_with_a_letter = raw.starts_with(|c: char| c.is_ascii_alphabetic());

        for c in raw.chars() {
            let is_allowed = c.is_ascii_alphanumeric() || c == '+' || c == '-' || c == '.';
            if !is_allowed || !starts_with_a_letter {
                return Err(RqxCoreError::InvalidURL(format!("Invalid scheme: '{raw}'")));
            }
        }
        Ok(raw.to_ascii_lowercase())
    }

    /// Part 4 of state machine.
    /// before function
    ///     "//bob:pw@x.com:80/a b"
    /// after:
    ///     "bob:pw@x.com:80"
    fn split_and_attach_path(&mut self) {
        if self.path_parsed {
            return;
        }

        if !self.scheme_parsed {
            self.split_and_attach_scheme();
        };

        match self.raw_str.strip_prefix("//") {
            Some(r) => {
                let path_start_index = r.find('/').unwrap_or(r.len());
                let (authority, path) = r.split_at(path_start_index);
                self.url_components.path = Some(path.to_owned());
                self.raw_str = authority;
                self.path_parsed = true;
            }
            None => {
                let path = self.raw_str;
                self.url_components.path = Some(path.to_owned());
                self.raw_str = "";
                self.path_parsed = true;
            }
        }
    }

    /// Part 5 of state machine.
    /// before function
    ///     "bob:pw@x.com:80"
    /// after:
    ///     "x.com:80"
    fn split_and_attach_authority_info(&mut self) {
        if self.authority_parsed {
            return;
        }

        if !self.path_parsed {
            self.split_and_attach_path();
        };

        match self.raw_str.rsplit_once('@') {
            Some((userinfo, host_port)) => {
                match userinfo.split_once(':') {
                    Some((u, p)) => {
                        self.url_components.username = Some(u.to_owned());
                        self.url_components.password = Some(p.to_owned());
                    }
                    None => {
                        self.url_components.username = Some(userinfo.to_owned());
                    }
                };
                self.raw_str = host_port;
                self.authority_parsed = true;
            }
            None => {
                self.authority_parsed = true;
            }
        }
    }

    /// Part 6 of state machine.
    /// before function
    ///     "x.com:80"
    /// after:
    ///     ""
    fn split_and_attach_host_and_port(&mut self) -> Result<(), RqxCoreError> {
        if self.host_and_port_parsed {
            return Ok(());
        }

        if !self.authority_parsed {
            self.split_and_attach_authority_info();
        };

        if self.raw_str.is_empty() {
            return Ok(());
        };

        let after_ipv6_index = self.raw_str.find(']').map_or(0, |i| i + 1);

        match self.raw_str[after_ipv6_index..].find(':') {
            Some(i) => {
                let colon = after_ipv6_index + i;
                let (raw_host, raw_port) = (&self.raw_str[..colon], &self.raw_str[colon + 1..]);
                if !raw_host.is_empty() {
                    self.url_components.host = Some(raw_host.to_owned());
                }
                if !raw_port.is_empty() {
                    if !raw_port.chars().all(|c| c.is_ascii_digit()) {
                        return Err(RqxCoreError::InvalidURL(format!(
                            "Invalid port: '{}'",
                            raw_port
                        )));
                    }

                    let parsed_port = raw_port.parse::<u16>().map_err(|e| {
                        RqxCoreError::InvalidURL(format!(
                            "Could not parse port into valid u16, {}",
                            e
                        ))
                    })?;
                    self.url_components.port = Some(parsed_port.to_owned());
                };

                self.host_and_port_parsed = true;
            }
            None => {
                self.url_components.host = Some(self.raw_str.to_owned());
                self.host_and_port_parsed = true;
            }
        }
        Ok(())
    }
}

/*
Idea:
struct EncodeState {
    raw_value: str
    encoded: bool
    encode_method: ?

} */

/// DISCLAIMER: AI-generated test suite
///
/// This kind of behavior should also be tested via propery tests on the python side.
#[cfg(test)]
mod tests {
    use super::*;

    const FULL_URL: &str = "http://bob:pw@x.com:80/a b?q=1#top";

    // Part 1: fragment

    /// before:
    ///     "http://bob:pw@x.com:80/a b?q=1#top"
    /// after:
    ///     "http://bob:pw@x.com:80/a b?q=1"
    #[test]
    fn fragment_is_split_off() {
        let mut parser = UrlParser::new(FULL_URL);
        parser.split_and_attach_fragment();

        assert_eq!(parser.raw_str, "http://bob:pw@x.com:80/a b?q=1");
        assert_eq!(parser.url_components.fragment.as_deref(), Some("top"));
    }

    #[test]
    fn fragment_keeps_later_hashes_and_question_marks() {
        let mut parser = UrlParser::new("/a#b?c#d");
        parser.split_and_attach_fragment();

        assert_eq!(parser.raw_str, "/a");
        assert_eq!(parser.url_components.fragment.as_deref(), Some("b?c#d"));
    }

    #[test]
    fn bare_hash_is_an_empty_fragment() {
        let mut parser = UrlParser::new("/a#");
        parser.split_and_attach_fragment();

        assert_eq!(parser.raw_str, "/a");
        assert_eq!(parser.url_components.fragment.as_deref(), Some(""));
    }

    #[test]
    fn missing_fragment_is_none() {
        let mut parser = UrlParser::new("/a");
        parser.split_and_attach_fragment();

        assert_eq!(parser.raw_str, "/a");
        assert_eq!(parser.url_components.fragment, None);
    }

    // Part 2: query

    /// before:
    ///     "http://bob:pw@x.com:80/a b?q=1"
    /// after:
    ///     "http://bob:pw@x.com:80/a b"
    #[test]
    fn query_is_split_off() {
        let mut parser = UrlParser::new(FULL_URL);
        parser.split_and_attach_query();

        assert_eq!(parser.raw_str, "http://bob:pw@x.com:80/a b");
        assert_eq!(parser.url_components.query.as_deref(), Some("q=1"));
    }

    #[test]
    fn query_keeps_later_question_marks() {
        let mut parser = UrlParser::new("/a?b?c");
        parser.split_and_attach_query();

        assert_eq!(parser.raw_str, "/a");
        assert_eq!(parser.url_components.query.as_deref(), Some("b?c"));
    }

    #[test]
    fn bare_question_mark_is_an_empty_query() {
        let mut parser = UrlParser::new("/a?");
        parser.split_and_attach_query();

        assert_eq!(parser.raw_str, "/a");
        assert_eq!(parser.url_components.query.as_deref(), Some(""));
    }

    #[test]
    fn missing_query_is_none() {
        let mut parser = UrlParser::new("/a");
        parser.split_and_attach_query();

        assert_eq!(parser.raw_str, "/a");
        assert_eq!(parser.url_components.query, None);
    }

    // Part 3: scheme

    /// before:
    ///     "http://bob:pw@x.com:80/a b"
    /// after:
    ///     "//bob:pw@x.com:80/a b"
    #[test]
    fn scheme_is_split_off() {
        let mut parser = UrlParser::new(FULL_URL);
        parser.split_and_attach_scheme();

        assert_eq!(parser.raw_str, "//bob:pw@x.com:80/a b");
        assert_eq!(parser.url_components.scheme.as_deref(), Some("http"));
    }

    #[test]
    fn scheme_without_slashes_is_split_off() {
        let mut parser = UrlParser::new("mailto:bob@x.com");
        parser.split_and_attach_scheme();

        assert_eq!(parser.raw_str, "bob@x.com");
        assert_eq!(parser.url_components.scheme.as_deref(), Some("mailto"));
    }

    #[test]
    fn colon_after_a_slash_is_not_a_scheme() {
        let mut parser = UrlParser::new("/users:batch");
        parser.split_and_attach_scheme();

        assert_eq!(parser.raw_str, "/users:batch");
        assert_eq!(parser.url_components.scheme, None);
    }

    #[test]
    fn colon_in_the_query_is_not_a_scheme() {
        let mut parser = UrlParser::new("users?at=10:30");
        parser.split_and_attach_scheme();

        assert_eq!(parser.raw_str, "users");
        assert_eq!(parser.url_components.scheme, None);
    }

    // Part 4: path

    /// before:
    ///     "//bob:pw@x.com:80/a b"
    /// after:
    ///     "bob:pw@x.com:80"
    #[test]
    fn path_is_split_off() {
        let mut parser = UrlParser::new(FULL_URL);
        parser.split_and_attach_path();

        assert_eq!(parser.raw_str, "bob:pw@x.com:80");
        assert_eq!(parser.url_components.path.as_deref(), Some("/a b"));
    }

    #[test]
    fn path_is_empty_when_the_url_ends_at_the_host() {
        let mut parser = UrlParser::new("http://x.com");
        parser.split_and_attach_path();

        assert_eq!(parser.raw_str, "x.com");
        assert_eq!(parser.url_components.path.as_deref(), Some(""));
    }

    #[test]
    fn path_without_a_host_leaves_nothing_behind() {
        let mut parser = UrlParser::new("/users");
        parser.split_and_attach_path();

        assert_eq!(parser.raw_str, "");
        assert_eq!(parser.url_components.path.as_deref(), Some("/users"));
    }

    #[test]
    fn path_keeps_a_full_url_inside_it() {
        let mut parser = UrlParser::new("/http://other.example/x");
        parser.split_and_attach_path();

        assert_eq!(parser.raw_str, "");
        assert_eq!(
            parser.url_components.path.as_deref(),
            Some("/http://other.example/x")
        );
    }

    // Part 5: username and password

    /// before:
    ///     "bob:pw@x.com:80"
    /// after:
    ///     "x.com:80"
    #[test]
    fn username_and_password_are_split_off() {
        let mut parser = UrlParser::new(FULL_URL);
        parser.split_and_attach_authority_info();

        assert_eq!(parser.raw_str, "x.com:80");
        assert_eq!(parser.url_components.username.as_deref(), Some("bob"));
        assert_eq!(parser.url_components.password.as_deref(), Some("pw"));
    }

    #[test]
    fn username_without_a_password_is_split_off() {
        let mut parser = UrlParser::new("http://bob@x.com");
        parser.split_and_attach_authority_info();

        assert_eq!(parser.raw_str, "x.com");
        assert_eq!(parser.url_components.username.as_deref(), Some("bob"));
        assert_eq!(parser.url_components.password, None);
    }

    #[test]
    fn password_keeps_at_signs_and_colons() {
        let mut parser = UrlParser::new("http://bob:p@s:s@x.com");
        parser.split_and_attach_authority_info();

        assert_eq!(parser.raw_str, "x.com");
        assert_eq!(parser.url_components.username.as_deref(), Some("bob"));
        assert_eq!(parser.url_components.password.as_deref(), Some("p@s:s"));
    }

    #[test]
    fn at_sign_in_the_path_is_not_a_username() {
        let mut parser = UrlParser::new("http://x.com/@bob");
        parser.split_and_attach_authority_info();

        assert_eq!(parser.raw_str, "x.com");
        assert_eq!(parser.url_components.username, None);
        assert_eq!(parser.url_components.password, None);
    }

    // Part 6: host and port

    /// before:
    ///     "x.com:80"
    /// after:
    ///     host "x.com", port 80
    #[test]
    fn host_and_port_are_split() {
        let mut parser = UrlParser::new(FULL_URL);
        parser.split_and_attach_host_and_port().unwrap();

        assert_eq!(parser.url_components.host.as_deref(), Some("x.com"));
        assert_eq!(parser.url_components.port, Some(80));
    }

    #[test]
    fn host_without_a_port_is_attached() {
        let mut parser = UrlParser::new("http://x.com/a");
        parser.split_and_attach_host_and_port().unwrap();

        assert_eq!(parser.url_components.host.as_deref(), Some("x.com"));
        assert_eq!(parser.url_components.port, None);
    }

    #[test]
    fn empty_port_is_none() {
        let mut parser = UrlParser::new("http://x.com:/a");
        parser.split_and_attach_host_and_port().unwrap();

        assert_eq!(parser.url_components.host.as_deref(), Some("x.com"));
        assert_eq!(parser.url_components.port, None);
    }

    #[test]
    fn ipv6_host_with_a_port_is_split() {
        let mut parser = UrlParser::new("http://[::1]:8000/a");
        parser.split_and_attach_host_and_port().unwrap();

        assert_eq!(parser.url_components.host.as_deref(), Some("[::1]"));
        assert_eq!(parser.url_components.port, Some(8000));
    }

    #[test]
    fn ipv6_host_without_a_port_is_attached() {
        let mut parser = UrlParser::new("http://[::1]/a");
        parser.split_and_attach_host_and_port().unwrap();

        assert_eq!(parser.url_components.host.as_deref(), Some("[::1]"));
        assert_eq!(parser.url_components.port, None);
    }

    #[test]
    fn path_is_not_read_as_a_host() {
        let mut parser = UrlParser::new("/users");
        parser.split_and_attach_host_and_port().unwrap();

        assert_eq!(parser.url_components.host, None);
        assert_eq!(parser.url_components.port, None);
    }

    #[test]
    fn invalid_ports_are_rejected() {
        for url in [
            "http://x.com:abc/",
            "http://x.com:80abc/",
            "http://x.com:+80/",
            "http://x.com:65536/",
        ] {
            let mut parser = UrlParser::new(url);
            let result = parser.split_and_attach_host_and_port();

            assert!(matches!(result, Err(RqxCoreError::InvalidURL(_))), "{url}");
        }
    }

    // Repeating a step

    #[test]
    fn repeating_every_step_changes_nothing() {
        let mut parser = UrlParser::new(FULL_URL);
        for _ in 0..2 {
            parser.split_and_attach_fragment();
            parser.split_and_attach_query();
            parser.split_and_attach_scheme();
            parser.split_and_attach_path();
            parser.split_and_attach_authority_info();
            parser.split_and_attach_host_and_port().unwrap();
        }

        assert_eq!(parser.url_components.scheme.as_deref(), Some("http"));
        assert_eq!(parser.url_components.username.as_deref(), Some("bob"));
        assert_eq!(parser.url_components.password.as_deref(), Some("pw"));
        assert_eq!(parser.url_components.host.as_deref(), Some("x.com"));
        assert_eq!(parser.url_components.port, Some(80));
        assert_eq!(parser.url_components.path.as_deref(), Some("/a b"));
        assert_eq!(parser.url_components.query.as_deref(), Some("q=1"));
        assert_eq!(parser.url_components.fragment.as_deref(), Some("top"));
    }

    // All steps together

    #[test]
    fn full_url_fills_every_component() {
        let components = UrlComponents::try_from(FULL_URL).unwrap();

        assert_eq!(components.scheme.as_deref(), Some("http"));
        assert_eq!(components.username.as_deref(), Some("bob"));
        assert_eq!(components.password.as_deref(), Some("pw"));
        assert_eq!(components.host.as_deref(), Some("x.com"));
        assert_eq!(components.port, Some(80));
        assert_eq!(components.path.as_deref(), Some("/a b"));
        assert_eq!(components.query.as_deref(), Some("q=1"));
        assert_eq!(components.fragment.as_deref(), Some("top"));
    }

    #[test]
    fn empty_string_has_only_an_empty_path() {
        let components = UrlComponents::try_from("").unwrap();

        assert_eq!(components.scheme, None);
        assert_eq!(components.username, None);
        assert_eq!(components.password, None);
        assert_eq!(components.host, None);
        assert_eq!(components.port, None);
        assert_eq!(components.path.as_deref(), Some(""));
        assert_eq!(components.query, None);
        assert_eq!(components.fragment, None);
    }

    #[test]
    fn characters_are_kept_as_written() {
        let components = UrlComponents::try_from("/a b|c%20?q=x|y[]#é 1").unwrap();

        assert_eq!(components.path.as_deref(), Some("/a b|c%20"));
        assert_eq!(components.query.as_deref(), Some("q=x|y[]"));
        assert_eq!(components.fragment.as_deref(), Some("é 1"));
    }
}
