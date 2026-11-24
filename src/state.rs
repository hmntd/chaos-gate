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
    pub upstream: Arc<String>,
    pub config: Arc<ArcSwap<GatewayConfig>>,
    pub slo: Arc<SloMonitor>,
    pub storage: Storage,
    pub events_tx: broadcast::Sender<GatewayEvent>,
    pub demo: DemoController,
    pub listen_addr: Arc<OnceLock<SocketAddr>>,
}

impl AppState {
    pub fn new(upstream: impl Into<String>) -> Self {
        Self::with_config(upstream, GatewayConfig::default())
    }

    pub fn with_config(upstream: impl Into<String>, config: GatewayConfig) -> Self {
        Self::with_config_and_slo(upstream, config, SloPolicy::default())
    }

    pub fn with_config_and_slo(
        upstream: impl Into<String>,
        config: GatewayConfig,
        slo_policy: SloPolicy,
    ) -> Self {
        let storage = Storage::open_in_memory().expect("failed to open in-memory sqlite");
        Self::with_storage(upstream, config, slo_policy, storage)
    }

    pub fn with_storage(
        upstream: impl Into<String>,
        config: GatewayConfig,
        slo_policy: SloPolicy,
        storage: Storage,
    ) -> Self {
        let (events_tx, _) = broadcast::channel(128);
        Self {
            client: create_client(),
            upstream: Arc::new(upstream.into()),
            config: Arc::new(ArcSwap::from_pointee(config)),
            slo: Arc::new(SloMonitor::new(slo_policy)),
            storage,
            events_tx,
            demo: DemoController::default(),
            listen_addr: Arc::new(OnceLock::new()),
        }
    }

    /// Atomically swaps in a new `GatewayConfig` snapshot without blocking readers.
    pub fn update_config(&self, new_config: GatewayConfig) {
        self.config.store(Arc::new(new_config));
    }
}

pub fn create_client() -> Client<HttpConnector, Body> {
    let connector = HttpConnector::new();
    Client::builder(TokioExecutor::new()).build(connector)
}
