//! `rqx.QueryParams`: an immutable multi-dict, httpx's semantics
//! (https://github.com/rodcochran/rqx/issues/59).

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use pyo3::exceptions::{PyKeyError, PyRuntimeError, PyTypeError};
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyBytes, PyDict, PyFloat, PyInt, PyIterator, PyList, PyString, PyTuple};

use rqx_core::query_params::{QueryParams, ScalarValue, ToQueryParam};

use crate::exceptions::PyRqxError;

/// The `params=` kwarg is equal to one of the following:
/// 1. an `rqx.QueryParams`
/// 2. a mapping,
/// 3. a sequence of pairs, `str` or `bytes`.
pub struct RequestQueryParams {
    inner: QueryParams,
}

impl RequestQueryParams {
    fn from_items<'py>(
        items: impl Iterator<Item = PyResult<(Bound<'py, PyAny>, Bound<'py, PyAny>)>>,
    ) -> Result<Self, PyRqxError> {
        let mut params = Vec::new();
        for item in items {
            let (key, value) = item?;
            params.push((Self::key(&key)?, Self::values(&value)?));
        }
        Ok(Self {
            inner: QueryParams::from_items(params),
        })
    }

    fn key(key: &Bound<'_, PyAny>) -> Result<String, PyRqxError> {
        match key.cast::<PyString>() {
            Ok(s) => Ok(s.to_cow()?.into_owned()),
            Err(_) => Err(PyTypeError::new_err(format!(
                "params keys must be str, got {}",
                key.get_type().name()?
            ))
            .into()),
        }
    }

    /// A list or tuple fans out to one pair per element.
    fn values(value: &Bound<'_, PyAny>) -> Result<Vec<Option<ScalarValue>>, PyRqxError> {
        if value.is_instance_of::<PyList>() || value.is_instance_of::<PyTuple>() {
            let mut values = Vec::new();
            for item in value.try_iter()? {
                values.push(Self::scalar(&item?)?);
            }
            return Ok(values);
        }
        Ok(vec![Self::scalar(value)?])
    }

    fn scalar(value: &Bound<'_, PyAny>) -> Result<Option<ScalarValue>, PyRqxError> {
        Ok(value
            .extract::<Option<PyScalarValue>>()?
            .map(|scalar| scalar.inner))
    }

    pub fn take_inner(self) -> QueryParams {
        self.inner
    }
}

impl<'py> FromPyObject<'_, 'py> for RequestQueryParams {
    type Error = PyRqxError;

    fn extract(obj: Borrowed<'_, 'py, PyAny>) -> Result<Self, Self::Error> {
        if let Ok(params) = obj.cast::<PyQueryParams>() {
            return Ok(Self {
                inner: params.get().inner.clone(),
            });
        }
        if let Ok(s) = obj.cast::<PyString>() {
            return Ok(Self {
                inner: QueryParams::from_query_str(&s.to_cow()?),
            });
        }
        if let Ok(b) = obj.cast::<PyBytes>() {
            return Ok(Self {
                inner: QueryParams::from_query_str(&String::from_utf8_lossy(b.as_bytes())),
            });
        }
        if let Ok(dict) = obj.cast::<PyDict>() {
            return Self::from_items(dict.iter().map(Ok));
        }
        if let Ok(items) = obj.getattr("items") {
            return Self::from_items(
                items
                    .call0()?
                    .try_iter()?
                    .map(|item| item?.extract::<(Bound<'py, PyAny>, Bound<'py, PyAny>)>()),
            );
        }
        if let Ok(iter) = obj.try_iter() {
            return Self::from_items(
                iter.map(|item| item?.extract::<(Bound<'py, PyAny>, Bound<'py, PyAny>)>()),
            );
        }
        Err(PyTypeError::new_err(format!(
            "params must be a mapping, a sequence of pairs, str, or bytes, got {}",
            obj.get_type().name()?
        ))
        .into())
    }
}

/// A param value: httpx's `primitive_value_to_str` rule, applied on the way out.
pub struct PyScalarValue {
    pub(crate) inner: ScalarValue,
}

impl<'py> FromPyObject<'_, 'py> for PyScalarValue {
    type Error = PyRqxError;

    fn extract(obj: Borrowed<'_, 'py, PyAny>) -> Result<Self, Self::Error> {
        // bool before int: Python's bool is an int subclass.
        if let Ok(b) = obj.cast::<PyBool>() {
            return Ok(Self {
                inner: ScalarValue::Bool(b.is_true()),
            });
        }
        if let Ok(s) = obj.cast::<PyString>() {
            return Ok(Self {
                inner: ScalarValue::String(s.to_cow()?.into_owned()),
            });
        }
        if obj.is_instance_of::<PyInt>() {
            return match obj.extract::<i64>() {
                Ok(n) => Ok(Self {
                    inner: ScalarValue::Int(n),
                }),
                Err(_) => Ok(Self {
                    inner: ScalarValue::String(obj.str()?.to_cow()?.into_owned()),
                }),
            };
        }
        // Python's `str()` spelling goes on the wire (`1.0`, `1e+16`, `nan`),
        // so the float is sent as that text rather than re-formatted in Rust.
        if obj.is_instance_of::<PyFloat>() {
            return Ok(Self {
                inner: ScalarValue::String(obj.str()?.to_cow()?.into_owned()),
            });
        }
        Err(PyTypeError::new_err(format!(
            "params values must be str, int, float, bool, or None, got {}",
            obj.get_type().name()?
        ))
        .into())
    }
}

