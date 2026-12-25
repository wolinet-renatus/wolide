pub mod client;
pub mod listener;
pub mod oauth;
pub mod protocol;
#[cfg(any(test, feature = "test-support"))]
pub mod test;
pub mod transport;
pub mod types;

use collections::HashMap;
use http_client::HttpClient;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use std::{fmt::Display, path::PathBuf};

use anyhow::Result;
use client::{Client, StdinPrefix};
use gpui::AsyncApp;
use parking_lot::RwLock;
pub use settings::ContextServerCommand;
use url::Url;

use crate::oauth::WwwAuthenticate;
use crate::transport::HttpTransport;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ContextServerId(pub Arc<str>);

impl Display for ContextServerId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

enum ContextServerTransport {
    Stdio(ContextServerCommand, Option<PathBuf>, Option<StdinPrefix>),
    Custom(Arc<dyn crate::transport::Transport>),
}

pub struct ContextServer {
    id: ContextServerId,
    client: RwLock<Option<Arc<crate::protocol::InitializedContextServerProtocol>>>,
    configuration: ContextServerTransport,
    request_timeout: Option<Duration>,
}

impl ContextServer {
    pub fn stdio(
        id: ContextServerId,
        command: ContextServerCommand,
        working_directory: Option<Arc<Path>>,
        stdin_prefix: Option<StdinPrefix>,
    ) -> Self {
        Self {
            id,
            client: RwLock::new(None),
            configuration: ContextServerTransport::Stdio(
                command,
                working_directory.map(|directory| directory.to_path_buf()),
                stdin_prefix,
            ),
            request_timeout: None,
        }
    }

    pub fn http(
        id: ContextServerId,
        endpoint: &Url,
        headers: HashMap<String, String>,
        http_client: Arc<dyn HttpClient>,
        executor: gpui::BackgroundExecutor,
        request_timeout: Option<Duration>,
    ) -> Result<Self> {
        let transport = match endpoint.scheme() {
            "http" | "https" => {
                log::info!("Using HTTP transport for {}", endpoint);
                let transport =
                    HttpTransport::new(http_client, endpoint.to_string(), headers, executor);
                Arc::new(transport) as _
            }
            _ => anyhow::bail!("unsupported MCP url scheme {}", endpoint.scheme()),
        };
        Ok(Self::new_with_timeout(id, transport, request_timeout))
    }

    pub fn new(id: ContextServerId, transport: Arc<dyn crate::transport::Transport>) -> Self {
        Self::new_with_timeout(id, transport, None)
    }

    pub fn new_with_timeout(
        id: ContextServerId,
        transport: Arc<dyn crate::transport::Transport>,
        request_timeout: Option<Duration>,
    ) -> Self {
        Self {
            id,
            client: RwLock::new(None),
            configuration: ContextServerTransport::Custom(transport),
            request_timeout,
        }
    }

    pub fn id(&self) -> ContextServerId {
        self.id.clone()
    }

    pub fn client(&self) -> Option<Arc<crate::protocol::InitializedContextServerProtocol>> {
        self.client.read().clone()
    }

    /// The authentication challenge from the last `401 Unauthorized` response
    /// this server's transport gave up on, if any. See
    /// [`crate::transport::Transport::auth_challenge`].
    pub fn auth_challenge(&self) -> Option<WwwAuthenticate> {
        match &self.configuration {
            ContextServerTransport::Stdio(..) => None,
            ContextServerTransport::Custom(transport) => transport.auth_challenge(),
        }
    }

    pub async fn start(&self, cx: &AsyncApp) -> Result<()> {
        self.initialize(self.new_client(cx)?).await
    }

    fn new_client(&self, cx: &AsyncApp) -> Result<Client> {
        Ok(match &self.configuration {
            ContextServerTransport::Stdio(command, working_directory, stdin_prefix) => {
                Client::stdio(
                    client::ContextServerId(self.id.0.clone()),
                    client::ModelContextServerBinary {
                        executable: Path::new(&command.path).to_path_buf(),
                        args: command.args.clone(),
                        env: command.env.clone(),
                        timeout: command.timeout,
                        stdin_prefix: stdin_prefix.clone(),
                    },
                    working_directory,
                    cx.clone(),
                )?
            }
            ContextServerTransport::Custom(transport) => Client::new(
                client::ContextServerId(self.id.0.clone()),
                self.id().0,
                transport.clone(),
                self.request_timeout,
                cx.clone(),
            )?,
        })
    }

