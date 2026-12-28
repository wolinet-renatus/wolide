use anyhow::{Context as _, Result, anyhow};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use credentials_provider::CredentialsProvider;
use futures::{AsyncReadExt as _, FutureExt as _, StreamExt as _, future::BoxFuture};
use gpui::{
    AnyElement, App, AppContext as _, AsyncApp, Context, Entity, Subscription, Task, prelude::*,
};
use http_client::{AsyncBody, CustomHeaders, HttpClient, Method, Request};
use language_model::chat_completion::{ChatCompletionEventMapper, ResponseStreamEvent};
use language_model::{
    ApiKeyState, AuthenticateError, EnvVar, IconOrSvg, InlineDescription, InlineProviderSettings,
    LanguageModel, LanguageModelClient, LanguageModelCompletionError,
    LanguageModelCompletionStream, LanguageModelId, LanguageModelName, LanguageModelProvider,
    LanguageModelProviderId, LanguageModelProviderName, LanguageModelProviderState,
    LanguageModelRegistry, LanguageModelRequest, LanguageModelToolChoiceSupport, ModelRateLimiters,
    PromptCompactionStrategy, ProviderSettingsView, RateLimiter, env_var, unavailable_error,
};
use rand::RngCore as _;
use serde::Deserialize;
use sha2::{Digest as _, Sha256};
use std::io::{Read as _, Write as _};
use std::net::TcpListener;
use std::sync::{Arc, LazyLock};
use std::time::Duration;
use ui::{Button, ButtonStyle, ConfiguredApiCard, IconName, Label, LabelSize, prelude::*};
use url::Url;
use util::ResultExt as _;

use crate::provider::lango_chat::{LangoChatRequest, into_lango_request, stream_lango_completion};

pub const WOLID_ISSUER_URL: &str = "https://id.wolinet.com";
pub const WOLID_AUTHORIZE_URL: &str = "https://id.wolinet.com/oauth/v2/authorize";
pub const WOLID_TOKEN_URL: &str = "https://id.wolinet.com/oauth/v2/token";
pub const WOLID_USERINFO_URL: &str = "https://id.wolinet.com/oidc/v1/userinfo";
pub const WOLID_CLIENT_ID: &str = "405277968252921729";
pub const WOLID_BRIDGE_REDIRECT_URI: &str = "https://wolide.wolinet.com/auth/callback";
pub const WOLID_BRIDGE_EXCHANGE_URL: &str = "https://wolide.wolinet.com/api/wolid/exchange";

pub const WOLINETPESA_URL: &str = "https://wolinetpesa.wolinet.com";
pub const WOLINEX_URL: &str = "https://wolinex.wolinet.com";
pub const WOLINET_DOCS_URL: &str = "https://docs.wolinet.com";
pub const WOLINET_DEV_CONSOLE_URL: &str = "https://dev.wolinet.com/";

pub const LANGO_BASE_URL: &str = "https://lango.wolinet.com";
pub const LANGO_API_URL: &str = "https://lango.wolinet.com/v1";
pub const LANGO_HEALTH_URL: &str = "https://lango.wolinet.com/health/liveliness";
pub const LANGO_AUTH_BROWSER_URL: &str = "https://dev.wolinet.com/";
pub const LANGO_SKILLS_URL: &str = "https://lango.wolinet.com/skill-hub/skills";
pub const LANGO_AGENTS_URL: &str = "https://lango.wolinet.com/v1/wolinet-agents";
pub const LANGO_MCP_SERVERS_URL: &str = "https://lango.wolinet.com/v1/mcp/server";
pub const LANGO_WDS_SEARCH_URL: &str = "https://lango.wolinet.com/v1/wds/search";
pub const LANGO_WDS_FETCH_URL: &str = "https://lango.wolinet.com/v1/wds/fetch";
pub const LANGO_WDS_SCREENSHOT_URL: &str = "https://lango.wolinet.com/v1/wds/screenshot";
pub const LANGO_EMBEDDINGS_URL: &str = "https://lango.wolinet.com/v1/embeddings";
pub const LANGO_FILES_URL: &str = "https://lango.wolinet.com/v1/files";
pub const LANGO_DAILY_ACTIVITY_URL: &str = "https://lango.wolinet.com/user/daily/activity";

const DEFAULT_MAX_CONTEXT_TOKENS: u64 = 1_000_000;
const DEFAULT_MAX_OUTPUT_TOKENS: u64 = 131_072;

const PROVIDER_ID: LanguageModelProviderId = LanguageModelProviderId::new("wolinet");
const PROVIDER_NAME: LanguageModelProviderName = LanguageModelProviderName::new("Wolinet AI");
const API_KEY_ENV_VAR_NAME: &str = "WOLINET_API_KEY";
static API_KEY_ENV_VAR: LazyLock<EnvVar> = env_var!(API_KEY_ENV_VAR_NAME);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PkcePair {
    pub code_verifier: String,
    pub code_challenge: String,
    pub state: String,
}

pub fn generate_pkce_pair() -> PkcePair {
    let mut verifier_bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut verifier_bytes);
    let code_verifier = URL_SAFE_NO_PAD.encode(verifier_bytes);

    let challenge_hash = Sha256::digest(code_verifier.as_bytes());
    let code_challenge = URL_SAFE_NO_PAD.encode(challenge_hash);

    let mut state_bytes = [0u8; 16];
    rand::rng().fill_bytes(&mut state_bytes);
    let state = URL_SAFE_NO_PAD.encode(state_bytes);

    PkcePair {
        code_verifier,
        code_challenge,
        state,
    }
}

