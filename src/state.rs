use std::net::SocketAddr;
use std::sync::{Arc, OnceLock};

use arc_swap::ArcSwap;
use axum::body::Body;
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;
use tokio::sync::broadcast;

use crate::api::GatewayEvent;
use crate::config::GatewayConfig;
use crate::demo::DemoController;
use crate::slo::{SloMonitor, SloPolicy};
use crate::storage::Storage;

#[derive(Clone)]
pub struct AppState {
    pub client: Client<HttpConnector, Body>,
    pub upstream: Arc<ArcSwap<String>>,
    pub config: Arc<ArcSwap<GatewayConfig>>,
    pub slo: Arc<SloMonitor>,
    pub storage: Storage,
    pub events_tx: broadcast::Sender<GatewayEvent>,
    pub demo: DemoController,
    pub listen_addr: Arc<OnceLock<SocketAddr>>,
    pub admin_token: Option<Arc<String>>,
}

impl AppState {
    pub async fn new(upstream: impl Into<String>) -> Self {
        Self::with_config(upstream, GatewayConfig::default()).await
    }

    pub async fn with_config(upstream: impl Into<String>, config: GatewayConfig) -> Self {
        Self::with_config_and_slo(upstream, config, SloPolicy::default()).await
    }

    pub async fn with_config_and_slo(
        upstream: impl Into<String>,
        config: GatewayConfig,
        slo_policy: SloPolicy,
    ) -> Self {
        let storage = Storage::open_in_memory()
            .await
            .expect("failed to open in-memory sqlite");
        Self::with_storage(upstream, config, slo_policy, storage)
    }

    pub fn with_storage(
        upstream: impl Into<String>,
        config: GatewayConfig,
        slo_policy: SloPolicy,
        storage: Storage,
    ) -> Self {
        let (events_tx, _) = broadcast::channel(256);
        Self {
            client: create_client(),
            upstream: Arc::new(ArcSwap::from_pointee(upstream.into())),
            config: Arc::new(ArcSwap::from_pointee(config)),
            slo: Arc::new(SloMonitor::new(slo_policy)),
            storage,
            events_tx,
            demo: DemoController::default(),
            listen_addr: Arc::new(OnceLock::new()),
            admin_token: None,
        }
    }

    pub fn with_admin_token(mut self, token: Option<String>) -> Self {
        self.admin_token = token
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .map(Arc::new);
        self
    }

    /// Atomically swaps in a new `GatewayConfig` snapshot without blocking readers.
    pub fn update_config(&self, new_config: GatewayConfig) {
        self.config.store(Arc::new(new_config));
    }

    /// Atomically swaps the upstream base URL without blocking readers.
    pub fn set_upstream(&self, upstream: impl Into<String>) {
        self.upstream.store(Arc::new(upstream.into()));
    }

    pub fn current_upstream(&self) -> String {
        self.upstream.load().as_ref().clone()
    }
}

pub fn create_client() -> Client<HttpConnector, Body> {
    let connector = HttpConnector::new();
    Client::builder(TokioExecutor::new()).build(connector)
}