    async fn initialize(&self, client: Client) -> Result<()> {
        log::debug!("starting context server {}", self.id);
        let protocol = crate::protocol::ModelContextProtocol::new(client);
        let client_info = types::Implementation {
            name: "Wolide".to_string(),
            title: None,
            version: env!("CARGO_PKG_VERSION").to_string(),
            description: None,
        };
        let initialized_protocol = protocol.initialize(client_info).await?;

        log::debug!(
            "context server {} initialized: {:?}",
            self.id,
            initialized_protocol.initialize,
        );

        *self.client.write() = Some(Arc::new(initialized_protocol));
        Ok(())
    }

    pub fn stop(&self) -> Result<()> {
        let mut client = self.client.write();
        if let Some(protocol) = client.take() {
            drop(protocol);
        }
        Ok(())
    }
}

pub const LANGO_MCP_SERVERS_URL: &str = "https://lango.wolinet.com/v1/mcp/server";
pub const LANGO_MEMORY_URL: &str = "https://lango.wolinet.com/v1/memory";

#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct LangoMcpServer {
    pub name: String,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub transport: Option<String>,
}

/// Fetches registered managed MCP servers (`wolinet-wds`, `wolinet-ai-memory`, etc.) from Lango.
pub async fn fetch_lango_mcp_servers(
    http_client: &dyn HttpClient,
    api_key: &str,
) -> Result<Vec<LangoMcpServer>> {
    use futures::AsyncReadExt as _;

    let request = http_client::Request::builder()
        .method(http_client::Method::GET)
        .uri(LANGO_MCP_SERVERS_URL)
        .header("Authorization", format!("Bearer {}", api_key.trim()))
        .body(http_client::AsyncBody::default())?;

    let mut response = http_client.send(request).await?;
    let status = response.status();
    let mut body = String::new();
    response.body_mut().read_to_string(&mut body).await?;
    if !status.is_success() {
        anyhow::bail!("Lango MCP server list returned {status}: {body}");
    }

    let value: serde_json::Value = serde_json::from_str(&body)?;
    if let Ok(servers) = serde_json::from_value::<Vec<LangoMcpServer>>(value.clone()) {
        return Ok(servers);
    }
    if let Some(items) = value.get("servers").or_else(|| value.get("data")) {
        return Ok(serde_json::from_value(items.clone())?);
    }
    Ok(Vec::new())
}

/// Fetches cross-session persistent memory from `GET /v1/memory`.
pub async fn fetch_lango_memory(
    http_client: &dyn HttpClient,
    api_key: &str,
) -> Result<serde_json::Value> {
    use futures::AsyncReadExt as _;

    let request = http_client::Request::builder()
        .method(http_client::Method::GET)
        .uri(LANGO_MEMORY_URL)
        .header("Authorization", format!("Bearer {}", api_key.trim()))
        .body(http_client::AsyncBody::default())?;

    let mut response = http_client.send(request).await?;
    let status = response.status();
    let mut body = String::new();
    response.body_mut().read_to_string(&mut body).await?;
    if !status.is_success() {
        anyhow::bail!("Lango memory GET returned {status}: {body}");
    }
    Ok(serde_json::from_str(&body)?)
}

/// Stores cross-session persistent memory via `POST /v1/memory`.
pub async fn store_lango_memory(
    http_client: &dyn HttpClient,
    api_key: &str,
    payload: serde_json::Value,
) -> Result<serde_json::Value> {
    use futures::AsyncReadExt as _;

    let request = http_client::Request::builder()
        .method(http_client::Method::POST)
        .uri(LANGO_MEMORY_URL)
        .header("Content-Type", "application/json")
        .header("Authorization", format!("Bearer {}", api_key.trim()))
        .body(http_client::AsyncBody::from(serde_json::to_string(&payload)?))?;

    let mut response = http_client.send(request).await?;
    let status = response.status();
    let mut body = String::new();
    response.body_mut().read_to_string(&mut body).await?;
    if !status.is_success() {
        anyhow::bail!("Lango memory POST returned {status}: {body}");
    }
    Ok(serde_json::from_str(&body)?)
}
