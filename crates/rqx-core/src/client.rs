use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use http::{HeaderMap, HeaderValue};
use reqwest::Url;
use reqwest::cookie::CookieStore as _;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE};
use reqwest::header::{COOKIE, SET_COOKIE};
use reqwest_cookie_store::{CookieStore, CookieStoreMutex};
use serde_urlencoded;

use crate::auth::{Auth, basic_auth};
use crate::error::*;
use crate::redirect::{Redirect, RedirectPolicy};
use crate::request::Request;
use crate::request_components::body::RequestBody;
use crate::response::{BufferedResponse, PendingResponse};
use crate::streaming::context::Unsent;
use crate::timeout::Timeout;
use crate::transport::Transport;
use crate::url::base_url::BaseUrl;
use crate::url::reference::UrlReference;

const DEFAULT_TIMEOUT: f64 = 15.0;

#[derive(Clone, Default)]
pub struct ClientConfig {
    timeout: Timeout,
    redirects: RedirectPolicy,
    base_url: Option<BaseUrl>,
    auth: Auth,
}

impl ClientConfig {
    pub fn new(
        timeout: Timeout,
        redirects: RedirectPolicy,
        base_url: Option<BaseUrl>,
        auth: Auth,
    ) -> Self {
        Self {
            timeout,
            redirects,
            base_url,
            auth,
        }
    }
}

// ────────────────────────────────────────────────────────────────────────
// Client — shared pure-Rust core for PyClient and PyAsyncClient.
//
// Cookies use Arc<TokioMutex> so both pyclass wrappers share this type.
// TokioMutex::blocking_lock() is safe from the sync side, which calls from
// outside any tokio runtime.
// ────────────────────────────────────────────────────────────────────────

#[derive(Clone)]
pub struct Client {
    transport: Transport,
    config: ClientConfig,
    cookies: Arc<CookieStoreMutex>,
}

impl Client {
    pub fn new(
        transport: Transport,
        config: ClientConfig,
        // TODO: take in cookies as an arg
    ) -> Self {
        let cookies = Arc::new(CookieStoreMutex::new(CookieStore::default()));
        Self {
            transport,
            config,
            cookies,
        }
    }

    pub fn base_url(&self) -> Option<&BaseUrl> {
        self.config.base_url.as_ref()
    }

    pub fn timeout_secs(&self) -> f64 {
        self.config
            .timeout
            .per_request_total()
            .unwrap_or(DEFAULT_TIMEOUT)
    }

    pub fn cookies_snapshot(&self) -> HashMap<String, String> {
        // Recovering on poison avoids forcing every `.cookies` property access in Python to be fallible
        let store = self
            .cookies
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        store
            .iter_unexpired()
            .map(|c| (c.name().to_owned(), c.value().to_owned()))
            .collect()
    }

    pub fn redirects(&self) -> RedirectPolicy {
        self.config.redirects
    }

    /// Build and send a request, then buffer the body.
    pub async fn request(&self, request: Request) -> Result<BufferedResponse, RqxCoreError> {
        let follow_redirects = request
            .follow_redirects
            .unwrap_or(self.config.redirects.follow);
        let executable_request = self.build_executable_request(request)?;
        self.send(executable_request, follow_redirects)
            .await?
            .read()
            .await
    }

    /// Build the request, sending pushed downstream to when Unsent.send() is called.
    pub fn stream(&self, request: Request) -> Result<Unsent, RqxCoreError> {
        let follow_redirects = request
            .follow_redirects
            .unwrap_or(self.config.redirects.follow);
        let executable_request = self.build_executable_request(request)?;
        Ok(Unsent::new(
            self.clone(),
            executable_request,
            follow_redirects,
        ))
    }