pub fn build_wolid_authorize_url(
    redirect_uri: &str,
    code_challenge: &str,
    state: &str,
) -> Result<String> {
    let mut url = Url::parse(WOLID_AUTHORIZE_URL)?;
    url.query_pairs_mut()
        .append_pair("client_id", WOLID_CLIENT_ID)
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("response_type", "code")
        .append_pair("scope", "openid profile email offline_access")
        .append_pair("code_challenge", code_challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("state", state);
    Ok(url.into())
}

pub fn parse_loopback_callback_request(request_line: &str, expected_state: &str) -> Result<String> {
    let path = request_line
        .split_whitespace()
        .nth(1)
        .ok_or_else(|| anyhow!("malformed HTTP callback request"))?;
    let parsed = Url::parse(&format!("http://127.0.0.1{path}"))
        .context("failed to parse loopback callback URL")?;

    let mut code: Option<String> = None;
    let mut state: Option<String> = None;
    let mut error: Option<String> = None;
    let mut error_description: Option<String> = None;

    for (k, v) in parsed.query_pairs() {
        match k.as_ref() {
            "code" => code = Some(v.into_owned()),
            "state" => state = Some(v.into_owned()),
            "error" => error = Some(v.into_owned()),
            "error_description" => error_description = Some(v.into_owned()),
            _ => {}
        }
    }

    if let Some(err) = error {
        let desc = error_description.unwrap_or_default();
        return Err(anyhow!("WolID authorization error ({err}): {desc}"));
    }

    let state = state.ok_or_else(|| anyhow!("missing OAuth state parameter"))?;
    if state != expected_state {
        return Err(anyhow!("WolID OAuth state mismatch"));
    }

    code.filter(|c| !c.is_empty())
        .ok_or_else(|| anyhow!("missing authorization code"))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WolidSession {
    pub sub: String,
    pub wuid: String,
    pub email: Option<String>,
    pub name: Option<String>,
}

#[derive(Deserialize)]
struct WolidTokenResponse {
    access_token: String,
}

#[derive(Deserialize)]
struct WolidUserinfoResponse {
    sub: String,
    #[serde(default)]
    wusr_id: Option<String>,
    #[serde(default)]
    email: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    preferred_username: Option<String>,
}

#[derive(Deserialize)]
struct BridgeExchangeResponse {
    #[serde(default)]
    #[allow(dead_code)]
    access_token: Option<String>,
    #[serde(default)]
    lango_api_key: Option<String>,
    #[serde(default)]
    lango_provision_error: Option<String>,
    #[serde(default)]
    userinfo: Option<WolidUserinfoResponse>,
}

async fn exchange_wolid_code(
    http_client: &dyn HttpClient,
    redirect_uri: &str,
    code: &str,
    code_verifier: &str,
) -> Result<(String, WolidSession)> {
    // 1. If a local runtime `WOLID_CLIENT_SECRET` env var is provided (never committed
    //    to Git), exchange directly against `id.wolinet.com`.
    // 2. Otherwise, when using the hosted `wolide.wolinet.com/auth/callback` bridge,
    //    delegate the token exchange to `https://wolide.wolinet.com/api/wolid/exchange`
    //    where the client secret lives securely as a Cloudflare Worker secret.
    // 3. Fallback to direct public PKCE exchange against `id.wolinet.com`.
    let local_secret = std::env::var("WOLID_CLIENT_SECRET")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let (access_token, preloaded_userinfo) = if local_secret.is_none()
        && redirect_uri == WOLID_BRIDGE_REDIRECT_URI
    {
        let payload = serde_json::json!({
            "code": code,
            "code_verifier": code_verifier,
            "redirect_uri": redirect_uri,
        });
        let bridge_req = Request::builder()
            .method(Method::POST)
            .uri(WOLID_BRIDGE_EXCHANGE_URL)
            .header("Content-Type", "application/json")
            .body(AsyncBody::from(payload.to_string()))?;
        let mut bridge_resp = http_client
            .send(bridge_req)
            .await
            .context("failed to contact wolide.wolinet.com/api/wolid/exchange")?;
        let bridge_status = bridge_resp.status();
        let mut bridge_body = String::new();
        bridge_resp
            .body_mut()
            .read_to_string(&mut bridge_body)
            .await?;
        if bridge_status.is_success() {
            let parsed: BridgeExchangeResponse = serde_json::from_str(&bridge_body)
                .context("failed to parse Wolide auth bridge response")?;
            if let Some(err) = parsed.lango_provision_error.as_deref() {
                log::warn!("Wolide auth bridge Lango provisioning error: {err}");
            }
            let api_key = match parsed.lango_api_key.filter(|k| !k.trim().is_empty()) {
                Some(key) => key,
                None => {
                    let detail = parsed
                        .lango_provision_error
                        .unwrap_or_else(|| "no Lango API key returned by auth bridge".to_string());
                    return Err(anyhow!(
                        "WolID sign-in succeeded, but Lango API key provisioning failed: {detail}"
                    ));
                }
            };
            (api_key, parsed.userinfo)
        } else {
            return Err(anyhow!(
                "Wolide auth bridge failed (HTTP {bridge_status}): {bridge_body}. Deploy website/ to wolide.wolinet.com with WOLID_CLIENT_SECRET configured."
            ));
        }
    } else {
        let mut form_pairs: Vec<(&str, &str)> = vec![
            ("grant_type", "authorization_code"),
            ("client_id", WOLID_CLIENT_ID),
            ("code", code),
            ("redirect_uri", redirect_uri),
            ("code_verifier", code_verifier),
        ];
        if let Some(secret) = local_secret.as_deref() {
            form_pairs.push(("client_secret", secret));
        }
        let form_body = serde_urlencoded::to_string(&form_pairs)?;

        let token_request = Request::builder()
            .method(Method::POST)
            .uri(WOLID_TOKEN_URL)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(AsyncBody::from(form_body))?;

        let mut token_resp = http_client
            .send(token_request)
            .await
            .context("failed to contact id.wolinet.com token endpoint")?;
        let token_status = token_resp.status();
        let mut token_body = String::new();
        token_resp
            .body_mut()
            .read_to_string(&mut token_body)
            .await?;
        if !token_status.is_success() {
            return Err(anyhow!(
                "WolID token exchange failed (HTTP {token_status}): {token_body}"
            ));
        }

        let tokens: WolidTokenResponse =
            serde_json::from_str(&token_body).context("failed to parse WolID token response")?;
        (tokens.access_token, None)
    };

    let info = if let Some(info) = preloaded_userinfo {
        info
    } else {
        let userinfo_request = Request::builder()
            .method(Method::GET)
            .uri(WOLID_USERINFO_URL)
            .header("Authorization", format!("Bearer {}", access_token))
            .body(AsyncBody::default())?;

        let mut userinfo_resp = http_client
            .send(userinfo_request)
            .await
            .context("failed to contact id.wolinet.com userinfo endpoint")?;
        let userinfo_status = userinfo_resp.status();
        let mut userinfo_body = String::new();
        userinfo_resp
            .body_mut()
            .read_to_string(&mut userinfo_body)
            .await?;
        if !userinfo_status.is_success() {
            return Err(anyhow!(
                "WolID userinfo failed (HTTP {userinfo_status}): {userinfo_body}"
            ));
        }

        serde_json::from_str(&userinfo_body).context("failed to parse WolID userinfo")?
    };

    let wuid = info
        .wusr_id
        .filter(|id| !id.is_empty())
        .unwrap_or_else(|| format!("wol_u_{}", info.sub));
    let display_name = info.name.or(info.preferred_username);

    Ok((
        access_token,
        WolidSession {
            sub: info.sub,
            wuid,
            email: info.email,
            name: display_name,
        },
    ))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WolinetModelDescriptor {
    pub id: String,
    pub display_name: String,
    pub max_tokens: u64,
    pub max_output_tokens: u64,
    pub supports_tools: bool,
    pub supports_images: bool,
    pub is_agent: bool,
}

fn humanize_model_identifier(raw: &str, is_agent: bool) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "Wolinet AI".to_string();
    }

    let stripped = trimmed
        .strip_prefix("agent_wl_")
        .or_else(|| trimmed.strip_prefix("agent-wl-"))
        .unwrap_or(trimmed);
    let was_agent_prefix = stripped.len() != trimmed.len();

    let mut words: Vec<String> = Vec::new();
    for token in stripped.split(|c: char| c == '_' || c == '-' || c.is_whitespace()) {
        if token.is_empty() {
            continue;
        }
        let lower = token.to_ascii_lowercase();
        let word = match lower.as_str() {
            "wl" => "Wolinet".to_string(),
            "ai" => "AI".to_string(),
            "fin" => "Finance".to_string(),
            "pro" => "Pro".to_string(),
            "max" => "Max".to_string(),
            "ui" => "UI".to_string(),
            "ux" => "UX".to_string(),
            "api" => "API".to_string(),
            "sql" => "SQL".to_string(),
            _ if token
                .chars()
                .all(|c| c.is_ascii_digit() || c == 'b' || c == 'B')
                && token.chars().any(|c| c.is_ascii_digit()) =>
            {
                token.to_ascii_uppercase()
            }
            _ => {
                let mut chars = token.chars();
                match chars.next() {
                    Some(first) => {
                        let rest = chars.as_str();
                        if rest.chars().any(|c| c.is_uppercase()) {
                            format!("{}{}", first.to_uppercase(), rest)
                        } else {
                            format!("{}{}", first.to_uppercase(), rest.to_lowercase())
                        }
                    }
                    None => String::new(),
                }
            }
        };
        if !word.is_empty() {
            words.push(word);
        }
    }

    if was_agent_prefix
        && !words
            .first()
            .is_some_and(|w| w.eq_ignore_ascii_case("wolinet") || w.eq_ignore_ascii_case("wolinex"))
    {
        words.insert(0, "Wolinet".to_string());
    }
    if (is_agent || was_agent_prefix)
        && !words
            .last()
            .is_some_and(|w| w.eq_ignore_ascii_case("agent"))
    {
        words.push("Agent".to_string());
    }

    words.join(" ")
}

fn format_model_display_name(
    id: &str,
    display_name: Option<&str>,
    name: Option<&str>,
    is_agent: bool,
) -> String {
    for candidate in [display_name, name].into_iter().flatten() {
        let trimmed = candidate.trim();
        if !trimmed.is_empty() && !trimmed.contains('_') {
            return trimmed.to_string();
        }
        if !trimmed.is_empty() {
            return humanize_model_identifier(trimmed, is_agent);
        }
    }
    if id.contains('_') || id.starts_with("agent-") {
        humanize_model_identifier(id, is_agent)
    } else {
        id.trim().to_string()
    }
}

fn is_agent_entry(entry: &ModelEntry) -> bool {
    if entry.is_agent == Some(true) {
        return true;
    }
    if let Some(mode) = entry.mode.as_deref() {
        if mode.trim().eq_ignore_ascii_case("agent") {
            return true;
        }
    }
    let lower_id = entry.id.trim().to_ascii_lowercase();
    lower_id.starts_with("agent_wl_")
        || lower_id.starts_with("agent-")
        || lower_id.starts_with("agent_")
}

fn is_chat_capable_model(entry: &ModelEntry) -> bool {
    // Keep specialist agents out of the LLM model dropdown — agents are fetched
    // dynamically from `/v1/wolinet-agents` and rendered in the dedicated Agents grid.
    if is_agent_entry(entry) {
        return false;
    }

    if let Some(mode) = entry.mode.as_deref() {
        let m = mode.trim().to_ascii_lowercase();
        if matches!(
            m.as_str(),
            "embedding"
                | "embeddings"
                | "image_generation"
                | "image"
                | "video_generation"
                | "video"
                | "audio_speech"
                | "audio_transcription"
                | "audio"
                | "rerank"
                | "ocr"
        ) {
            return false;
        }
    }

    if !entry.supported_endpoints.is_empty() {
        let supports_chat = entry.supported_endpoints.iter().any(|ep| {
            let e = ep.trim().to_ascii_lowercase();
            e.contains("/chat/completions") || e.contains("/responses") || e.contains("/messages")
        });
        if !supports_chat {
            return false;
        }
    }

    let lower_id = entry.id.to_ascii_lowercase();
    if entry.mode.is_none()
        && entry.supported_endpoints.is_empty()
        && (lower_id.contains("embed")
            || lower_id.contains("image")
            || lower_id.contains("video")
            || lower_id.contains("transcribe")
            || lower_id.contains("sauti")
            || lower_id.contains("audio")
            || lower_id.contains("voice"))
    {
        return false;
    }

    true
}

impl WolinetModelDescriptor {
    fn from_entry(entry: ModelEntry) -> Self {
        let is_agent = entry
            .is_agent
            .unwrap_or_else(|| entry.id.starts_with("agent_wl_") || entry.id.starts_with("agent-"));
        let display_name = format_model_display_name(
            &entry.id,
            entry.display_name.as_deref(),
            entry.name.as_deref(),
            is_agent,
        );
        Self {
            id: entry.id,
            display_name,
            max_tokens: entry.max_tokens.unwrap_or(DEFAULT_MAX_CONTEXT_TOKENS),
            max_output_tokens: entry.max_output_tokens.unwrap_or(DEFAULT_MAX_OUTPUT_TOKENS),
            // Every chat-capable Wolinet model routed through Lango supports tool calling
            // (including `terminal`, file tools, skills, and MCP). Never drop tool access
            // due to an omitted or stale metadata flag.
            supports_tools: true,
            supports_images: entry.supports_images.unwrap_or(true),
            is_agent,
        }
    }
}

#[derive(Deserialize)]
struct ModelsResponse {
    data: Vec<ModelEntry>,
}

#[derive(Deserialize)]
struct ModelEntry {
    id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    mode: Option<String>,
    #[serde(default)]
    is_agent: Option<bool>,
    #[serde(default)]
    supported_endpoints: Vec<String>,
    #[serde(default, alias = "context_window", alias = "max_input_tokens")]
    max_tokens: Option<u64>,
    #[serde(default)]
    max_output_tokens: Option<u64>,
    #[serde(default)]
    #[allow(dead_code)]
    supports_tools: Option<bool>,
    #[serde(default)]
    supports_images: Option<bool>,
}

fn normalize_lango_models(entries: Vec<ModelEntry>) -> Vec<WolinetModelDescriptor> {
    let mut seen_ids = std::collections::HashSet::new();
    let mut seen_names = std::collections::HashSet::new();
    let mut models = Vec::new();

    for entry in entries {
        if entry.id.trim().is_empty() || !is_chat_capable_model(&entry) {
            continue;
        }
        let id_key = entry.id.trim().to_ascii_lowercase();
        if !seen_ids.insert(id_key) {
            continue;
        }
        let descriptor = WolinetModelDescriptor::from_entry(entry);
        let name_key = descriptor.display_name.to_ascii_lowercase();
        if !seen_names.insert(name_key) {
            continue;
        }
        models.push(descriptor);
    }

    // Preserve Lango's dynamic backend ordering for real chat/coding LLM models only.
    models
}

#[derive(Deserialize)]
struct RawWolinetAgent {
    #[serde(default, alias = "id")]
    agent_id: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default, alias = "model")]
    model_id: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    system_prompt: Option<String>,
    #[serde(default)]
    category: Option<String>,
}

