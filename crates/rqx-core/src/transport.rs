use std::sync::Arc;
use std::time::Duration;

use reqwest::tls::Identity;
use tokio::sync::Semaphore;

use crate::error::*;
use crate::http::protocol::HttpVersionConfig;
use crate::http::tls::VerifyConfig;
use crate::response::PendingResponse;
use crate::retry::Retry;
use crate::timeout::Timeout;

#[derive(Clone, Default)]
pub struct ConnectionPoolConfig {
    max_connections: Option<u32>,
    max_keepalive: Option<u32>,
    keepalive_expiry: Option<f64>,
}

impl ConnectionPoolConfig {
    pub fn new(
        max_connections: Option<u32>,
        max_keepalive: Option<u32>,
        keepalive_expiry: Option<f64>,
    ) -> Self {
        Self {
            max_connections,
            max_keepalive,
            keepalive_expiry,
        }
    }
}

#[derive(Clone, Default)]
pub struct TransportConfig {
    pool_config: ConnectionPoolConfig,
    http_version_config: HttpVersionConfig,
    verify_config: VerifyConfig,
    timeout_config: Timeout,
    pub retry_config: Option<Retry>,
    cert: Option<Identity>,
    proxies: Vec<reqwest::Proxy>,
}

impl TransportConfig {
    pub fn new(
        pool_config: ConnectionPoolConfig,
        http_version_config: HttpVersionConfig,
        verify_config: VerifyConfig,
        timeout_config: Timeout,
        retry_config: Option<Retry>,
        cert: Option<Identity>,
        proxies: Vec<reqwest::Proxy>,
    ) -> Self {
        Self {
            pool_config,
            http_version_config,
            verify_config,
            timeout_config,
            retry_config,
            cert,
            proxies,
        }
    }
}

impl From<&TransportConfig> for reqwest::ClientBuilder {
    fn from(value: &TransportConfig) -> Self {
        let mut client_builder = reqwest::Client::builder();

        if let Some(max_keepalive) = value.pool_config.max_keepalive {
            client_builder = client_builder.pool_max_idle_per_host(max_keepalive as usize);
        };
        if let Some(p) = value
            .pool_config
            .keepalive_expiry
            .or(value.timeout_config.pool)
        {
            client_builder = client_builder.pool_idle_timeout(Duration::from_secs_f64(p));
        };

        if let Some(c) = value.timeout_config.connect {
            client_builder = client_builder.connect_timeout(Duration::from_secs_f64(c));
        };
        if let Some(r) = value.timeout_config.read {
            client_builder = client_builder.read_timeout(Duration::from_secs_f64(r));
        };

        match value.http_version_config {
            HttpVersionConfig::Negotiate => {
                // No-op — reqwest's default does ALPN negotiation over TLS.
            }
            HttpVersionConfig::Http1Only => {
                client_builder = client_builder.http1_only();
            }
            HttpVersionConfig::Http2Only => {
                client_builder = client_builder.http2_prior_knowledge();
            }
        };

        match &value.verify_config {
            VerifyConfig::Default => {}
            VerifyConfig::DisableVerification => {
                client_builder = client_builder.danger_accept_invalid_certs(true);
            }
            VerifyConfig::CustomCa(ca) => {
                // TODO: add_root_certificate() is deprecated...
                client_builder = client_builder.add_root_certificate(ca.clone());
            }
        };

        if let Some(c) = &value.cert {
            client_builder = client_builder.identity(c.clone());
        };

        for p in &value.proxies {
            client_builder = client_builder.proxy(p.clone());
        }

        // Turn off reqwest's redirect handler since we do it with more granular control
        // in Client.
        client_builder = client_builder.redirect(reqwest::redirect::Policy::none());
        client_builder = client_builder.cookie_store(false);
        client_builder
    }
}

#[derive(Clone)]
pub struct Transport {
    client: reqwest::Client,
    pub config: TransportConfig,
    semaphore: Option<Arc<Semaphore>>,
}

impl Default for Transport {
    fn default() -> Self {
        let config = TransportConfig::default();
        Self::new(config).expect("Failed to build HTTP client")
    }
}

impl Transport {
    pub fn new(config: TransportConfig) -> Result<Self, RqxCoreError> {
        let semaphore = config
            .pool_config
            .max_connections
            .map(|mc| Arc::new(Semaphore::new(mc as usize)));

        let client_builder = reqwest::ClientBuilder::from(&config);
        let client = client_builder.build()?;

        Ok(Self {
            client,
            semaphore,
            config,
        })
    }

    /// Error left unmapped so the retry loop can classify it.
    pub(crate) async fn execute(
        &self,
        request: reqwest::Request,
    ) -> Result<reqwest::Response, reqwest::Error> {
        let _permit = match self.semaphore.as_ref() {
            // acquire only fails on a closed semaphore; ours is never closed.
            Some(sem) => Some(
                sem.acquire()
                    .await
                    .expect("connection semaphore is never closed"),
            ),
            None => None,
        };
        self.client.execute(request).await
    }
}
