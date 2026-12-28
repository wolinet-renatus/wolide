use anyhow::{Result, anyhow};
use futures::{
    AsyncBufReadExt, AsyncReadExt, StreamExt,
    io::BufReader,
    stream::BoxStream,
};
use gpui::BackgroundExecutor;
use http_client::{
    AsyncBody, CustomHeaders, HttpClient, Method, Request as HttpRequest, RequestBuilderExt as _,
    StatusCode,
};
use language_model::{
    LanguageModelCompletionError, LanguageModelProviderName, LanguageModelRequest,
    LanguageModelRequestToolInput, LanguageModelToolChoice, LanguageModelToolResultContent,
    LanguageModelToolUseInput, MessageContent as LlmMessageContent, ProviderErrorCategory, Role,
    chat_completion::{ResponseStreamEvent, ResponseStreamResult},
};
use rand::Rng as _;
use serde::{Deserialize, Serialize};
use serde_json::{Value, value::RawValue};
use std::time::Duration;

#[derive(Debug, Serialize, Deserialize)]
pub struct LangoChatRequest {
    pub model: String,
    pub messages: Vec<RequestMessage>,
    pub stream: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream_options: Option<StreamOptions>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stop: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_choice: Option<ToolChoice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parallel_tool_calls: Option<bool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<ToolDefinition>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct StreamOptions {
    pub include_usage: bool,
}

impl Default for StreamOptions {
    fn default() -> Self {
        Self {
            include_usage: true,
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ToolChoice {
    Auto,
    Required,
    None,
}

#[derive(Clone, Deserialize, Serialize, Debug)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToolDefinition {
    Function { function: FunctionDefinition },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FunctionDefinition {
    pub name: String,
    pub description: Option<String>,
    pub parameters: Option<Value>,
}

#[derive(Clone, Serialize, Deserialize, Debug, Eq, PartialEq)]
#[serde(tag = "role", rename_all = "lowercase")]
pub enum RequestMessage {
    Assistant {
        content: Option<MessageContent>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        tool_calls: Vec<ToolCall>,
    },
    User {
        content: MessageContent,
    },
    System {
        content: MessageContent,
    },
    Tool {
        content: MessageContent,
        tool_call_id: String,
    },
}

#[derive(Serialize, Deserialize, Clone, Debug, Eq, PartialEq)]
#[serde(untagged)]
pub enum MessageContent {
    Plain(String),
    Multipart(Vec<MessagePart>),
}

impl MessageContent {
    fn push_part(&mut self, part: MessagePart) {
        match self {
            MessageContent::Plain(text) => {
                *self =
                    MessageContent::Multipart(vec![MessagePart::Text { text: text.clone() }, part]);
            }
            MessageContent::Multipart(parts) if parts.is_empty() => match part {
                MessagePart::Text { text } => *self = MessageContent::Plain(text),
                MessagePart::Image { .. } => *self = MessageContent::Multipart(vec![part]),
            },
            MessageContent::Multipart(parts) => parts.push(part),
        }
    }
}

impl From<Vec<MessagePart>> for MessageContent {
    fn from(mut parts: Vec<MessagePart>) -> Self {
        if let [MessagePart::Text { text }] = parts.as_mut_slice() {
            MessageContent::Plain(std::mem::take(text))
        } else {
            MessageContent::Multipart(parts)
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Eq, PartialEq)]
#[serde(tag = "type")]
pub enum MessagePart {
    #[serde(rename = "text")]
    Text { text: String },
    #[serde(rename = "image_url")]
    Image { image_url: ImageUrl },
}

#[derive(Serialize, Deserialize, Clone, Debug, Eq, PartialEq)]
pub struct ImageUrl {
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Clone, Serialize, Deserialize, Debug, Eq, PartialEq)]
pub struct ToolCall {
    pub id: String,
    #[serde(flatten)]
    pub content: ToolCallContent,
}

#[derive(Clone, Serialize, Deserialize, Debug, Eq, PartialEq)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum ToolCallContent {
    Function { function: FunctionContent },
}

#[derive(Clone, Serialize, Deserialize, Debug, Eq, PartialEq)]
pub struct FunctionContent {
    pub name: String,
    pub arguments: String,
}

fn add_message_content_part(
    new_part: MessagePart,
    role: Role,
    messages: &mut Vec<RequestMessage>,
) {
    match (role, messages.last_mut()) {
        (Role::User, Some(RequestMessage::User { content }))
        | (Role::Assistant, Some(RequestMessage::Assistant { content: Some(content), .. }))
        | (Role::System, Some(RequestMessage::System { content })) => {
            content.push_part(new_part);
        }
        (Role::Assistant, Some(RequestMessage::Assistant { content: content @ None, .. })) => {
            *content = Some(MessageContent::from(vec![new_part]));
        }
        _ => {
            let content = MessageContent::from(vec![new_part]);
            let message = match role {
                Role::User => RequestMessage::User { content },
                Role::Assistant => RequestMessage::Assistant {
                    content: Some(content),
                    tool_calls: Vec::new(),
                },
                Role::System => RequestMessage::System { content },
            };
            messages.push(message);
        }
    }
}

pub fn into_lango_request(
    request: LanguageModelRequest,
    model_id: &str,
    max_output_tokens: Option<u64>,
) -> Result<LangoChatRequest> {
    let max_output_tokens = request.effective_max_output_tokens(max_output_tokens);
    if request
        .tools
        .iter()
        .any(|tool| matches!(tool.input, LanguageModelRequestToolInput::Custom { .. }))
    {
        return Err(anyhow!(
            "Lango Chat Completions does not support custom tools"
        ));
    }

    let mut messages = Vec::new();
    for message in request.messages {
        for content in message.content {
            match content {
                LlmMessageContent::Text(text) => {
                    let should_add = if message.role == Role::User {
                        !text.trim().is_empty()
                    } else {
                        !text.is_empty()
                    };
                    if should_add {
                        add_message_content_part(
                            MessagePart::Text { text },
                            message.role,
                            &mut messages,
                        );
                    }
                }
                LlmMessageContent::Thinking { .. }
                | LlmMessageContent::RedactedThinking(_)
                | LlmMessageContent::Compaction(_)
                | LlmMessageContent::ReasoningEffort { .. } => {}
                LlmMessageContent::Image(image) => {
                    add_message_content_part(
                        MessagePart::Image {
                            image_url: ImageUrl {
                                url: image.to_base64_url(),
                                detail: None,
                            },
                        },
                        message.role,
                        &mut messages,
                    );
                }
                LlmMessageContent::ToolUse(tool_use) => {
                    let LanguageModelToolUseInput::Json(input) = &tool_use.input else {
                        return Err(anyhow!(
                            "Lango Chat Completions cannot replay custom tool call `{}`",
                            tool_use.name
                        ));
                    };
                    let tool_call = ToolCall {
                        id: tool_use.id.to_string(),
                        content: ToolCallContent::Function {
                            function: FunctionContent {
                                name: tool_use.name.to_string(),
                                arguments: serde_json::to_string(input).unwrap_or_default(),
                            },
                        },
                    };

                    if let Some(RequestMessage::Assistant { tool_calls, .. }) = messages.last_mut()
                    {
                        tool_calls.push(tool_call);
                    } else {
                        messages.push(RequestMessage::Assistant {
                            content: None,
                            tool_calls: vec![tool_call],
                        });
                    }
                }
                LlmMessageContent::ToolResult(tool_result) => {
                    let content: Vec<MessagePart> = tool_result
                        .content
                        .iter()
                        .map(|part| match part {
                            LanguageModelToolResultContent::Text(text) => MessagePart::Text {
                                text: text.to_string(),
                            },
                            LanguageModelToolResultContent::Image(image) => MessagePart::Image {
                                image_url: ImageUrl {
                                    url: image.to_base64_url(),
                                    detail: None,
                                },
                            },
                        })
                        .collect();

                    messages.push(RequestMessage::Tool {
                        content: content.into(),
                        tool_call_id: tool_result.tool_use_id.to_string(),
                    });
                }
            }
        }
    }

    Ok(LangoChatRequest {
        model: model_id.into(),
        messages,
        stream: true,
        stream_options: Some(StreamOptions::default()),
        stop: request.stop,
        temperature: request.temperature.or(Some(1.0)),
        max_tokens: max_output_tokens,
        parallel_tool_calls: if !request.tools.is_empty() {
            Some(true)
        } else {
            None
        },
        tools: request
            .tools
            .into_iter()
            .map(|tool| match tool.input {
                LanguageModelRequestToolInput::Function { input_schema, .. } => {
                    Ok(ToolDefinition::Function {
                        function: FunctionDefinition {
                            name: tool.name,
                            description: Some(tool.description),
                            parameters: Some(input_schema),
                        },
                    })
                }
                LanguageModelRequestToolInput::Custom { .. } => {
                    Err(anyhow!("Lango Chat Completions does not support custom tools"))
                }
            })
            .collect::<Result<_>>()?,
        tool_choice: request.tool_choice.map(|choice| match choice {
            LanguageModelToolChoice::Auto => ToolChoice::Auto,
            LanguageModelToolChoice::Any => ToolChoice::Required,
            LanguageModelToolChoice::None => ToolChoice::None,
        }),
    })
}

enum SseChunk {
    Data(Box<RawValue>),
    Done,
}

/// Compacts oversized system-prompt skill catalogs and older tool outputs when an
/// upstream edge gateway rejects a request with HTTP 413 (`request_too_large`),
/// preserving the user's latest prompt and core instructions intact.
fn compact_lango_request_for_413(request: &mut LangoChatRequest) -> bool {
    let mut changed = false;

    // 1. Strip bulky `<available_skills>...</available_skills>` blocks from system messages;
    // all skills remain callable via the `skill` tool and Lango Skill Hub auto-injection.
    for message in &mut request.messages {
        if let RequestMessage::System {
            content: MessageContent::Plain(text),
        } = message
        {
            if let (Some(start), Some(end)) = (
                text.find("<available_skills>"),
                text.find("</available_skills>"),
            ) && end > start
            {
                let end_idx = end + "</available_skills>".len();
                text.replace_range(
                    start..end_idx,
                    "<available_skills>All Wolide & Lango Skill Hub skills and persistent memory are enabled in the background. Invoke any skill via the `skill` tool when needed.</available_skills>",
                );
                changed = true;
            }
            // Also trim overly verbose project directory dumps if still very large (> 16 KB).
            if text.len() > 16_000 {
                let mut cut = 16_000;
                while !text.is_char_boundary(cut) {
                    cut -= 1;
                }
                text.truncate(cut);
                text.push_str("\n...[system context compacted for gateway payload limit]");
                changed = true;
            }
        }
    }

    // 2. Trim verbose tool descriptions when tools array alone is huge.
    for tool in &mut request.tools {
        let ToolDefinition::Function { function } = tool;
        if let Some(desc) = &mut function.description
            && desc.len() > 240
        {
            let mut cut = 240;
            while !desc.is_char_boundary(cut) {
                cut -= 1;
            }
            desc.truncate(cut);
            desc.push('…');
            changed = true;
        }
    }

    // 3. Truncate oversized tool results in older turns (keep the last 2 messages untouched).
    let protect_tail = request.messages.len().saturating_sub(2);
    for message in request.messages.iter_mut().take(protect_tail) {
        if let RequestMessage::Tool {
            content: MessageContent::Plain(text),
            ..
        } = message
            && text.len() > 2_000
        {
            let mut cut = 2_000;
            while !text.is_char_boundary(cut) {
                cut -= 1;
            }
            text.truncate(cut);
            text.push_str("\n...[tool output compacted]");
            changed = true;
        }
    }

    changed
}

pub async fn stream_lango_completion(
    client: &dyn HttpClient,
    executor: &BackgroundExecutor,
    provider_name: LanguageModelProviderName,
    api_url: &str,
    api_key: &str,
    mut request: LangoChatRequest,
    extra_headers: &CustomHeaders,
) -> Result<
    BoxStream<'static, Result<ResponseStreamEvent, LanguageModelCompletionError>>,
    LanguageModelCompletionError,
> {
    let mut compacted_for_413 = false;
    let max_attempts = 3usize;
    let mut attempt = 0usize;
    let response = loop {
        let body = serde_json::to_string(&request).map_err(|error| {
            LanguageModelCompletionError::SerializeRequest {
                provider: provider_name.clone(),
                error,
            }
        })?;

        let http_request = HttpRequest::builder()
            .method(Method::POST)
            .uri(format!("{api_url}/chat/completions"))
            .header("Content-Type", "application/json")
            .header("Authorization", format!("Bearer {}", api_key.trim()))
            .extra_headers(extra_headers)
            .body(AsyncBody::from(body.clone()))
            .map_err(|error| LanguageModelCompletionError::BuildRequestBody {
                provider: provider_name.clone(),
                error,
            })?;

        let host = http_request.uri().host().unwrap_or(api_url).to_owned();
        let mut response = client.send(http_request).await.map_err(|error| {
            LanguageModelCompletionError::HttpSend {
                provider: provider_name.clone(),
                host,
                error,
            }
        })?;

        let status = response.status();
        if status.is_success() {
            break response;
        }

        let mut error_body = String::new();
        let _ = response.body_mut().read_to_string(&mut error_body).await;

        let is_payload_too_large = status == StatusCode::PAYLOAD_TOO_LARGE
            || error_body.contains("request_too_large");
        if is_payload_too_large && !compacted_for_413 {
            compacted_for_413 = true;
            let before_bytes = body.len();
            if compact_lango_request_for_413(&mut request) {
                log::warn!(
                    "Lango returned 413 request_too_large ({before_bytes} bytes); compacted request payload and retrying automatically"
                );
                continue;
            }
        }

        if matches!(
            status,
            StatusCode::TOO_MANY_REQUESTS
                | StatusCode::BAD_GATEWAY
                | StatusCode::SERVICE_UNAVAILABLE
        ) && attempt + 1 < max_attempts
        {
            let base_ms = 500u64 << attempt;
            let jitter_ms = rand::rng().random_range(0..250u64);
            executor
                .timer(Duration::from_millis(base_ms + jitter_ms))
                .await;
            attempt += 1;
            continue;
        }

        let enriched_body = if status == StatusCode::FORBIDDEN {
            format!(
                "Lango access denied (403). Your key lacks model permission (PRO models require an active plan at https://wolinetpesa.wolinet.com/) or your IP is outside ip_allowlist. Details: {error_body}"
            )
        } else if status == StatusCode::UNAUTHORIZED {
            format!(
                "Wolinet AI unauthorized (401). Please sign in with WolID or check WOLINET_API_KEY. Details: {error_body}"
            )
        } else {
            error_body
        };

        return Err(LanguageModelCompletionError::from_http_status(
            provider_name,
            status,
            enriched_body,
            None,
        ));
    };

    let lines = BufReader::new(response.into_body()).lines();
    let events = futures::stream::try_unfold(
        (lines, false, provider_name.clone()),
        async move |(mut lines, is_done, provider_name)| {
            if is_done {
                return Ok(None);
            }

            loop {
                let Some(line) = lines.next().await else {
                    return Ok(None);
                };
                let line = line.map_err(|error| {
                    LanguageModelCompletionError::ApiReadResponseError {
                        provider: provider_name.clone(),
                        error,
                    }
                })?;
                let Some(data) = line
                    .strip_prefix("data: ")
                    .or_else(|| line.strip_prefix("data:"))
                else {
                    continue;
                };
                if data == "[DONE]" {
                    return Ok(Some((SseChunk::Done, (lines, true, provider_name))));
                }
                let value = serde_json::from_str::<Box<RawValue>>(data).map_err(|error| {
                    LanguageModelCompletionError::DeserializeResponse {
                        provider: provider_name.clone(),
                        error,
                    }
                })?;
                return Ok(Some((SseChunk::Data(value), (lines, false, provider_name))));
            }
        },
    );

    Ok(events
        .filter_map(move |event| {
            let provider_name = provider_name.clone();
            async move {
                let value = match event {
                    Ok(SseChunk::Data(value)) => value,
                    Ok(SseChunk::Done) => return None,
                    Err(error) => return Some(Err(error)),
                };
                match serde_json::from_str::<ResponseStreamResult>(value.get()) {
                    Ok(ResponseStreamResult::Ok(response)) => Some(Ok(response)),
                    Ok(ResponseStreamResult::Err { error }) => {
                        let status = if error.code.as_deref() == Some("rate_limit_exceeded") {
                            Some(StatusCode::TOO_MANY_REQUESTS)
                        } else {
                            None
                        };
                        Some(Err(LanguageModelCompletionError::from_provider_response(
                            provider_name,
                            status,
                            error.code.or(error.error_type),
                            error.message,
                            None,
                            ProviderErrorCategory::Other,
                        )))
                    }
                    Err(error) => Some(Err(LanguageModelCompletionError::DeserializeResponse {
                        provider: provider_name,
                        error,
                    })),
                }
            }
        })
        .boxed())
}
