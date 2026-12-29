use std::fmt;
use std::hash::{Hash, Hasher};

use iri_string::format::ToDedicatedString;
use iri_string::types::{
    RiAbsoluteStr, RiRelativeStr, UriAbsoluteStr, UriAbsoluteString, UriRelativeString,
};
use url::Url;

use iri_string::build::Builder;
use iri_string::types::IriStr;

use crate::query_params::ScalarValue;
use crate::url::components::UrlComponents;
use crate::{error::*, query_params::QueryParams};

// TODO: look into re-implementing with UriReferenceString.

#[derive(Clone)]
pub enum UrlRef {
    // Use IRI absolute owned string
    // alternative is to use the UriAbsoluteStr;
    // can assess later, but we'll mostly be working with
    // owned strings at this point
    Absolute(UriAbsoluteString),
    // Same goes for this relative string, they have a reference
    // alternative that is UriRelativeString
    Relative(UriRelativeString),
}

/// When working with this UrlRef, we'll need to handle relative vs absolute
/// Reqwest always takes absolute Url (url::Url)
impl UrlRef {
    /// Method for converting from the IRI Uri string to a reqwest-compatible Url.
    ///
    /// Keeping things simple, we'll follow this logic path:
    /// 1. If base is absolute and relative reference is absolute, the relative
    /// reference fully replaces.
    /// 2. If base is absolute and relative reference is relative, join them.
    /// 3. If base is relative, always err.
    pub fn to_url(
        base: &Self,
        relative_reference: Option<&Self>,
    ) -> Result<url::Url, RqxCoreError> {
        // This error could come from a variety of things as a base url must be url::Url
        // parseable.
        //
        // 1. using a relative url as the base: Url::parse() will raise.
        // 2. invalid base url
        let base_url = Url::parse(base.as_str())
            .map_err(|e| RqxCoreError::InvalidURL(format!("Could not parse base url, {}", e)))?;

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

    /// Method for getting us from a reqwest Url to the UrlRef::Absolute type.
    ///
    /// This should essentially never fail because reqwest returns valid urls.
    /// Will require property testing as unit tests would like not catch errors.
    pub fn try_from_url(url: &Url) -> Result<Self, RqxCoreError> {
        Ok(Self::Absolute(
            UriAbsoluteStr::new(url.as_str())
                .map_err(|e| {
                    RqxCoreError::InvalidURL(format!(
                        "Could not parse absolute url string from url, {}",
                        e
                    ))
                })?
                .into(),
        ))
    }

    /// Function for parsing from str to UrlRef when the caller context
    /// is ambiguous.
    pub fn inferred_parse(s: &str) -> Result<Self, RqxCoreError> {
        match Self::absolute_from_str(s) {
            Ok(u) => Ok(u),
            Err(abs_parse_err) => match Self::relative_from_str(s) {
                Ok(u) => Ok(u),
                Err(rel_parse_err) => Err(RqxCoreError::InvalidURL(format!(
                    "Could not parse string as absolute url nor relative url, {}, {}",
                    abs_parse_err, rel_parse_err
                ))),
            },
        }
    }

    pub fn absolute_from_str(s: &str) -> Result<Self, RqxCoreError> {
        let raw_abs_str = RiAbsoluteStr::new(&s)
            .map_err(|e| {
                RqxCoreError::InvalidURL(format!("Could not parse absolute url from string, {}", e))
            })?
            .into();
        Ok(Self::Absolute(raw_abs_str))
    }

    pub fn relative_from_str(s: &str) -> Result<Self, RqxCoreError> {
        let raw_rel_str = RiRelativeStr::new(&s)
            .map_err(|e| {
                RqxCoreError::InvalidURL(format!(
                    "Could not parse relative url reference from string, {}",
                    e
                ))
            })?
            .into();
        Ok(Self::Relative(raw_rel_str))
    }

    fn as_str(&self) -> &str {
        match self {
            UrlRef::Absolute(a) => a.as_str(),
            UrlRef::Relative(r) => r.as_str(),
        }
    }

    pub fn join(&self, other: Self) -> Result<Self, RqxCoreError> {
        match (self, other) {
            (_, UrlRef::Absolute(a)) => Ok(UrlRef::Absolute(a)),
            (UrlRef::Absolute(self_a), UrlRef::Relative(other_r)) => {
                let resolved = other_r.resolve_against(self_a).to_dedicated_string();
                let (abs, _fragment) = resolved.to_absolute_and_fragment();
                Ok(UrlRef::Absolute(abs.to_owned()))
            }
            (UrlRef::Relative(self_r), UrlRef::Relative(other_r)) => {
                let dummy = UriAbsoluteStr::new("dummy:")?;
                let (intermediate, _) = self_r
                    .resolve_against(dummy)
                    .to_dedicated_string()
                    .to_absolute_and_fragment();
                let (resolved, _) = other_r
                    .resolve_against(intermediate)
                    .to_dedicated_string()
                    .to_absolute_and_fragment();
            }
        }
    }

    /// Getter for absolute url scheme ("http", "https", etc.)
    /// TODO: determine if we'd rather raise on relative url vs returning blank?
    pub fn scheme(&self) -> &str {
        match self {
            Self::Absolute(a) => a.scheme_str(),
            Self::Relative(_) => "",
        }
    }

    pub fn username(&self) -> &str {
        match self.userinfo() {
            Some(ui) => ui.split(':').nth(0).unwrap_or(""),
            None => "",
        }
    }

    pub fn password(&self) -> &str {
        match self.userinfo() {
            Some(ui) => ui.split(':').nth(1).unwrap_or(""),
            None => "",
        }
    }

    fn userinfo(&self) -> Option<&str> {
        match self.authority_components() {
            Some(ac) => ac.userinfo(),
            None => None,
        }
    }

    pub fn host(&self) -> &str {
        match self.authority_components() {
            Some(ac) => ac.host(),
            None => "",
        }
    }

    pub fn port(&self) -> Option<u16> {
        match self.authority_components() {
            Some(ac) => ac.port().and_then(|p| p.parse().ok()),
            None => None,
        }
    }

    fn authority_components(&self) -> Option<iri_string::components::AuthorityComponents<'_>> {
        match self {
            UrlRef::Absolute(a) => a.authority_components(),
            UrlRef::Relative(r) => r.authority_components(),
        }
    }

