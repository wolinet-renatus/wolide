use std::sync::Arc;

use ::settings::SettingsStore;
use client::{Client, SignIn, SignOut, UserStore};
use credentials_provider::CredentialsProvider;
use gpui::{App, Context, Entity};
use language_model::{LanguageModelProviderId, LanguageModelRegistry};

pub mod provider;
mod settings;

use crate::provider::wolinet::WolinetLanguageModelProvider;
pub use crate::settings::*;

pub fn init(user_store: Entity<UserStore>, client: Arc<Client>, cx: &mut App) {
    language_model::set_credentials_read_gate::<SettingsStore>(ai_disabled, cx);
    let credentials_provider = client.credentials_provider();
    let registry = LanguageModelRegistry::global(cx);
    registry.update(cx, |registry, cx| {
        register_language_model_providers(
            registry,
            user_store,
            client.clone(),
            credentials_provider.clone(),
            cx,
        );
    });

    cx.on_action(|_: &SignIn, cx| {
        if let Some(provider) = LanguageModelRegistry::global(cx)
            .read(cx)
            .provider(&LanguageModelProviderId::new("wolinet"))
        {
            provider.authenticate(cx).detach();
        }
    });

    cx.on_action(|_: &SignOut, cx| {
        if let Some(provider) = LanguageModelRegistry::global(cx)
            .read(cx)
            .provider(&LanguageModelProviderId::new("wolinet"))
        {
            provider.set_api_key(None, cx).detach();
        }
    });
}

fn ai_disabled(cx: &App) -> bool {
    cx.try_global::<SettingsStore>().is_some_and(|store| {
        store
            .merged_settings()
            .project
            .disable_ai
            .is_some_and(|disabled| disabled.0)
    })
}

fn register_language_model_providers(
    registry: &mut LanguageModelRegistry,
    _user_store: Entity<UserStore>,
    client: Arc<Client>,
    credentials_provider: Arc<dyn CredentialsProvider>,
    cx: &mut Context<LanguageModelRegistry>,
) {
    registry.register_provider(
        Arc::new(WolinetLanguageModelProvider::new(
            client.http_client(),
            credentials_provider,
            cx,
        )),
        cx,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::Result;
    use clock::FakeSystemClock;
    use feature_flags::FeatureFlagAppExt as _;
    use gpui::{AppContext as _, AsyncApp};
    use http_client::FakeHttpClient;
    use release_channel::AppVersion;
    use std::future::Future;
    use std::pin::Pin;

    struct FakeCredentialsProvider;

    impl CredentialsProvider for FakeCredentialsProvider {
        fn read_credentials<'a>(
            &'a self,
            _url: &'a str,
            _cx: &'a AsyncApp,
        ) -> Pin<Box<dyn Future<Output = Result<Option<(String, Vec<u8>)>>> + 'a>> {
            Box::pin(async { Ok(None) })
        }

        fn write_credentials<'a>(
            &'a self,
            _url: &'a str,
            _username: &'a str,
            _password: &'a [u8],
            _cx: &'a AsyncApp,
        ) -> Pin<Box<dyn Future<Output = Result<()>> + 'a>> {
            Box::pin(async { Ok(()) })
        }

        fn delete_credentials<'a>(
            &'a self,
            _url: &'a str,
            _cx: &'a AsyncApp,
        ) -> Pin<Box<dyn Future<Output = Result<()>> + 'a>> {
            Box::pin(async { Ok(()) })
        }
    }

    #[gpui::test]
    fn test_only_wolinet_provider_is_registered(cx: &mut App) {
        let settings_store = SettingsStore::test(cx);
        cx.set_global(settings_store);
        cx.set_global(db::AppDatabase::test_new());
        let app_version = AppVersion::global(cx);
        release_channel::init_test(app_version, release_channel::ReleaseChannel::Dev, cx);
        gpui_tokio::init(cx);
        cx.update_flags(false, Vec::new());

        let client = Client::new(
            Arc::new(FakeSystemClock::new()),
            FakeHttpClient::with_404_response(),
            cx,
        );
        let user_store = cx.new(|cx| UserStore::new(client.clone(), cx));
        let credentials_provider: Arc<dyn CredentialsProvider> = Arc::new(FakeCredentialsProvider);
        let registry = cx.new(|_| LanguageModelRegistry::default());

        registry.update(cx, |registry, cx| {
            register_language_model_providers(
                registry,
                user_store,
                client,
                credentials_provider,
                cx,
            );
        });

        let provider_ids: Vec<String> = registry.read_with(cx, |registry, _| {
            registry
                .providers()
                .into_iter()
                .map(|provider| provider.id().0.to_string())
                .collect()
        });
        assert_eq!(provider_ids, vec!["wolinet".to_string()]);
    }
}
