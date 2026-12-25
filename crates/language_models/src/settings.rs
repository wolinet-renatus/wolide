use settings::RegisterSetting;

#[derive(Debug, RegisterSetting)]
pub struct AllLanguageModelSettings {}

impl settings::Settings for AllLanguageModelSettings {
    const PRESERVED_KEYS: Option<&'static [&'static str]> = Some(&["version"]);

    fn from_settings(_content: &settings::SettingsContent) -> Self {
        Self {}
    }
}