fn parse_wolinet_agents_payload(
    value: serde_json::Value,
) -> Vec<language_model::WolinetAgentDescriptor> {
    let raw_list = value
        .get("agents")
        .and_then(|v| v.as_array())
        .or_else(|| value.get("templates").and_then(|v| v.as_array()))
        .or_else(|| value.get("data").and_then(|v| v.as_array()))
        .or_else(|| value.as_array())
        .cloned()
        .unwrap_or_default();

    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for item in raw_list {
        let Ok(raw) = serde_json::from_value::<RawWolinetAgent>(item) else {
            continue;
        };
        let Some(agent_id) = raw
            .agent_id
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        if !seen.insert(agent_id.to_ascii_lowercase()) {
            continue;
        }
        let name = raw
            .name
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| humanize_model_identifier(&agent_id, true));
        out.push(language_model::WolinetAgentDescriptor {
            agent_id,
            name,
            model_id: raw
                .model_id
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            description: raw
                .description
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            system_prompt: raw
                .system_prompt
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            category: raw
                .category
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
        });
    }
    out
}

async fn fetch_live_wolinet_agents(
    http_client: &dyn HttpClient,
    api_key: &str,
) -> Result<Vec<language_model::WolinetAgentDescriptor>> {
    let primary = lango_list_agents(http_client, api_key).await;
    let mut agents = match primary {
        Ok(val) => parse_wolinet_agents_payload(val),
        Err(err) => {
            log::debug!("GET /v1/wolinet-agents failed: {err:#}");
            Vec::new()
        }
    };

    if agents.is_empty() {
        let templates_url = format!("{LANGO_AGENTS_URL}/templates");
        if let Ok(val) =
            lango_http_json(http_client, Method::GET, &templates_url, api_key, None).await
        {
            agents = parse_wolinet_agents_payload(val);
        }
    }

    Ok(agents)
}