    pub fn build_executable_request(
        &self,
        request: Request,
    ) -> Result<reqwest::Request, RqxCoreError> {
        let Request {
            method,
            url,
            params,
            headers,
            body,
            auth,
            timeout,
            ..
        } = request;

        let mut url = self.merge_url(url)?;

        if !matches!(url.scheme(), "http" | "https") {
            return Err(RqxCoreError::UnsupportedProtocol(format!(
                "Request URL has an unsupported protocol '{}://'.",
                url.scheme()
            )));
        }

        // Set query params if they exist and are populated.
        if let Some(params) = &params {
            let query = params.to_string();
            match query.is_empty() {
                true => url.set_query(None),
                false => url.set_query(Some(&query)),
            }
        };

        let url_cookies = self.cookies.cookies(&url);
        let mut executable_request = reqwest::Request::new(method, url);

        match (headers, url_cookies) {
            (Some(mut h), Some(c)) => {
                h.inner.entry(COOKIE).or_insert_with(|| c);
                crate::headers::replace_headers(executable_request.headers_mut(), h.inner);
            }
            (Some(h), None) => {
                crate::headers::replace_headers(executable_request.headers_mut(), h.inner);
            }
            (None, Some(c)) => {
                let mut h = HeaderMap::new();
                h.insert(COOKIE, c);
                crate::headers::replace_headers(executable_request.headers_mut(), h);
            }
            _ => {}
        }

        // Use current requests auth override, or client default.
        // Non-None override -> use Request's Auth.
        // If Requests, auth is explicitly Auth::None, this request uses no Auth.
        // Empty override -> client default.
        match auth.as_ref().unwrap_or(&self.config.auth) {
            Auth::None => {}
            Auth::Basic { username, password } => {
                let mut auth_header = basic_auth(username, Some(password));
                auth_header.set_sensitive(true);
                executable_request
                    .headers_mut()
                    .append(AUTHORIZATION, auth_header);
            }
            Auth::Bearer(token) => {
                let mut bearer_token = HeaderValue::from_str(&format!("Bearer {token}"))?;
                bearer_token.set_sensitive(true);
                executable_request
                    .headers_mut()
                    .append(AUTHORIZATION, bearer_token);
            }
        };

        match body {
            RequestBody::Content(c) => *executable_request.body_mut() = Some(c.into()),
            RequestBody::Form(f) => {
                let body = serde_urlencoded::to_string(f).map_err(|e| {
                    RqxCoreError::InvalidArgument(format!("Could not parse form body, {}", e))
                })?;
                executable_request
                    .headers_mut()
                    .entry(CONTENT_TYPE)
                    .or_insert(HeaderValue::from_static(
                        "application/x-www-form-urlencoded",
                    ));
                *executable_request.body_mut() = Some(body.into());
            }
            RequestBody::Json(j) => {
                let body = serde_json::to_vec(&j).map_err(|e| {
                    RqxCoreError::InvalidArgument(format!("Could not parse json body, {}", e))
                })?;
                executable_request
                    .headers_mut()
                    .entry(CONTENT_TYPE)
                    .or_insert_with(|| HeaderValue::from_static("application/json"));
                *executable_request.body_mut() = Some(body.into());
            }
            RequestBody::Empty => {}
        };

        let timeout = timeout.unwrap_or_else(|| self.timeout_secs());
        *executable_request.timeout_mut() = Some(Duration::from_secs_f64(timeout));
        Ok(executable_request)
    }

    fn merge_url(&self, url: UrlReference) -> Result<Url, RqxCoreError> {
        match (url, &self.config.base_url) {
            (UrlReference::Absolute(absolute), _) if absolute.has_authority() => Ok(absolute),
            (url, Some(base)) => base.join(&url),
            (_, None) => Err(RqxCoreError::UnsupportedProtocol(
                "Request URL is missing an 'http://' or 'https://' protocol.".to_string(),
            )),
        }
    }

    /// Send a built request — following redirects when asked — and accumulate
    /// the final response's cookies. Shared by `request` and `stream`.
    pub(crate) async fn send(
        &self,
        request: reqwest::Request,
        follow_redirects: bool,
    ) -> Result<PendingResponse, RqxCoreError> {
        let start_time = Instant::now();
        let mut pending: PendingResponse = if follow_redirects {
            self.follow_redirects(request).await?
        } else {
            self.transport.send(request).await?
        };
        self.accumulate_cookies(&pending);
        pending.parts.elapsed = start_time.elapsed();
        Ok(pending)
    }

