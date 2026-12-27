use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use reqwest::Url;
use reqwest::cookie::CookieStore as _;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE};
use reqwest::header::{COOKIE, SET_COOKIE};
use reqwest_cookie_store::{CookieStore, CookieStoreMutex};

use crate::auth::Auth;
use crate::error::*;
use crate::redirect::{Redirect, RedirectPolicy};
use crate::request::Request;
use crate::response::{BufferedResponse, PendingResponse};
use crate::retry::{FailureKind, Retry, RetryCounts};
use crate::streaming::context::Unsent;
use crate::timeout::Timeout;
use crate::transport::Transport;
use crate::url::reference::UrlRef;

const DEFAULT_TIMEOUT: f64 = 15.0;

#[derive(Clone, Default)]
pub struct ClientConfig {
    timeout: Timeout,
    redirects: RedirectPolicy,
    base_url: Option<UrlRef>,
    auth: Auth,
}

impl ClientConfig {
    pub fn new(
        timeout: Timeout,
        redirects: RedirectPolicy,
        base_url: Option<UrlRef>,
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

    pub fn base_url(&self) -> Option<&UrlRef> {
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

    fn build_executable_request(&self, request: Request) -> Result<reqwest::Request, RqxCoreError> {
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

        // Get the user and password from a URL-based login.
        // This also strips the URL of the user and password.
        let url_login = Auth::take_from_url(&mut url)?;

        let mut executable_request = reqwest::Request::new(method, url);

        if let Some(h) = headers {
            *executable_request.headers_mut() = h.inner;
        }

        // Use current requests auth override, or client default.
        // Non-None override -> use Request's Auth.
        // If Requests, auth is explicitly Auth::None, this request uses no Auth.
        // Empty override -> client default.
        if let Some(auth_header) = auth.as_ref().unwrap_or(&self.config.auth).header_value()? {
            executable_request
                .headers_mut()
                .append(AUTHORIZATION, auth_header);
        } else {
            if let Some(url_auth) = url_login
                && let Some(auth_header) = url_auth.header_value()?
            {
                executable_request
                    .headers_mut()
                    .entry(AUTHORIZATION)
                    .or_insert(auth_header);
            }
        }

        if let Some(content_type) = body.content_type() {
            executable_request
                .headers_mut()
                .entry(CONTENT_TYPE)
                .or_insert(content_type);
        }
        *executable_request.body_mut() = body.into_reqwest_body()?;

        let timeout = timeout.unwrap_or_else(|| self.timeout_secs());
        *executable_request.timeout_mut() = Some(Duration::from_secs_f64(timeout));
        Ok(executable_request)
    }

    fn merge_url(&self, url: UrlRef) -> Result<Url, RqxCoreError> {
        let (base, relative_reference): (&UrlRef, Option<&UrlRef>) = match &url {
            UrlRef::Absolute(_) => (&url, None),
            UrlRef::Relative(_) => match &self.config.base_url {
                Some(client_base) => (client_base, Some(&url)),
                None => {
                    return Err(RqxCoreError::InvalidURL(format!(
                        "Must specify at least one valid absolute base url"
                    )));
                }
            },
        };
        UrlRef::to_url(base, relative_reference)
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
            self.send_request(request).await?
        };
        pending.parts.elapsed = start_time.elapsed();
        Ok(pending)
    }

    pub async fn send_request(
        &self,
        request: reqwest::Request,
    ) -> Result<PendingResponse, RqxCoreError> {
        if let Some(retry) = &self.transport.config.retry_config {
            self.send_with_retries(request, retry).await
        } else {
            Ok(PendingResponse::new(self.send_once(request).await?))
        }
    }

    /// Lowest level the client goes.
    /// Retries and redirects alike optoinally add a cookie, send the request,
    /// and then accumulate response cookies.
    async fn send_once(
        &self,
        mut request: reqwest::Request,
    ) -> Result<reqwest::Response, reqwest::Error> {
        if let Some(c) = self.cookies.cookies(request.url()) {
            request.headers_mut().entry(COOKIE).or_insert(c);
        }
        let response = self.transport.execute(request).await?;
        self.accumulate_cookies(&response);
        Ok(response)
    }

    /// Merge response cookies into the jar. Skips the lock when the response
    /// has no cookies (the common case) so the jar is only a serialization
    /// point on responses that actually set cookies.
    fn accumulate_cookies(&self, resp: &reqwest::Response) {
        if resp.headers().contains_key(SET_COOKIE) {
            let cookie_headers = &mut resp.headers().get_all(SET_COOKIE).iter();
            self.cookies.set_cookies(cookie_headers, resp.url());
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
            let mut pending_response = self.send_request(outgoing_request).await?;
            num_retries += pending_response.parts.num_retries;
            retry_history.append(&mut pending_response.parts.retry_history);
            let status = pending_response.parts.status_code;

            if !pending_response.parts.has_redirect_location() {
                return Ok(pending_response.with_retries(num_retries, retry_history));
            }

            if redirects_used + 1 > self.config.redirects.max_redirects {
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
            redirects_used += 1;
        }
    }

    /// The retry state machine.
    async fn send_with_retries(
        &self,
        request: reqwest::Request,
        retry: &Retry,
    ) -> Result<PendingResponse, RqxCoreError> {
        // Operates on raw reqwest::Response throughout — reading status and
        // retry-after directly from response headers without acquiring the GIL.
        // The body stays unread for the caller. Mirrors the redirect-loop fix from https://github.com/rodcochran/rqx/issues/93.
        let is_retryable_method = retry.allowed_methods.contains(request.method().as_str());
        let total_timeout: f64 = retry.total_timeout.unwrap_or(f64::INFINITY);

        let mut used = RetryCounts::default();
        let mut retry_history: Vec<(String, f64)> = Vec::new();
        let mut current_response: Option<reqwest::Response> = None;

        let start_time = Instant::now();

        loop {
            let attempt = used.total;

            if start_time.elapsed().as_secs_f64() > total_timeout {
                return Err(RqxCoreError::MaxRetriesExceeded(format!(
                    "total timeout of {}s exceeded after {} retries",
                    total_timeout, attempt,
                )));
            }

            // Apply backoff so that concurrent requests dont all hammer the same
            // request again

            if attempt > 0 {
                let backoff_time =
                    retry.calculate_backoff_for_resp(current_response.as_ref(), attempt);
                tokio::time::sleep(Duration::from_secs_f32(backoff_time)).await
            }

            // Drain the previous attempt's body to release the connection back
            // to the pool before issuing the next request. Required because we
            // hold raw Response across iterations; PyResponse wrapping would
            // have drained implicitly via response.bytes().await.
            if let Some(old) = current_response.take() {
                let _ = old.bytes().await;
            }

            let attempt_start = Instant::now();

            let new_request = request.try_clone().ok_or_else(|| {
                RqxCoreError::RequestError(
                    "Streaming request bodies cannot be replayed".to_string(),
                )
            })?;

            let failure = match self.send_once(new_request).await {
                Ok(resp) => {
                    if !is_retryable_method {
                        return Ok(PendingResponse::new(resp));
                    }

                    let status = resp.status().as_u16();
                    let attempt_elapsed = attempt_start.elapsed().as_millis() as f64;
                    if attempt > 0 {
                        retry_history.push((status.to_string(), attempt_elapsed));
                    }

                    if !retry.status_forcelist.contains(&status) {
                        return Ok(PendingResponse::new(resp)
                            .with_retries(used.total as u32, retry_history));
                    }

                    current_response = Some(resp);
                    FailureKind::Status
                }
                Err(e) => {
                    let kind = FailureKind::from_request_error(&e);
                    let err = RqxCoreError::from(e);
                    if !is_retryable_method {
                        return Err(err);
                    }
                    let attempt_elapsed = attempt_start.elapsed().as_millis() as f64;
                    if attempt > 0 {
                        retry_history.push((format!("{}", err), attempt_elapsed));
                    }
                    current_response = None;
                    kind
                }
            };

            if !retry.allows_another(failure, &used) {
                break;
            }
            used.record(failure);
        }

        let exhausted = format!(
            "max retries exceeded after {} retries ({} connect, {} read, {} status)",
            used.total, used.connect, used.read, used.status
        );
        match current_response {
            Some(cr) => {
                // When status_forcelist matched and retries were exhausted:
                // raise_on_status=true (default) → raise MaxRetriesExceeded
                // raise_on_status=false → return the failing response so the
                //   caller can inspect status_code / headers / body.
                let status = cr.status().as_u16();
                if retry.status_forcelist.contains(&status) && retry.raise_on_status {
                    return Err(RqxCoreError::MaxRetriesExceeded(exhausted));
                }
                Ok(PendingResponse::new(cr).with_retries(used.total as u32, retry_history))
            }
            None => Err(RqxCoreError::MaxRetriesExceeded(exhausted)),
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
            UrlRef::absolute_from_str("http://example.test/").unwrap(),
            None,
            None,
            crate::request_components::RequestBody::Empty,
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