async fn fetch_assigned_models(
    http_client: &dyn HttpClient,
    api_key: &str,
) -> Result<Vec<WolinetModelDescriptor>> {
    let url = format!("{LANGO_API_URL}/models");
    let request = Request::builder()
        .method(Method::GET)
        .uri(&url)
        .header("Authorization", format!("Bearer {api_key}"))
        .header("Content-Type", "application/json")
        .body(AsyncBody::default())
        .context("failed to build Lango /v1/models request")?;

    let mut response = http_client
        .send(request)
        .await
        .context("failed to contact lango.wolinet.com/v1/models")?;

    let status = response.status();
    let mut body = String::new();
    response
        .body_mut()
        .read_to_string(&mut body)
        .await
        .context("failed to read Lango /v1/models response")?;

    if !status.is_success() {
        return Err(anyhow!("Lango /v1/models returned HTTP {status}: {body}"));
    }

    let parsed: ModelsResponse =
        serde_json::from_str(&body).context("failed to parse Lango /v1/models JSON")?;

    Ok(normalize_lango_models(parsed.data))
}

pub async fn check_lango_health(http_client: &dyn HttpClient) -> Result<bool> {
    let request = Request::builder()
        .method(Method::GET)
        .uri(LANGO_HEALTH_URL)
        .body(AsyncBody::default())
        .context("failed to build Lango health request")?;

    let response = http_client
        .send(request)
        .await
        .context("failed to contact lango.wolinet.com/health/liveliness")?;

    Ok(response.status().is_success())
}

pub struct State {
    api_key_state: ApiKeyState,
    credentials_provider: Arc<dyn CredentialsProvider>,
    http_client: Arc<dyn HttpClient>,
    available_models: Vec<WolinetModelDescriptor>,
    fetch_models_task: Option<Task<()>>,
    last_fetch_models_error: Option<String>,
    wolid_session: Option<WolidSession>,
    wolid_login_task: Option<Task<()>>,
    wolid_login_in_progress: bool,
    wolid_login_error: Option<String>,
}

impl State {
    fn is_authenticated(&self) -> bool {
        self.api_key_state.has_key()
    }

    fn set_api_key(&mut self, api_key: Option<String>, cx: &mut Context<Self>) -> Task<Result<()>> {
        let credentials_provider = self.credentials_provider.clone();
        let task = self.api_key_state.store(
            LANGO_API_URL.into(),
            api_key,
            |this| &mut this.api_key_state,
            credentials_provider,
            cx,
        );

        cx.spawn(async move |this, cx| {
            task.await?;
            this.update(cx, |this, cx| {
                cx.notify();
                this.restart_fetch_models_task(cx);
            })
            .log_err();
            Ok(())
        })
    }

    fn authenticate(&mut self, cx: &mut Context<Self>) -> Task<Result<(), AuthenticateError>> {
        let credentials_provider = self.credentials_provider.clone();
        let task = self.api_key_state.load_if_needed(
            LANGO_API_URL.into(),
            |this| &mut this.api_key_state,
            credentials_provider,
            cx,
        );

        cx.spawn(async move |this, cx| {
            let _ = task.await;
            let mut is_authed = false;
            this.update(cx, |this, cx| {
                is_authed = this.is_authenticated();
                if is_authed {
                    this.restart_fetch_models_task(cx);
                } else {
                    log::info!("WolID credentials not found in keychain; launching PKCE login");
                    this.start_wolid_pkce_login(cx);
                }
            })
            .log_err();
            if is_authed {
                Ok(())
            } else {
                Err(AuthenticateError::CredentialsNotFound)
            }
        })
    }