    pub fn path(&self) -> &str {
        match self {
            UrlRef::Absolute(a) => a.path_str(),
            UrlRef::Relative(r) => r.path_str(),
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

    pub fn query(&self) -> Option<&str> {
        match self {
            UrlRef::Absolute(a) => a.query_str(),
            UrlRef::Relative(r) => r.query_str(),
        }
    }

    pub fn params(&self) -> QueryParams {
        QueryParams::from_query_str(self.query().unwrap_or_default())
    }

    pub fn fragment(&self) -> &str {
        match self {
            UrlRef::Absolute(_) => "",
            UrlRef::Relative(r) => r.fragment_str().unwrap_or_default(),
        }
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
            None => query_params = QueryParams::default(),
        }
        self.copy_with_params(query_params)
    }

    fn copy_with_params(&self, query_params: QueryParams) -> Result<Self, RqxCoreError> {
        let mut builder = match self {
            UrlRef::Absolute(a) => Builder::from(a.as_slice()),
            UrlRef::Relative(r) => Builder::from(r.as_slice()),
        };

        let query_params_string = query_params.to_string();

        builder.query(&query_params_string);
        let built = builder.build::<IriStr>().map_err(|e| {
            RqxCoreError::InvalidURL(format!(
                "Error when building new IRI string from provided, url components, {}",
                e
            ))
        })?;

        match self {
            UrlRef::Absolute(_) => Self::absolute_from_str(&built.to_string()),
            UrlRef::Relative(_) => Self::relative_from_str(&built.to_string()),
        }
    }

    pub fn copy_with(&self, url_components: UrlComponents) -> Result<Self, RqxCoreError> {
        let mut builder = match self {
            UrlRef::Absolute(a) => Builder::from(a.as_slice()),
            UrlRef::Relative(r) => Builder::from(r.as_slice()),
        };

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

        let built = builder.build::<IriStr>().map_err(|e| {
            RqxCoreError::InvalidURL(format!(
                "Error when building new IRI string from provided, url components, {}",
                e
            ))
        })?;

        match self {
            UrlRef::Absolute(_) => Self::absolute_from_str(&built.to_string()),
            UrlRef::Relative(_) => Self::relative_from_str(&built.to_string()),
        }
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
