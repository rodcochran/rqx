use std::fmt;
use std::hash::{Hash, Hasher};

use iri_string::{
    build::Builder,
    format::ToDedicatedString,
    types::{IriReferenceStr, UriAbsoluteStr, UriReferenceStr, UriReferenceString},
};
use percent_encoding::{AsciiSet, percent_decode_str, utf8_percent_encode};
use url::Url;

use crate::error::*;
use crate::query_params::{QueryParams, ScalarValue};
use crate::url::components::UrlComponents;

/// Characters that show up in QueryParams
const QUERY_CHARS: AsciiSet = AsciiSet::EMPTY
    .add(b'[')
    .add(b']')
    .add(b'{')
    .add(b'}')
    .add(b'|');

// #[derive(Clone)]
// pub struct UrlRef(UriReferenceString);

#[derive(Clone)]
pub struct UrlRef {
    inner: UriReferenceString,
    cached_url: Option<Url>,
}

impl UrlRef {
    pub fn new(s: &str) -> Result<Self, RqxCoreError> {
        let str_with_encoded_query = match s.split_once('?') {
            Some((before, query)) => {
                format!("{before}?{}", utf8_percent_encode(query, &QUERY_CHARS))
            }
            None => s.to_owned(),
        };

        match Url::parse(&str_with_encoded_query) {
            Ok(url) => Ok(Self {
                inner: UriReferenceStr::new(url.as_str())?.to_owned(),
                cached_url: Some(url),
            }),
            Err(url::ParseError::RelativeUrlWithoutBase) => Ok(Self {
                inner: IriReferenceStr::new(&str_with_encoded_query)?
                    .encode_to_uri()
                    .to_dedicated_string(),
                cached_url: None,
            }),
            Err(e) => Err(RqxCoreError::InvalidURL(e.to_string())),
        }
    }

    /// Method for taking the current url and converting to a reqwest-compatible URL
    pub fn to_url(&self) -> Result<Url, RqxCoreError> {
        if let Some(u) = &self.cached_url {
            if u.has_authority() {
                return Ok(u.clone());
            }
        }

        match Url::parse(self.as_str()) {
            Ok(url) if url.has_authority() => Ok(url),
            Ok(_) | Err(url::ParseError::RelativeUrlWithoutBase) => {
                Err(RqxCoreError::UnsupportedProtocol(
                    "Request URL is missing an 'http://' or 'https://' protocol.".to_string(),
                ))
            }
            Err(e) => Err(RqxCoreError::InvalidURL(e.to_string())),
        }
    }

    /// Method for joining 2 UrlRefs.
    ///
    /// Strategy:
    /// 1. self and other are both absolute: use other outright
    /// 2. self is absolute and other is relative: resolve other against self.
    /// 3. other is aboslute: return other
    /// 4. self and other are both relative:
    ///    - resolve self against a dummy absolute uri (intermediate)
    ///    - resolve other against the intermediate
    ///
    /// TODO: determine how we can avoid cloning?
    /// Is it fine to have this function consume both self and other?
    pub fn join(&self, other: &Self) -> Result<Self, RqxCoreError> {
        if other.as_str().is_empty() {
            return Ok(self.clone());
        }

        let self_as_iri = self.inner.as_slice().to_iri();
        let other_as_iri = other.inner.as_slice().to_iri();
        match (&self_as_iri, &other_as_iri) {
            // When other url reference is absolute, we simply return the second ("other").
            (_, Ok(_)) => Ok(other.clone()),
            // Common case, where we have the base as absolute and the other as relative,
            // simply resolve to "join" them.
            (Ok(self_abs), Err(other_rel)) => {
                let joined = other_rel
                    .resolve_against(self_abs.to_absolute())
                    .to_string();
                Self::new(&joined)
            }
            (Err(self_rel), Err(other_rel)) => {
                let dummy = UriAbsoluteStr::new("dummy:/")?;

                // Resolve self against the dummy.
                let self_resolved_uri = self_rel.resolve_against(dummy).to_dedicated_string();
                let base = self_resolved_uri.to_absolute();

                // Resolve other against that.
                let other_resolved = other_rel.resolve_against(base);
                let joined_uri_string = other_resolved.to_string();

                // Strip the dummy, including its slash if neither input was rooted.
                let self_resolves_from_root = self.as_str().starts_with('/');
                let other_resolves_from_root = other.as_str().starts_with('/');
                let resolves_from_root = self_resolves_from_root || other_resolves_from_root;
                let dummy_prefix = if resolves_from_root {
                    "dummy:"
                } else {
                    "dummy:/"
                };
                let new_relative_str =
                    joined_uri_string
                        .strip_prefix(dummy_prefix)
                        .ok_or_else(|| {
                            RqxCoreError::InvalidURL(format!(
                                "Could not strip dummy base from {}",
                                joined_uri_string
                            ))
                        })?;
                Self::new(new_relative_str)
            }
        }
    }