    fn sign_out_wolid(&mut self, cx: &mut Context<Self>) {
        self.wolid_session = None;
        self.wolid_login_error = None;
        self.wolid_login_in_progress = false;
        self.wolid_login_task = None;
        self.available_models.clear();
        language_model::clear_live_wolinet_agents();
        self.set_api_key(None, cx).detach_and_log_err(cx);
        cx.notify();
    }

    fn start_wolid_pkce_login(&mut self, cx: &mut Context<Self>) {
        // Cancel any previous pending login attempt so clicking "Continue with WolID"
        // always opens a fresh browser sign-in flow instead of silently returning.
        self.wolid_login_task = None;
        self.wolid_login_error = None;
        self.wolid_login_in_progress = true;
        cx.notify();

        let pkce = generate_pkce_pair();
        let listener = match TcpListener::bind("127.0.0.1:0") {
            Ok(listener) => listener,
            Err(error) => {
                self.wolid_login_in_progress = false;
                self.wolid_login_error = Some(format!("Failed to bind local callback: {error}"));
                cx.notify();
                return;
            }
        };
        let port = match listener.local_addr() {
            Ok(addr) => addr.port(),
            Err(error) => {
                self.wolid_login_in_progress = false;
                self.wolid_login_error = Some(format!("Failed to read callback port: {error}"));
                cx.notify();
                return;
            }
        };

        let (redirect_uri, state) = match std::env::var("WOLID_REDIRECT_URI").ok().as_deref() {
            Some("loopback") => (
                format!("http://127.0.0.1:{port}/auth/callback"),
                pkce.state.clone(),
            ),
            Some(custom) if !custom.trim().is_empty() => (
                custom.trim().to_string(),
                format!("desktop:{port}:{}", pkce.state),
            ),
            _ => (
                WOLID_BRIDGE_REDIRECT_URI.to_string(),
                format!("desktop:{port}:{}", pkce.state),
            ),
        };
        let auth_url = match build_wolid_authorize_url(&redirect_uri, &pkce.code_challenge, &state)
        {
            Ok(url) => url,
            Err(error) => {
                self.wolid_login_in_progress = false;
                self.wolid_login_error = Some(format!("Failed to build WolID URL: {error}"));
                cx.notify();
                return;
            }
        };

        log::info!(
            "Opening WolID PKCE authorize URL (redirect_uri={redirect_uri}, local_port={port})"
        );
        cx.open_url(&auth_url);

        let expected_state = state;
        let code_rx = cx.background_spawn(async move {
            let _ = listener.set_nonblocking(false);
            let deadline = std::time::Instant::now() + Duration::from_secs(300);
            loop {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                        let mut buf = [0u8; 4096];
                        let n = stream.read(&mut buf).unwrap_or(0);
                        let req = String::from_utf8_lossy(&buf[..n]);
                        let first_line = req.lines().next().unwrap_or("");
                        let result = parse_loopback_callback_request(first_line, &expected_state);
                        let html = if result.is_ok() {
                            "<html><body style='font-family:sans-serif;background:#0b1220;color:#fff;display:flex;align-items:center;justify-content:center;height:100vh;margin:0'><div style='text-align:center'><h2>Signed in to Wolide with WolID</h2><p>You can close this browser tab and return to Wolide.</p></div></body></html>"
                        } else {
                            "<html><body style='font-family:sans-serif;background:#0b1220;color:#ff8a8a;display:flex;align-items:center;justify-content:center;height:100vh;margin:0'><div style='text-align:center'><h2>WolID Sign-In Failed</h2><p>Return to Wolide for details.</p></div></body></html>"
                        };
                        let response = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            html.len(),
                            html
                        );
                        let _ = stream.write_all(response.as_bytes());
                        let _ = stream.flush();
                        return result;
                    }
                    Err(err) if std::time::Instant::now() < deadline => {
                        std::thread::sleep(Duration::from_millis(50));
                        let _ = err;
                    }
                    Err(err) => {
                        return Err(anyhow!("Timed out waiting for WolID callback: {err}"));
                    }
                }
            }
        });

        let http_client = self.http_client.clone();
        self.wolid_login_task = Some(cx.spawn(async move |this, cx| {
            let result = async {
                let code = code_rx.await?;
                exchange_wolid_code(
                    http_client.as_ref(),
                    &redirect_uri,
                    &code,
                    &pkce.code_verifier,
                )
                .await
            }
            .await;

            match result {
                Ok((access_token, session)) => {
                    log::info!(
                        "WolID sign-in succeeded (wuid={}, email={:?})",
                        session.wuid,
                        session.email
                    );
                    this.update(cx, |this, cx| {
                        this.wolid_session = Some(session);
                        this.wolid_login_in_progress = false;
                        this.wolid_login_error = None;
                        this.set_api_key(Some(access_token), cx)
                            .detach_and_log_err(cx);
                        cx.notify();
                    })
                    .log_err();
                }
                Err(error) => {
                    log::error!("WolID sign-in failed: {error:#}");
                    this.update(cx, |this, cx| {
                        this.wolid_login_in_progress = false;
                        this.wolid_login_error = Some(error.to_string());
                        cx.notify();
                    })
                    .log_err();
                }
            }
        }));
    }

    fn restart_fetch_models_task(&mut self, cx: &mut Context<Self>) {
        let Some(api_key) = self.api_key_state.key(LANGO_API_URL) else {
            if let Some(client) = client::Client::try_global(cx) {
                client.telemetry().set_auth_token(None);
            }
            self.fetch_models_task = None;
            self.available_models.clear();
            language_model::clear_live_wolinet_agents();
            cx.notify();
            return;
        };
        if let Some(client) = client::Client::try_global(cx) {
            client.telemetry().set_auth_token(Some(api_key.to_string()));
        }
        let http_client = self.http_client.clone();
        self.fetch_models_task = Some(cx.spawn(async move |this, cx| {
            let (result, agents_result) = futures::future::join(
                fetch_assigned_models(http_client.as_ref(), &api_key),
                fetch_live_wolinet_agents(http_client.as_ref(), &api_key),
            )
            .await;
            if let Ok(agents) = agents_result {
                log::info!(
                    "Loaded {} live Wolinet specialist agents from Lango",
                    agents.len()
                );
                language_model::set_live_wolinet_agents(agents);
            }
            let mut loaded_models = false;
            this.update(cx, |this, cx| match result {
                Ok(models) => {
                    log::info!("Loaded {} Wolinet AI models from Lango", models.len());
                    loaded_models = !models.is_empty();
                    this.available_models = models;
                    this.last_fetch_models_error = None;
                    cx.notify();
                }
                Err(error) => {
                    let msg = error.to_string();
                    log::warn!("failed to refresh Wolinet AI models from Lango: {error:#}");
                    this.last_fetch_models_error = Some(msg.clone());
                    // If the cached credential is rejected with 401 and is not a Lango
                    // virtual key (`sk-...`), clear it so the user is cleanly prompted
                    // to re-authenticate and obtain a provisioned Lango key.
                    if msg.contains("401")
                        && this
                            .api_key_state
                            .key(LANGO_API_URL)
                            .is_some_and(|k| !k.starts_with("sk-"))
                    {
                        log::info!("Clearing non-Lango 401 token from keychain");
                        this.set_api_key(None, cx).detach_and_log_err(cx);
                    }
                    cx.notify();
                }
            })
            .log_err();

            // Automatically select a default Lango model AFTER releasing the mutable borrow
            // on `State` so `provider.default_model(cx)` can read `State` without double-leasing.
            if loaded_models {
                cx.update(|cx| {
                    let registry = LanguageModelRegistry::global(cx);
                    registry.update(cx, |registry, cx| {
                        if registry.default_model().is_none()
                            && let Some(provider) = registry.provider(&PROVIDER_ID)
                            && let Some(default_model) = provider.default_model(cx)
                        {
                            registry.set_default_model(Some(default_model), cx);
                        }
                    });
                });
            }
        }));
    }
}

