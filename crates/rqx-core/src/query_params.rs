use std::fmt;
use std::hash::{Hash, Hasher};

use url::form_urlencoded;

/// ScalarValue is a subset of types that are compatible with Python.
/// Python requires ints to be i64 and floats to be f64, so we lose
/// on some precision for the benefit of API simplicity.
pub enum ScalarValue {
    Bool(bool),
    String(String),
    Int(i64),
    Float(f64),
}

impl fmt::Display for ScalarValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ScalarValue::Bool(v) => write!(f, "{v}"),
            ScalarValue::String(v) => f.write_str(v),
            ScalarValue::Int(v) => write!(f, "{v}"),
            ScalarValue::Float(v) => write!(f, "{v}"),
        }
    }
}

pub trait ToQueryParam {
    fn to_query_param(&self) -> String;
}

/// We employ the ToQueryParam trait for an option of a scalar value
/// because the callers will need a None value for a scalar value to
/// evaluate to a blank string.
impl ToQueryParam for Option<ScalarValue> {
    fn to_query_param(&self) -> String {
        self.as_ref().map(ToString::to_string).unwrap_or_default()
    }
}

/// The QueryParams object is a representation of the QueryParams,
/// that itself is queryable.
///
/// It uses copy semantics instead of mutating in-place to satisfy the
/// feature-parity with httpx.
#[derive(Clone, Default)]
pub struct QueryParams(Vec<(String, String)>);

impl QueryParams {
    pub fn as_slice(&self) -> &[(String, String)] {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Convert from a query string that can be URL-encoded into a
    /// QueryParams object.
    pub fn from_query_str(query: &str) -> Self {
        let mut new = QueryParams::default();
        for (k, v) in form_urlencoded::parse(query.as_bytes()).into_owned() {
            new.push(k, v)
        }
        new
    }

    /// Values sit at the first appearance of their key, as they do in
    /// the httpx implementation with `dict[str, list[str]]`
    fn push(&mut self, key: String, value: String) {
        match self.0.iter().rposition(|(k, _)| *k == key) {
            Some(last) => self.0.insert(last + 1, (key, value)),
            None => self.0.push((key, value)),
        }
    }

    pub fn contains(&self, key: &str) -> bool {
        self.0.iter().any(|(k, _)| k == key)
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    pub fn get_list(&self, key: &str) -> Vec<&str> {
        self.0
            .iter()
            .filter(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
            .collect()
    }

    pub fn keys(&self) -> Vec<&str> {
        let mut keys: Vec<&str> = Vec::new();
        for (key, _) in &self.0 {
            if !keys.contains(&key.as_str()) {
                keys.push(key);
            }
        }
        keys
    }

    pub fn first_items(&self) -> Vec<(&str, &str)> {
        self.keys()
            .into_iter()
            .map(|key| (key, self.get(key).unwrap_or_default()))
            .collect()
    }

    pub fn set(&self, key: &str, value: String) -> Self {
        let mut out = Vec::with_capacity(self.0.len() + 1);
        let mut replaced = false;
        for (k, v) in &self.0 {
            if k != key {
                out.push((k.clone(), v.clone()));
            } else if !replaced {
                out.push((key.to_owned(), value.clone()));
                replaced = true;
            }
        }
        if !replaced {
            out.push((key.to_owned(), value));
        }
        Self(out)
    }

    pub fn add(&self, key: &str, value: String) -> Self {
        let mut out = self.clone();
        out.push(key.to_owned(), value);
        out
    }

    pub fn remove(&self, key: &str) -> Self {
        Self(self.0.iter().filter(|(k, _)| k != key).cloned().collect())
    }

    /// `other` wins for any key it carries, in place; its new keys go last.
    pub fn merge(&self, other: &Self) -> Self {
        let mut out: Vec<(String, String)> = Vec::new();
        let mut taken: Vec<&str> = Vec::new();
        for (key, value) in &self.0 {
            if !other.contains(key) {
                out.push((key.clone(), value.clone()));
                continue;
            }
            if !taken.contains(&key.as_str()) {
                taken.push(key);
                out.extend(
                    other
                        .get_list(key)
                        .iter()
                        .map(|v| (key.clone(), (*v).to_owned())),
                );
            }
        }
        for (key, value) in &other.0 {
            if !taken.contains(&key.as_str()) {
                out.push((key.clone(), value.clone()));
            }
        }
        Self(out)
    }

    /// Equality ignores order, within a key as well as across keys, so the
    /// hash is built from the same thing.
    fn sorted(&self) -> Vec<&(String, String)> {
        let mut params: Vec<&(String, String)> = self.0.iter().collect();
        params.sort();
        params
    }

    pub fn from_items(items: Vec<(String, Vec<Option<ScalarValue>>)>) -> Self {
        let mut params = Self::default();
        for (key, values) in items {
            for value in values {
                params.push(key.clone(), value.to_query_param());
            }
        }
        params
    }
}

impl fmt::Display for QueryParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut encoded = form_urlencoded::Serializer::new(String::new());
        for (key, value) in &self.0 {
            encoded.append_pair(key, value);
        }
        f.write_str(&encoded.finish())
    }
}

impl PartialEq for QueryParams {
    fn eq(&self, other: &Self) -> bool {
        self.sorted() == other.sorted()
    }
}

impl Eq for QueryParams {}

impl Hash for QueryParams {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.sorted().hash(state);
    }
}