    pub fn is_absolute_url(&self) -> bool {
        self.inner.as_slice().to_iri().is_ok()
    }

    pub fn scheme(&self) -> Option<&str> {
        self.inner.scheme_str()
    }

    fn as_str(&self) -> &str {
        self.inner.as_str()
    }

    pub fn username(&self) -> &str {
        match self.userinfo() {
            Some(ui) => ui.split_once(':').map(|t| t.0).unwrap_or(ui),
            None => "",
        }
    }

    pub fn password(&self) -> &str {
        match self.userinfo() {
            Some(ui) => ui.split_once(':').map(|t| t.1).unwrap_or_default(),
            None => "",
        }
    }

    fn userinfo(&self) -> Option<&str> {
        match self.inner.authority_components() {
            Some(ac) => ac.userinfo(),
            None => None,
        }
    }

    pub fn host(&self) -> &str {
        match self.inner.authority_components() {
            Some(ac) => ac.host(),
            None => "",
        }
    }

    pub fn host_without_brackets(&self) -> &str {
        self.host().trim_matches(['[', ']'])
    }

    pub fn port(&self) -> Option<u16> {
        match self.inner.authority_components() {
            Some(ac) => ac.port().and_then(|p| p.parse().ok()),
            None => None,
        }
    }

    pub fn raw_path(&self) -> String {
        let mut raw = self.inner.path_str().to_owned();
        if let Some(q) = self.query() {
            if !q.is_empty() {
                raw.push('?');
                raw.push_str(q);
            }
        }
        raw
    }

    pub fn path(&self) -> String {
        let path_str = self.inner.path_str();
        let decoded = percent_decode_str(path_str)
            .decode_utf8_lossy()
            .into_owned();
        decoded
    }

    pub fn query(&self) -> Option<&str> {
        self.inner.query_str()
    }

    pub fn params(&self) -> QueryParams {
        QueryParams::from_query_str(self.query().unwrap_or_default())
    }

    pub fn fragment(&self) -> Option<&str> {
        self.inner.fragment_str()
    }

    pub fn masked(&self) -> String {
        self.inner
            .mask_password()
            .replace_password("[secure]")
            .to_string()
    }

    pub fn copy_set_param(
        &self,
        key: &str,
        value: Option<ScalarValue>,
    ) -> Result<Self, RqxCoreError> {
        let mut query_params = self.params();
        query_params = query_params.set(key, value.map(|v| v.to_string()).unwrap_or_default());
        self.copy_with_params(query_params)
    }

    pub fn copy_add_param(
        &self,
        key: &str,
        value: Option<ScalarValue>,
    ) -> Result<Self, RqxCoreError> {
        let mut query_params = self.params();
        query_params = query_params.add(key, value.map(|v| v.to_string()).unwrap_or_default());
        self.copy_with_params(query_params)
    }

    pub fn copy_remove_param(&self, key: &str) -> Result<Self, RqxCoreError> {
        let mut query_params = self.params();
        query_params = query_params.remove(key);
        self.copy_with_params(query_params)
    }

    pub fn copy_merge_params(&self, params: Option<QueryParams>) -> Result<Self, RqxCoreError> {
        let mut query_params = self.params();
        match params {
            Some(p) => {
                query_params = query_params.merge(&p);
            }
            None => return Ok(self.clone()),
        }
        self.copy_with_params(query_params)
    }

    fn copy_with_params(&self, query_params: QueryParams) -> Result<Self, RqxCoreError> {
        self.copy_with(UrlComponents {
            query: Some(query_params.to_string()),
            ..Default::default()
        })
    }

    pub fn copy_with(&self, to_add: UrlComponents) -> Result<Self, RqxCoreError> {
        Self::from_components(UrlComponents {
            scheme: to_add.scheme.or_else(|| self.scheme().map(str::to_owned)),
            username: to_add.username.or_else(|| Some(self.username().to_owned())),
            password: to_add.password.or_else(|| Some(self.password().to_owned())),
            host: to_add.host.or_else(|| {
                self.inner
                    .authority_components()
                    .map(|a| a.host().to_owned())
            }),
            port: to_add.port.or_else(|| Some(self.port())),
            path: to_add
                .path
                .or_else(|| Some(self.inner.path_str().to_owned())),
            query: to_add.query.or_else(|| self.query().map(str::to_owned)),
            fragment: to_add
                .fragment
                .or_else(|| self.fragment().map(str::to_owned)),
        })
    }

    // pub fn copy_with(&self, url_components: UrlComponents) -> Result<Self, RqxCoreError> {
    //     let UrlComponents {
    //         scheme,
    //         username,
    //         password,
    //         host,
    //         port,
    //         path,
    //         query,
    //         fragment,
    //         ..
    //     } = url_components;

    //     let mut builder = Builder::from(self.inner.as_slice());

    //     if let Some(s) = &scheme {
    //         builder.scheme(s);
    //     };