pub struct WolinetLanguageModelProvider {
    http_client: Arc<dyn HttpClient>,
    state: Entity<State>,
    request_limiters: ModelRateLimiters,
}

impl WolinetLanguageModelProvider {
    pub fn new(
        http_client: Arc<dyn HttpClient>,
        credentials_provider: Arc<dyn CredentialsProvider>,
        cx: &mut App,
    ) -> Self {
        let state = cx.new(|cx| {
            let mut state = State {
                api_key_state: ApiKeyState::new(LANGO_API_URL.into(), API_KEY_ENV_VAR.clone()),
                credentials_provider: credentials_provider.clone(),
                http_client: http_client.clone(),
                available_models: Vec::new(),
                fetch_models_task: None,
                last_fetch_models_error: None,
                wolid_session: None,
                wolid_login_task: None,
                wolid_login_in_progress: false,
                wolid_login_error: None,
            };
            // Silently restore any existing WolID/Lango credential from OS keychain
            // on startup so returning users unlock immediately without re-logging in.
            let load_task = state.api_key_state.load_if_needed(
                LANGO_API_URL.into(),
                |this: &mut State| &mut this.api_key_state,
                credentials_provider,
                cx,
            );
            cx.spawn(async move |this, cx| {
                let _ = load_task.await;
                this.update(cx, |this, cx| {
                    if this.is_authenticated() {
                        this.restart_fetch_models_task(cx);
                    }
                })
                .log_err();
            })
            .detach();
            state
        });

        Self {
            http_client,
            state,
            request_limiters: ModelRateLimiters::default(),
        }
    }

    fn language_model(&self, descriptor: &WolinetModelDescriptor) -> LanguageModel {
        LanguageModel {
            supports_tools: descriptor.supports_tools,
            supports_images: descriptor.supports_images,
            tool_choice_support: LanguageModelToolChoiceSupport {
                auto: descriptor.supports_tools,
                any: descriptor.supports_tools,
                none: true,
            },
            prompt_compaction_strategy: PromptCompactionStrategy::RebuildPrompt,
            supports_streaming_tools: true,
            supports_split_token_display: true,
            // Do not artificially cap output tokens — let Lango and long-horizon models
            // stream their full native output length seamlessly.
            max_output_tokens: None,
            ..LanguageModel::new(
                LanguageModelId::from(descriptor.id.clone()),
                LanguageModelName::from(descriptor.display_name.clone()),
                PROVIDER_ID,
                PROVIDER_NAME,
                format!("wolinet/{}", descriptor.id),
                descriptor.max_tokens,
            )
        }
    }

    fn find_model(
        &self,
        model: &LanguageModel,
        cx: &App,
    ) -> Result<WolinetModelDescriptor, LanguageModelCompletionError> {
        self.state
            .read(cx)
            .available_models
            .iter()
            .find(|descriptor| descriptor.id == model.id.0.as_ref())
            .cloned()
            .ok_or_else(|| unavailable_error(model))
    }

    fn stream_chat_completion(
        &self,
        request_limiter: &RateLimiter,
        request: LangoChatRequest,
        cx: &AsyncApp,
    ) -> BoxFuture<
        'static,
        Result<
            futures::stream::BoxStream<
                'static,
                Result<ResponseStreamEvent, LanguageModelCompletionError>,
            >,
            LanguageModelCompletionError,
        >,
    > {
        let http_client = self.http_client.clone();
        let executor = cx.background_executor().clone();
        let api_key = self
            .state
            .read_with(cx, |state, _cx| state.api_key_state.key(LANGO_API_URL));
        let extra_headers = CustomHeaders::default();

        let future = request_limiter.stream(async move {
            let Some(api_key) = api_key else {
                return Err(LanguageModelCompletionError::NoApiKey {
                    provider: PROVIDER_NAME,
                });
            };
            let response = stream_lango_completion(
                http_client.as_ref(),
                &executor,
                PROVIDER_NAME,
                LANGO_API_URL,
                &api_key,
                request,
                &extra_headers,
            )
            .await?;
            Ok(response)
        });

        async move { Ok(future.await?.boxed()) }.boxed()
    }
}

impl LanguageModelProviderState for WolinetLanguageModelProvider {
    type ObservableEntity = State;

    fn observable_entity(&self) -> Option<Entity<Self::ObservableEntity>> {
        Some(self.state.clone())
    }
}

impl LanguageModelProvider for WolinetLanguageModelProvider {
    fn id(&self) -> LanguageModelProviderId {
        PROVIDER_ID
    }

    fn name(&self) -> LanguageModelProviderName {
        PROVIDER_NAME
    }

    fn icon(&self) -> IconOrSvg {
        IconOrSvg::Icon(IconName::ZedAgent)
    }

    fn default_model(&self, cx: &App) -> Option<LanguageModel> {
        let models = &self.state.read(cx).available_models;
        models
            .iter()
            .find(|model| !model.is_agent)
            .or_else(|| models.first())
            .map(|model| self.language_model(model))
    }

    fn default_fast_model(&self, cx: &App) -> Option<LanguageModel> {
        let models = &self.state.read(cx).available_models;
        models
            .iter()
            .find(|model| !model.is_agent)
            .or_else(|| models.first())
            .map(|model| self.language_model(model))
    }