    /// Merge response cookies into the jar. Skips the lock when the response
    /// has no cookies (the common case) so the jar is only a serialization
    /// point on responses that actually set cookies.
    fn accumulate_cookies(&self, pending_response: &PendingResponse) {
        if pending_response.response.headers().contains_key(SET_COOKIE) {
            self.cookies.set_cookies(
                &mut pending_response
                    .response
                    .headers()
                    .get_all(SET_COOKIE)
                    .iter(),
                pending_response.response.url(),
            );
        }
    }

    /// Follow the HTTP redirect chain. Returns the final hop with its body
    /// unread — intermediate-hop `Set-Cookie` headers are accumulated into
    /// `self.cookies` as a side effect.
    ///
    /// Each hop goes through `Transport::send`, so retries apply per hop and
    /// the telemetry on the final response adds up across the chain (https://github.com/rodcochran/rqx/issues/148).
    ///
    /// Reads status, Location, and Set-Cookie off `parts`, so no GIL
    /// acquisition per hop (see https://github.com/rodcochran/rqx/issues/93).
    async fn follow_redirects(
        &self,
        mut request: reqwest::Request,
    ) -> Result<PendingResponse, RqxCoreError> {
        let mut redirects_used: u32 = 0;
        let mut num_retries: u32 = 0;
        let mut retry_history: Vec<(String, f64)> = Vec::new();
        loop {
            let outgoing_request = request.try_clone().ok_or_else(|| {
                RqxCoreError::RequestError("Request body cannot be replayed".to_string())
            })?;
            let mut pending_response = self.transport.send(outgoing_request).await?;
            num_retries += pending_response.parts.num_retries;
            retry_history.append(&mut pending_response.parts.retry_history);
            let status = pending_response.parts.status_code;

            if !(300..400).contains(&status) {
                return Ok(pending_response.with_retries(num_retries, retry_history));
            }
            self.accumulate_cookies(&pending_response);

            if redirects_used + 1 >= self.config.redirects.max_redirects {
                if self.config.redirects.raise_on_exceeded {
                    return Err(RqxCoreError::TooManyRedirects(format!(
                        "Exceeded max redirects {}",
                        self.config.redirects.max_redirects
                    )));
                }
                return Ok(pending_response.with_retries(num_retries, retry_history));
            }

            let location = pending_response
                .parts
                .headers
                .get_first("location")
                .map(String::from)
                .ok_or_else(|| {
                    RqxCoreError::RemoteProtocolError(
                        "3xx response missing Location header".to_string(),
                    )
                })?;

            // Drain the 3xx body to release the connection back to the pool.
            pending_response.drain().await;

            // Resolve against the hop that sent the Location, not the original URL.
            let new_url = Redirect::redirect_target(request.url(), &location)?;
            request = Redirect::redirected_request(request, status, &new_url);

            // at this point the cookie has been wiped off the request, so we need to
            // add back our client cookie.
            match self.cookies.cookies(&new_url) {
                Some(c) => {
                    request.headers_mut().entry(COOKIE).or_insert_with(|| c);
                }
                None => {}
            }

            redirects_used += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::transport::TransportConfig;

    use super::*;

    #[test]
    fn build_falls_back_to_the_client_timeout() {
        let transport_config = TransportConfig::default();

        let client = Client::new(
            Transport::new(transport_config).unwrap(),
            ClientConfig::default(),
        );
        let request = Request::new(
            "GET",
            UrlReference::parse("http://example.test/").unwrap(),
            None,
            None,
            RequestBody::Empty,
            None,
            None,
            None,
        )
        .unwrap();

        let executable_request = client.build_executable_request(request).unwrap();

        assert_eq!(
            executable_request.timeout(),
            Some(&Duration::from_secs_f64(client.timeout_secs()))
        );
    }
}