#[pyclass(name = "QueryParams", module = "rqx", frozen)]
pub struct PyQueryParams {
    inner: QueryParams,
}

impl PyQueryParams {
    pub fn new(params: QueryParams) -> Self {
        Self { inner: params }
    }

    fn inner_ref(&self) -> &QueryParams {
        &self.inner
    }

    fn immutable(action: &str) -> PyErr {
        PyRuntimeError::new_err(format!(
            "QueryParams are immutable since 0.18.0. Use `q = q.{action}` to create an updated copy."
        ))
    }
}

#[pymethods]
impl PyQueryParams {
    #[new]
    #[pyo3(signature = (params=None, **kwargs))]
    fn py_new(params: Option<RequestQueryParams>, kwargs: Option<RequestQueryParams>) -> Self {
        Self::new(params.or(kwargs).map(|p| p.inner).unwrap_or_default())
    }

    #[pyo3(signature = (key, default=None))]
    fn get(&self, py: Python<'_>, key: &str, default: Option<Py<PyAny>>) -> Option<Py<PyAny>> {
        match self.inner_ref().get(key) {
            Some(value) => Some(PyString::new(py, value).into_any().unbind()),
            None => default,
        }
    }

    fn get_list(&self, key: &str) -> Vec<&str> {
        self.inner_ref().get_list(key)
    }

    fn keys(&self) -> Vec<&str> {
        self.inner_ref().keys()
    }

    fn values(&self) -> Vec<&str> {
        self.inner_ref()
            .first_items()
            .into_iter()
            .map(|(_, value)| value)
            .collect()
    }

    fn items(&self) -> Vec<(&str, &str)> {
        self.inner_ref().first_items()
    }

    fn multi_items(&self) -> Vec<(&str, &str)> {
        self.inner_ref()
            .as_slice()
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
            .collect()
    }

    fn set(&self, key: &str, value: Option<PyScalarValue>) -> Self {
        Self::new(
            self.inner_ref()
                .set(key, value.map(|v| v.inner).to_query_param()),
        )
    }

    fn add(&self, key: &str, value: Option<PyScalarValue>) -> Self {
        Self::new(
            self.inner_ref()
                .add(key, value.map(|v| v.inner).to_query_param()),
        )
    }

    fn remove(&self, key: &str) -> Self {
        Self::new(self.inner_ref().remove(key))
    }

    #[pyo3(signature = (params=None))]
    fn merge(&self, params: Option<RequestQueryParams>) -> Self {
        match params {
            Some(other) => Self::new(self.inner_ref().merge(&other.inner)),
            None => Self::new(self.inner_ref().clone()),
        }
    }

    #[pyo3(signature = (*_args, **_kwargs))]
    fn update(
        &self,
        _args: &Bound<'_, PyTuple>,
        _kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<()> {
        Err(Self::immutable("merge(...)"))
    }

    fn __setitem__(&self, _key: &str, _value: &Bound<'_, PyAny>) -> PyResult<()> {
        Err(Self::immutable("set(key, value)"))
    }

    fn __getitem__(&self, key: &str) -> PyResult<&str> {
        self.inner_ref()
            .get(key)
            .ok_or_else(|| PyKeyError::new_err(key.to_owned()))
    }

    fn __contains__(&self, key: &str) -> bool {
        self.inner_ref().contains(key)
    }

    fn __iter__<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyIterator>> {
        PyList::new(py, self.inner_ref().keys())?.try_iter()
    }

    fn __len__(&self) -> usize {
        self.inner_ref().keys().len()
    }

    fn __bool__(&self) -> bool {
        !self.inner_ref().is_empty()
    }

    fn __str__(&self) -> String {
        self.inner_ref().to_string()
    }

    fn __repr__(&self) -> String {
        format!("QueryParams('{}')", self.inner_ref())
    }

    fn __eq__(&self, other: &Bound<'_, PyAny>) -> bool {
        match other.cast::<Self>() {
            Ok(other) => self.inner_ref() == other.get().inner_ref(),
            Err(_) => false,
        }
    }

    /// Hashed from what `__eq__` compares. httpx hashes `str(self)`, which
    /// breaks that contract for two params it calls equal.
    fn __hash__(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.inner_ref().hash(&mut hasher);
        hasher.finish()
    }
}