    //     match (&username, &password) {
    //         (Some(u), Some(p)) => builder.userinfo((u.as_str(), p.as_str())),
    //         (Some(u), None) => builder.userinfo((u.as_str(), self.password())),
    //         (None, Some(p)) => builder.userinfo((self.username(), p.as_str())),
    //         (None, None) => {}
    //     }

    //     if let Some(h) = &host {
    //         builder.host(&h);
    //     };

    //     let port_value = port.flatten().map(|p| p.to_string());
    //     if port.is_some() {
    //         match &port_value {
    //             Some(p) => {
    //                 builder.port(p);
    //             }
    //             None => {
    //                 builder.unset_port();
    //             }
    //         }
    //     }

    //     if let Some(p) = &path {
    //         builder.path(p);
    //     }

    //     if let Some(q) = &query {
    //         if q.is_empty() {
    //             builder.unset_query();
    //         } else {
    //             builder.query(q);
    //         }
    //     };

    //     if let Some(f) = &fragment {
    //         if f.is_empty() {
    //             builder.unset_fragment();
    //         } else {
    //             builder.fragment(f);
    //         }
    //     };
    //     let built = builder.build::<IriReferenceStr>()?;
    //     Ok(Self::new(&built.to_string())?)
    // }

    /// Build a URL from its parts. Empty login, query and fragment parts are left out.
    pub fn from_components(components: UrlComponents) -> Result<Self, RqxCoreError> {
        let UrlComponents {
            scheme,
            username,
            password,
            host,
            port,
            path,
            query,
            fragment,
        } = components;
        let username = username.unwrap_or_default();
        let password = password.filter(|p| !p.is_empty());

        let mut builder = Builder::new();
        if let Some(s) = &scheme {
            builder.scheme(s);
        }
        if !username.is_empty() || password.is_some() {
            builder.userinfo((username.as_str(), password.as_deref()));
        }
        if let Some(h) = &host {
            builder.host(h);
        }
        if let Some(p) = port.flatten() {
            builder.port(p);
        }
        if let Some(p) = &path {
            builder.path(p);
        }
        if let Some(q) = query.as_deref().filter(|q| !q.is_empty()) {
            builder.query(q);
        }
        if let Some(f) = fragment.as_deref().filter(|f| !f.is_empty()) {
            builder.fragment(f);
        }
        Self::new(&builder.build::<IriReferenceStr>()?.to_string())
    }
}

impl fmt::Display for UrlRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Eq for UrlRef {}

impl PartialEq for UrlRef {
    fn eq(&self, other: &Self) -> bool {
        self.to_string() == other.to_string()
    }
}

impl Hash for UrlRef {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.to_string().hash(state);
    }
}

impl TryFrom<&url::Url> for UrlRef {
    type Error = RqxCoreError;

    /// Method for getting us from a reqwest Url to the UrlRef::Absolute type.
    ///
    /// This should essentially never fail because reqwest returns valid urls.
    /// Will require property testing as unit tests would like not catch errors.
    fn try_from(value: &Url) -> Result<Self, Self::Error> {
        Self::new(value.as_str())
    }
}

#[derive(Clone)]
pub struct BaseUrl(UrlRef);

impl BaseUrl {
    pub fn new(url: UrlRef) -> Result<Self, RqxCoreError> {
        // First check, base URLs must be absolute.
        if !url.is_absolute_url() {
            return Err(RqxCoreError::InvalidURL(format!(
                "Base URL must be absolute, but got relative: {}",
                url.as_str()
            )));
        }
        // If the base url already ends with a slash, then we can return it.
        if url.inner.path_str().ends_with('/') {
            return Ok(Self(url));
        }

        // Create the new url with a slash and return that.
        let url_with_slash = format!("{}/", url.inner.path_str());
        let url_ref_with_slash = url.copy_with(UrlComponents {
            path: Some(url_with_slash),
            ..Default::default()
        })?;
        Ok(Self(url_ref_with_slash))
    }

    /// Method for merging UrlRefs and converting from the IRI Uri string to a
    /// reqwest-compatible Url.
    ///
    /// Keeping things simple, we'll follow this logic path:
    /// 1. If base is absolute and relative reference is absolute, the relative
    /// reference fully replaces.
    /// 2. If base is absolute and relative reference is relative, join them.
    /// 3. If base is relative, always err.
    pub fn merge(&self, url: &UrlRef) -> Result<Url, RqxCoreError> {
        if url.is_absolute_url() {
            return url.to_url();
        }
        // Since url is a valid UrlRef, and we've already confirmed above that its not
        // absolute, it is guaranteed to be relative.
        let relative = UrlRef::new(&format!("./{}", url.raw_path().trim_start_matches('/')))?;
        self.0.join(&relative)?.to_url()
    }

    pub fn as_url_ref(&self) -> &UrlRef {
        &self.0
    }
}
