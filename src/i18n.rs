//! 画面の文字の翻訳。文字列はコードに直書きせず、locales/*.ftl（Fluent形式）に置く。

use fluent_bundle::{FluentArgs, FluentBundle, FluentResource, FluentValue};
use unic_langid::LanguageIdentifier;

use crate::settings::LanguageSetting;

/// 対応する言語。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    Ja,
    En,
}

impl Language {
    pub const ALL: [Language; 2] = [Language::Ja, Language::En];

    fn source(self) -> &'static str {
        match self {
            Language::Ja => include_str!("../locales/ja.ftl"),
            Language::En => include_str!("../locales/en.ftl"),
        }
    }

    fn langid(self) -> LanguageIdentifier {
        match self {
            Language::Ja => "ja".parse().expect("valid langid"),
            Language::En => "en".parse().expect("valid langid"),
        }
    }

    /// その言語での言語名（メニューに出す）。
    pub fn native_name(self) -> &'static str {
        match self {
            Language::Ja => "日本語",
            Language::En => "English",
        }
    }

    pub fn as_setting(self) -> LanguageSetting {
        match self {
            Language::Ja => LanguageSetting::Ja,
            Language::En => LanguageSetting::En,
        }
    }

    /// 設定とOSのロケールから表示言語を決める。
    pub fn resolve(setting: LanguageSetting, os_locale: Option<&str>) -> Language {
        match setting {
            LanguageSetting::Ja => Language::Ja,
            LanguageSetting::En => Language::En,
            LanguageSetting::Auto => match os_locale {
                Some(l) if l.to_ascii_lowercase().starts_with("ja") => Language::Ja,
                _ => Language::En,
            },
        }
    }
}

fn make_bundle(lang: Language) -> FluentBundle<FluentResource> {
    let res = FluentResource::try_new(lang.source().to_owned())
        .unwrap_or_else(|(_, errs)| panic!("broken ftl for {lang:?}: {errs:?}"));
    let mut bundle = FluentBundle::new(vec![lang.langid()]);
    // 画面表示では双方向文字の制御記号は要らない。
    bundle.set_use_isolating(false);
    bundle
        .add_resource(res)
        .unwrap_or_else(|errs| panic!("duplicate keys in ftl for {lang:?}: {errs:?}"));
    bundle
}

/// 翻訳の表。訳が無いキーは英語で、それも無ければキーそのものを出す。
pub struct I18n {
    bundle: FluentBundle<FluentResource>,
    fallback: FluentBundle<FluentResource>,
}

impl I18n {
    pub fn new(language: Language) -> Self {
        Self {
            bundle: make_bundle(language),
            fallback: make_bundle(Language::En),
        }
    }

    pub fn tr(&self, key: &str) -> String {
        self.format(key, None)
    }

    pub fn tr_args(&self, key: &str, args: &[(&str, &str)]) -> String {
        let mut fa = FluentArgs::new();
        for (k, v) in args {
            fa.set(*k, FluentValue::from(*v));
        }
        self.format(key, Some(&fa))
    }

    fn format(&self, key: &str, args: Option<&FluentArgs>) -> String {
        for bundle in [&self.bundle, &self.fallback] {
            if let Some(pattern) = bundle.get_message(key).and_then(|m| m.value()) {
                let mut errors = vec![];
                return bundle
                    .format_pattern(pattern, args, &mut errors)
                    .into_owned();
            }
        }
        key.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn keys(lang: Language) -> BTreeSet<String> {
        lang.source()
            .lines()
            .filter(|l| !l.starts_with('#') && !l.starts_with(' ') && l.contains(" = "))
            .map(|l| l.split(" = ").next().unwrap().trim().to_owned())
            .collect()
    }

    #[test]
    fn all_languages_have_same_keys() {
        let base = keys(Language::En);
        assert!(!base.is_empty());
        for lang in Language::ALL {
            assert_eq!(keys(lang), base, "keys differ for {lang:?}");
        }
    }

    #[test]
    fn bundles_parse_and_format() {
        for lang in Language::ALL {
            let i = I18n::new(lang);
            let s = i.tr_args("error-load", &[("file", "a.png"), ("reason", "x")]);
            assert!(s.contains("a.png"), "{s}");
            assert_ne!(i.tr("menu-file"), "menu-file");
        }
    }

    #[test]
    fn shared_names_are_filled_in() {
        let i = I18n::new(Language::Ja);
        assert_eq!(i.tr("end-next-folder"), "次の画像フォルダーへ");
    }

    #[test]
    fn unknown_key_returns_key() {
        assert_eq!(I18n::new(Language::Ja).tr("no-such-key"), "no-such-key");
    }

    #[test]
    fn resolve_language() {
        use LanguageSetting::*;
        assert_eq!(Language::resolve(Auto, Some("ja-JP")), Language::Ja);
        assert_eq!(Language::resolve(Auto, Some("en-US")), Language::En);
        assert_eq!(Language::resolve(Auto, Some("fr-FR")), Language::En);
        assert_eq!(Language::resolve(Auto, None), Language::En);
        assert_eq!(Language::resolve(Ja, Some("en-US")), Language::Ja);
        assert_eq!(Language::resolve(En, Some("ja-JP")), Language::En);
    }
}
