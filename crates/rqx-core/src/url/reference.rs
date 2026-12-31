use std::fmt;
use std::hash::{Hash, Hasher};

use iri_string::{
    build::Builder,
    format::ToDedicatedString,
    types::{UriAbsoluteStr, UriReferenceStr, UriReferenceString},
};
use url::Url;

use crate::error::*;
use crate::query_params::{QueryParams, ScalarValue};
use crate::url::components::UrlComponents;

#[derive(Clone)]
pub struct UrlRef(UriReferenceString);

impl UrlRef {
    pub fn new(s: &str) -> Result<Self, RqxCoreError> {
        let normalized = match Url::parse(s) {
            Ok(u) => u.to_string(),
            Err(url::ParseError::RelativeUrlWithoutBase) => s.to_owned(),
            Err(e) => return Err(RqxCoreError::InvalidURL(e.to_string())),
        };
        Ok(Self(UriReferenceStr::new(&normalized)?.to_owned()))
    }

    /// Method for taking the current url and converting to a reqwest-compatible URL
    pub fn to_url(&self) -> Result<Url, RqxCoreError> {
        match Url::parse(self.as_str()) {
            Ok(url) if url.has_host() => Ok(url),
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
    /// 3. self is relative and other is aboslute: resolve self against other.
    /// 4. self and other are both relative:
    ///    - resolve self against a dummy absolute uri (intermediate)
    ///    - resolve other against the intermediate
    pub fn join(&self, other: &Self) -> Result<Self, RqxCoreError> {
        // TODO: determine how we can avoid cloning?
        // Is it fine to have this function consume both self and other?
        let self_as_iri = self.0.as_slice().to_iri();
        let other_as_iri = other.0.as_slice().to_iri();
        match (&self_as_iri, &other_as_iri) {
            // When both url references are absolute, we simply return the second ("other").
            (Ok(_), Ok(_)) => Ok(other.clone()),
            // Common case, where we have the base as absolute and the other as relative,
            // simply resolve to "join" them.
            (Ok(self_abs), Err(other_rel)) => {
                let ref_str = other_rel
                    .resolve_against(self_abs.to_absolute())
                    .to_dedicated_string();
                Ok(Self(ref_str.into()))
            }
            (Err(self_rel), Ok(other_abs)) => {
                let ref_str = self_rel
                    .resolve_against(other_abs.to_absolute())
                    .to_dedicated_string();
                Ok(Self(ref_str.into()))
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
        self.0.as_slice().to_iri().is_ok()
    }

    pub fn scheme(&self) -> Option<&str> {
        self.0.scheme_str()
    }

    fn as_str(&self) -> &str {
        self.0.as_str()
    }

    pub fn username(&self) -> &str {
        match self.userinfo() {
            Some(ui) => ui.split_once(':').map(|t| t.0).unwrap_or_default(),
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
        match self.0.authority_components() {
            Some(ac) => ac.userinfo(),
            None => None,
        }
    }

    pub fn host(&self) -> &str {
        match self.0.authority_components() {
            Some(ac) => ac.host(),
            None => "",
        }
    }

    pub fn port(&self) -> Option<u16> {
        match self.0.authority_components() {
            Some(ac) => ac.port().and_then(|p| p.parse().ok()),
            None => None,
        }
    }

    pub fn raw_path(&self) -> String {
        let mut raw = self.path().to_owned();
        if let Some(q) = self.query() {
            if !q.is_empty() {
                raw.push('?');
                raw.push_str(q);
            }
        }
        raw
    }

    pub fn path(&self) -> &str {
        self.0.path_str()
    }

    pub fn query(&self) -> Option<&str> {
        self.0.query_str()
    }

    pub fn params(&self) -> QueryParams {
        QueryParams::from_query_str(self.query().unwrap_or_default())
    }

    pub fn fragment(&self) -> Option<&str> {
        self.0.fragment_str()
    }

    pub fn masked(&self) -> String {
        self.0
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
            None => query_params = query_params.merge(&QueryParams::default()),
        }
        self.copy_with_params(query_params)
    }

    fn copy_with_params(&self, query_params: QueryParams) -> Result<Self, RqxCoreError> {
        let mut builder = Builder::from(self.0.as_slice());
        let query_params_string = query_params.to_string();
        builder.query(&query_params_string);
        let built = builder.build::<UriReferenceStr>()?.to_string();
        Ok(Self::new(&built)?)
    }

    pub fn copy_with(&self, url_components: UrlComponents) -> Result<Self, RqxCoreError> {
        let userinfo = &url_components.userinfo();
        let UrlComponents {
            scheme,
            host,
            port,
            path,
            query,
            fragment,
            ..
        } = url_components;

        let port_to_set = port.map(|p| p.unwrap_or_default());
        let port_value = port_to_set.map(|p| p.to_string()).unwrap_or_default();

        let mut builder = Builder::from(self.0.as_slice());

        if let Some(s) = &scheme {
            builder.scheme(s);
        };

        if let Some(u) = userinfo {
            builder.userinfo(u);
        };

        if let Some(h) = &host {
            builder.host(&h);
        };

        if port.is_some() {
            if port_to_set.is_some() {
                builder.port(&port_value);
            } else {
                builder.unset_port()
            }
        };

        if let Some(p) = &path {
            builder.path(p);
        }

        if let Some(q) = &query {
            builder.query(q);
        };

        if let Some(f) = &fragment {
            builder.fragment(f);
        };
        let built = builder.build::<UriReferenceStr>()?;
        Ok(Self::new(&built.to_string())?)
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
    fn try_from(value: &url::Url) -> Result<Self, Self::Error> {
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
        if url.0.path_str().ends_with('/') {
            return Ok(Self(url));
        }

        // Create the new url with a slash and return that.
        let url_with_slash = format!("{}/", url.0.path_str());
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
    pub fn merge(&self, relative_reference: Option<&UrlRef>) -> Result<url::Url, RqxCoreError> {
        // This error could come from a variety of things as a base url must be url::Url
        // parseable.
        //
        // 1. using a relative url as the base: Url::parse() will raise.
        // 2. invalid base url
        let base_url = self.0.to_url()?;

        match relative_reference {
            // Here we can rely on the Url::join() method to parse things out correctly.
            // This includes full replacement of absolute url being joined onto the base url.
            Some(rr) => base_url.join(rr.as_str()).map_err(|e| {
                RqxCoreError::InvalidURL(format!(
                    "Could not join relative reference to the provided base url, {}",
                    e
                ))
            }),
            None => Ok(base_url),
        }
    }

    pub fn as_url_ref(&self) -> &UrlRef {
        &self.0
    }
}