    fn provided_models(&self, cx: &App) -> Vec<LanguageModel> {
        self.state
            .read(cx)
            .available_models
            .iter()
            .map(|descriptor| self.language_model(descriptor))
            .collect()
    }

    fn is_authenticated(&self, cx: &App) -> bool {
        self.state.read(cx).is_authenticated()
    }

    fn authenticate(&self, cx: &mut App) -> Task<Result<(), AuthenticateError>> {
        self.state.update(cx, |state, cx| state.authenticate(cx))
    }

    fn settings_view(&self, _cx: &mut App) -> Option<ProviderSettingsView> {
        let state = self.state.clone();
        Some(ProviderSettingsView::Inline(InlineProviderSettings {
            title: None,
            description: Some(InlineDescription::Text(
                "Sign in with WolID to unlock Wolinet AI models — zero manual setup required."
                    .into(),
            )),
            create_view: Arc::new(move |window, cx| {
                cx.new(|cx| WolinetConfigurationView::new(state.clone(), window, cx))
                    .into()
            }),
        }))
    }

    fn set_api_key(&self, api_key: Option<String>, cx: &mut App) -> Task<Result<()>> {
        self.state
            .update(cx, |state, cx| state.set_api_key(api_key, cx))
    }
}

struct WolinetConfigurationView {
    state: Entity<State>,
    _subscription: Subscription,
}

impl WolinetConfigurationView {
    fn new(state: Entity<State>, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let subscription = cx.observe(&state, |_, _, cx| cx.notify());
        Self {
            state,
            _subscription: subscription,
        }
    }
}

impl Render for WolinetConfigurationView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (has_key, is_from_env_var, wolid_session, in_progress, login_error) =
            self.state.read_with(cx, |state, _| {
                (
                    state.api_key_state.has_key(),
                    state.api_key_state.is_from_env_var(),
                    state.wolid_session.clone(),
                    state.wolid_login_in_progress,
                    state.wolid_login_error.clone(),
                )
            });

        let state = self.state.clone();
        let wolid_section: AnyElement = if let Some(session) = wolid_session {
            let label = session
                .email
                .or(session.name)
                .unwrap_or_else(|| session.wuid.clone());
            ConfiguredApiCard::new("wolinet-wolid-card", format!("WolID: {label}"))
                .button_label("Sign Out")
                .on_click(move |_, _, cx| {
                    state.update(cx, |state, cx| state.sign_out_wolid(cx));
                })
                .into_any_element()
        } else if has_key {
            let label = if is_from_env_var {
                "Authenticated via WOLINET_API_KEY"
            } else {
                "Signed in with WolID"
            };
            ConfiguredApiCard::new("wolinet-auth-card", label)
                .button_label("Sign Out")
                .disabled(is_from_env_var)
                .on_click(move |_, _, cx| {
                    state.update(cx, |state, cx| state.sign_out_wolid(cx));
                })
                .into_any_element()
        } else {
            h_flex()
                .gap_2()
                .justify_between()
                .child(
                    v_flex().gap_0p5().child(Label::new("WolID Account")).child(
                        Label::new("Sign in or create your free WolID account to get started.")
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    ),
                )
                .child(
                    Button::new(
                        "wolinet-wolid-signin",
                        if in_progress {
                            "Waiting for Browser..."
                        } else {
                            "Sign in with WolID"
                        },
                    )
                    .style(ButtonStyle::Filled)
                    .disabled(in_progress)
                    .on_click(move |_, _, cx| {
                        state.update(cx, |state, cx| state.start_wolid_pkce_login(cx));
                    }),
                )
                .into_any_element()
        };

        v_flex()
            .gap_2()
            .child(wolid_section)
            .when_some(login_error, |this, err| {
                this.child(Label::new(err).size(LabelSize::Small).color(Color::Error))
            })
    }
}

impl LanguageModelClient for WolinetLanguageModelProvider {
    fn stream_completion(
        &self,
        model: &LanguageModel,
        mut request: LanguageModelRequest,
        cx: &AsyncApp,
    ) -> BoxFuture<'static, Result<LanguageModelCompletionStream, LanguageModelCompletionError>>
    {
        let descriptor = match cx.update(|cx| self.find_model(model, cx)) {
            Ok(descriptor) => descriptor,
            Err(error) => return async move { Err(error) }.boxed(),
        };
        let request_limiter = self.request_limiters.for_model(&model.id);
        request.speed = None;

        let lango_request = match into_lango_request(request, &descriptor.id, None) {
            Ok(request) => request,
            Err(error) => return async move { Err(error.into()) }.boxed(),
        };

        let completions = self.stream_chat_completion(&request_limiter, lango_request, cx);
        let executor = cx.background_executor().clone();
        async move {
            let mapper = ChatCompletionEventMapper::new();
            Ok(language_model::stream_in_background(
                mapper.map_stream(completions.await?).boxed(),
                executor,
            ))
        }
        .boxed()
    }
}

async fn lango_http_json(
    http_client: &dyn HttpClient,
    method: Method,
    url: &str,
    api_key: &str,
    body: Option<serde_json::Value>,
) -> Result<serde_json::Value> {
    let mut builder = Request::builder()
        .method(method)
        .uri(url)
        .header("Authorization", format!("Bearer {}", api_key.trim()));

    let async_body = if let Some(payload) = body {
        builder = builder.header("Content-Type", "application/json");
        AsyncBody::from(serde_json::to_string(&payload)?)
    } else {
        AsyncBody::default()
    };

    let mut response = http_client.send(builder.body(async_body)?).await?;
    let status = response.status();
    let mut text = String::new();
    response.body_mut().read_to_string(&mut text).await?;

    if !status.is_success() {
        anyhow::bail!("Lango API {url} returned {status}: {text}");
    }

    Ok(serde_json::from_str(&text)?)
}

/// Fetches clean Markdown/text from a live rendered URL via Wolinet Deep Search (`/v1/wds/fetch`).
pub async fn lango_wds_fetch(
    http_client: &dyn HttpClient,
    api_key: &str,
    target_url: &str,
) -> Result<serde_json::Value> {
    lango_http_json(
        http_client,
        Method::POST,
        LANGO_WDS_FETCH_URL,
        api_key,
        Some(serde_json::json!({ "url": target_url })),
    )
    .await
}

/// Captures a rendered page viewport screenshot via Wolinet Deep Search (`/v1/wds/screenshot`).
pub async fn lango_wds_screenshot(
    http_client: &dyn HttpClient,
    api_key: &str,
    target_url: &str,
    width: u32,
    height: u32,
) -> Result<serde_json::Value> {
    lango_http_json(
        http_client,
        Method::POST,
        LANGO_WDS_SCREENSHOT_URL,
        api_key,
        Some(serde_json::json!({
            "url": target_url,
            "width": width,
            "height": height,
        })),
    )
    .await
}

