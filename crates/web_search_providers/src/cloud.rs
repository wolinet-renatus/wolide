use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, anyhow};
use client::{Client, UserStore};
use cloud_llm_client::{WebSearchResponse, WebSearchResult};
use futures::AsyncReadExt as _;
use gpui::{App, AsyncApp, Entity, Task};
use http_client::{AsyncBody, HttpClient as _, Method, StatusCode};
use rand::Rng as _;
use serde::{Deserialize, Serialize};
use web_search::{WebSearchProvider, WebSearchProviderId};

pub const LANGO_WDS_SEARCH_URL: &str = "https://lango.wolinet.com/v1/wds/search";
const LANGO_CREDENTIALS_URL: &str = "https://lango.wolinet.com/v1";
const WOLINET_API_KEY_ENV: &str = "WOLINET_API_KEY";
const WOLINETPESA_URL: &str = "https://wolinetpesa.wolinet.com/";

pub const LANGO_WEB_SEARCH_PROVIDER_ID: &str = "lango.wolinet.com";

pub struct LangoWebSearchProvider {
    client: Arc<Client>,
}

impl LangoWebSearchProvider {
    pub fn new(client: Arc<Client>, _user_store: Entity<UserStore>, _cx: &mut App) -> Self {
        Self { client }
    }
}

#[derive(Serialize)]
struct WdsSearchRequest {
    query: String,
    limit: usize,
}

#[derive(Deserialize)]
struct WdsSearchResponse {
    #[serde(default)]
    results: Vec<WdsSearchItem>,
    #[serde(default)]
    data: Vec<WdsSearchItem>,
}

#[derive(Deserialize)]
struct WdsSearchItem {
    #[serde(default)]
    title: String,
    #[serde(default, alias = "link")]
    url: String,
    #[serde(default, alias = "snippet", alias = "content", alias = "markdown", alias = "description")]
    text: String,
}

impl WebSearchProvider for LangoWebSearchProvider {
    fn id(&self) -> WebSearchProviderId {
        WebSearchProviderId(LANGO_WEB_SEARCH_PROVIDER_ID.into())
    }

    fn search(&self, query: String, cx: &mut App) -> Task<Result<WebSearchResponse>> {
        let client = self.client.clone();
        cx.spawn(async move |cx| perform_wds_search(client, query, cx).await)
    }
}

async fn resolve_lango_api_key(client: &Client, cx: &AsyncApp) -> Result<String> {
    if let Ok(key) = std::env::var(WOLINET_API_KEY_ENV) {
        let trimmed = key.trim().to_string();
        if !trimmed.is_empty() {
            return Ok(trimmed);
        }
    }

    let credentials_provider = client.credentials_provider();
    if let Some((_, secret)) =
        language_model::read_credentials(credentials_provider.as_ref(), LANGO_CREDENTIALS_URL, cx)
            .await?
        && let Ok(key) = std::str::from_utf8(&secret)
    {
        let trimmed = key.trim().to_string();
        if !trimmed.is_empty() {
            return Ok(trimmed);
        }
    }

    Err(anyhow!(
        "Wolinet AI credentials not found. Sign in with WolID or set {WOLINET_API_KEY_ENV} to use Wolinet Deep Search."
    ))
}

async fn perform_wds_search(
    client: Arc<Client>,
    query: String,
    cx: &AsyncApp,
) -> Result<WebSearchResponse> {
    let api_key = resolve_lango_api_key(&client, cx).await?;
    let payload = serde_json::to_string(&WdsSearchRequest { query, limit: 8 })?;
    let http_client = client.http_client();

    let max_attempts = 3usize;
    let mut last_error = None;

    for attempt in 0..max_attempts {
        let request = http_client::Request::builder()
            .method(Method::POST)
            .uri(LANGO_WDS_SEARCH_URL)
            .header("Content-Type", "application/json")
            .header("Authorization", format!("Bearer {api_key}"))
            .body(AsyncBody::from(payload.clone()))?;

        let mut response = http_client.send(request).await?;
        let status = response.status();
        let mut body = String::new();
        response.body_mut().read_to_string(&mut body).await?;

        if status.is_success() {
            let parsed: WdsSearchResponse = serde_json::from_str(&body)?;
            let items = if !parsed.results.is_empty() {
                parsed.results
            } else {
                parsed.data
            };
            let results = items
                .into_iter()
                .filter(|item| !item.url.is_empty())
                .map(|item| WebSearchResult {
                    title: if item.title.is_empty() {
                        item.url.clone()
                    } else {
                        item.title
                    },
                    url: item.url,
                    text: item.text,
                })
                .collect();
            return Ok(WebSearchResponse { results });
        }

        if matches!(
            status,
            StatusCode::TOO_MANY_REQUESTS
                | StatusCode::BAD_GATEWAY
                | StatusCode::SERVICE_UNAVAILABLE
        ) && attempt + 1 < max_attempts
        {
            let base_ms = 400u64 << attempt;
            let jitter_ms = rand::rng().random_range(0..200u64);
            cx.background_executor()
                .timer(Duration::from_millis(base_ms + jitter_ms))
                .await;
            last_error = Some(format!("HTTP {status}: {body}"));
            continue;
        }

        if status == StatusCode::UNAUTHORIZED {
            anyhow::bail!(
                "Wolinet Deep Search unauthorized (401). Please sign in with WolID again or check {WOLINET_API_KEY_ENV}."
            );
        }
        if status == StatusCode::FORBIDDEN {
            anyhow::bail!(
                "Wolinet Deep Search forbidden (403). Your key lacks permission or requires a PRO plan at {WOLINETPESA_URL}."
            );
        }

        anyhow::bail!("Wolinet Deep Search failed ({status}): {body}");
    }

    Err(anyhow!(
        "Wolinet Deep Search failed after retries: {}",
        last_error.unwrap_or_else(|| "unknown error".to_string())
    ))
}
