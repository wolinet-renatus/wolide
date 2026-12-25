//! Helper functions for constructing URLs across the Wolinet ecosystem
//! (`id.wolinet.com`, `lango.wolinet.com`, `wolinetpesa.wolinet.com`, `docs.wolinet.com`, `dev.wolinet.com`).

use gpui::App;
use http_client::{HttpClientWithUrl, Url};
use release_channel::ReleaseChannel;

/// Routes requests to the Wolinet Lango API gateway.
pub trait ApiUrlExt {
    fn build_api_url(&self, path: &str, query: &[(&str, &str)]) -> anyhow::Result<Url>;
}

impl ApiUrlExt for HttpClientWithUrl {
    fn build_api_url(&self, path: &str, query: &[(&str, &str)]) -> anyhow::Result<Url> {
        let base = self.base_url();
        let base = match base.as_str() {
            "https://wolide.wolinet.com" | "https://zed.dev" => "https://lango.wolinet.com",
            "http://localhost:3000" => "http://localhost:8080",
            server => server,
        };
        Ok(Url::parse_with_params(&format!("{base}{path}"), query)?)
    }
}

fn docs_url(cx: &App) -> String {
    match ReleaseChannel::try_global(cx).unwrap_or_default() {
        ReleaseChannel::Stable => "https://docs.wolinet.com".to_string(),
        ReleaseChannel::Preview => "https://docs.wolinet.com/preview".to_string(),
        ReleaseChannel::Dev | ReleaseChannel::Nightly => {
            "https://docs.wolinet.com/nightly".to_string()
        }
    }
}

/// Returns the URL to the WolID account portal (`https://id.wolinet.com`).
pub fn account_url(_cx: &App) -> String {
    "https://id.wolinet.com".to_string()
}

/// Returns the URL to WolinetPesa (`https://wolinetpesa.wolinet.com`) for starting a trial.
pub fn start_trial_url(_cx: &App) -> String {
    "https://wolinetpesa.wolinet.com".to_string()
}

/// Returns the URL to WolinetPesa (`https://wolinetpesa.wolinet.com`) for upgrading to PRO.
pub fn upgrade_to_zed_pro_url(_cx: &App) -> String {
    "https://wolinetpesa.wolinet.com".to_string()
}

/// Returns the URL to Wolide's edit prediction documentation.
pub fn edit_prediction_docs(cx: &App) -> String {
    format!("{docs_url}/ai/edit-prediction", docs_url = docs_url(cx))
}

/// Returns the URL to Wolide's Agent sandboxing documentation.
pub fn sandboxing_docs(section: Option<&str>, cx: &App) -> String {
    let base = release_channel::docs_url("ai/sandboxing", cx);
    match section {
        Some(section) => format!("{base}#{section}"),
        None => base,
    }
}

pub fn llm_provider_docs(_cx: &App) -> String {
    "https://dev.wolinet.com/".to_string()
}

/// Returns the URL to Wolide's ACP documentation.
pub fn acp_registry_blog(cx: &App) -> String {
    format!("{docs_url}/ai/acp", docs_url = docs_url(cx))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn api_urls_route_known_sites_and_keep_explicit_server_paths() -> anyhow::Result<()> {
        for (site, api) in [
            ("https://wolide.wolinet.com", "https://lango.wolinet.com"),
            ("http://localhost:3000", "http://localhost:8080"),
            ("https://example.org/api", "https://example.org/api"),
        ] {
            let client =
                HttpClientWithUrl::new(Arc::new(http_client::BlockedHttpClient), site, None);
            assert_eq!(
                client
                    .build_api_url("/extensions", &[("q", "C++")])?
                    .as_str(),
                format!("{api}/extensions?q=C%2B%2B")
            );
        }
        Ok(())
    }
}