/// Generates vector embeddings via `/v1/embeddings` using `Wolinet Embeddings`.
pub async fn lango_embeddings(
    http_client: &dyn HttpClient,
    api_key: &str,
    inputs: Vec<String>,
) -> Result<serde_json::Value> {
    lango_http_json(
        http_client,
        Method::POST,
        LANGO_EMBEDDINGS_URL,
        api_key,
        Some(serde_json::json!({
            "model": "Wolinet Embeddings",
            "input": inputs,
        })),
    )
    .await
}

/// Lists published Wolinet skills from `/skill-hub/skills`.
pub async fn lango_list_skills(
    http_client: &dyn HttpClient,
    api_key: &str,
) -> Result<serde_json::Value> {
    lango_http_json(http_client, Method::GET, LANGO_SKILLS_URL, api_key, None).await
}

/// Lists autonomous Wolinet agents from `/v1/wolinet-agents`.
pub async fn lango_list_agents(
    http_client: &dyn HttpClient,
    api_key: &str,
) -> Result<serde_json::Value> {
    lango_http_json(http_client, Method::GET, LANGO_AGENTS_URL, api_key, None).await
}

/// Runs a Wolinet autonomous agent via `POST /v1/wolinet-agents/{agent_id}/run`.
pub async fn lango_run_agent(
    http_client: &dyn HttpClient,
    api_key: &str,
    agent_id: &str,
    input: &str,
) -> Result<serde_json::Value> {
    lango_http_json(
        http_client,
        Method::POST,
        &format!("{LANGO_AGENTS_URL}/{agent_id}/run"),
        api_key,
        Some(serde_json::json!({ "input": input })),
    )
    .await
}

/// Queries per-day token consumption and spend logs via `/user/daily/activity`.
pub async fn lango_daily_activity(
    http_client: &dyn HttpClient,
    api_key: &str,
    start_date: &str,
    end_date: &str,
) -> Result<serde_json::Value> {
    let url = format!("{LANGO_DAILY_ACTIVITY_URL}?start_date={start_date}&end_date={end_date}");
    lango_http_json(http_client, Method::GET, &url, api_key, None).await
}

/// Uploads media/file bytes (up to 100 MB) to `POST /v1/files` and returns the sovereign `wolinet://file_wl_...` URI.
pub async fn lango_upload_file(
    http_client: &dyn HttpClient,
    api_key: &str,
    filename: &str,
    bytes: &[u8],
    mime_type: &str,
) -> Result<String> {
    let boundary = format!("----wolide-boundary-{}", rand::rng().next_u64());
    let mut body = Vec::new();
    let header = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\nContent-Type: {mime_type}\r\n\r\n"
    );
    body.extend_from_slice(header.as_bytes());
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

    let request = Request::builder()
        .method(Method::POST)
        .uri(LANGO_FILES_URL)
        .header("Authorization", format!("Bearer {}", api_key.trim()))
        .header(
            "Content-Type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(AsyncBody::from(body))?;

    let mut response = http_client.send(request).await?;
    let status = response.status();
    let mut text = String::new();
    response.body_mut().read_to_string(&mut text).await?;
    if !status.is_success() {
        anyhow::bail!("Lango file upload failed ({status}): {text}");
    }
    let json: serde_json::Value = serde_json::from_str(&text)?;
    let uri = json
        .get("uri")
        .or_else(|| json.get("url"))
        .or_else(|| json.get("id"))
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .ok_or_else(|| anyhow!("Lango file upload response missing URI/id: {text}"))?;
    Ok(uri)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_generate_pkce_pair_and_authorize_url() {
        let pkce = generate_pkce_pair();
        assert!(pkce.code_verifier.len() >= 43);
        assert!(!pkce.code_challenge.is_empty());
        assert!(!pkce.state.is_empty());

        let url = build_wolid_authorize_url(
            "http://127.0.0.1:54321/auth/callback",
            &pkce.code_challenge,
            &pkce.state,
        )
        .expect("authorize url");
        assert!(url.starts_with("https://id.wolinet.com/oauth/v2/authorize?"));
        assert!(url.contains("client_id=405277968252921729"));
        assert!(url.contains("code_challenge_method=S256"));
    }

    #[test]
    fn test_parse_loopback_callback_request() {
        let code = parse_loopback_callback_request(
            "GET /auth/callback?code=abc123&state=xyz HTTP/1.1",
            "xyz",
        )
        .expect("valid callback");
        assert_eq!(code, "abc123");

        assert!(
            parse_loopback_callback_request(
                "GET /auth/callback?code=abc123&state=wrong HTTP/1.1",
                "xyz",
            )
            .is_err()
        );
    }

    #[test]
    fn test_normalize_lango_models_filters_and_humanizes() {
        let raw: ModelsResponse = serde_json::from_str(
            r#"{
                "data": [
                    {"id": "Wolinet Max", "mode": "chat", "supported_endpoints": ["/v1/chat/completions"]},
                    {"id": "Wolinet Coder", "mode": "chat", "supported_endpoints": ["/v1/chat/completions"]},
                    {"id": "Wolinet Coder", "mode": "chat", "supported_endpoints": ["/v1/chat/completions"]},
                    {"id": "Wolinet Embeddings", "mode": "embedding", "supported_endpoints": ["/v1/embeddings"]},
                    {"id": "Wolinet Pro Video", "mode": "video_generation", "supported_endpoints": ["/v1/videos"]},
                    {"id": "Wolinet Max Image", "mode": "image_generation", "supported_endpoints": ["/v1/images/generations"]},
                    {"id": "Wolinet Transcribe", "mode": "audio_transcription", "supported_endpoints": ["/v1/audio/transcriptions"]},
                    {"id": "agent_wl_coder", "name": "Wolinet Coder Agent", "mode": "chat", "is_agent": true, "supported_endpoints": ["/v1/chat/completions"]},
                    {"id": "agent_wl_fin_research", "mode": "chat", "is_agent": true, "supported_endpoints": ["/v1/chat/completions"]}
                ]
            }"#,
        )
        .expect("parse mock /v1/models");

        let models = normalize_lango_models(raw.data);
        let names: Vec<&str> = models.iter().map(|m| m.display_name.as_str()).collect();
        assert_eq!(names, vec!["Wolinet Max", "Wolinet Coder"]);
        assert!(
            models
                .iter()
                .all(|m| !m.display_name.contains('_') && !m.is_agent)
        );
    }
}
