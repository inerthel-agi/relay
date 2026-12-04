use std::{collections::BTreeMap, sync::LazyLock};

#[expect(
    clippy::expect_used,
    reason = "bundled strings are validated at build time and by the locale tests"
)]
static LABELS: LazyLock<BTreeMap<String, BTreeMap<String, String>>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(concat!(
        env!("OUT_DIR"),
        "/discord-locales.json"
    )))
    .expect("bundled Discord labels")
});

pub(crate) fn tags() -> impl Iterator<Item = &'static str> {
    LABELS.keys().map(String::as_str)
}

pub(crate) fn label(locale: &str, key: &'static str) -> &'static str {
    let lang = locale.split('-').next();
    LABELS
        .iter()
        .find(|(tag, _)| tag.split('-').next() == lang)
        .and_then(|(_, values)| values.get(key))
        .or_else(|| LABELS["en-US"].get(key))
        .map_or(key, String::as_str)
}

pub(super) fn localized_option(
    kind: serenity::all::CommandOptionType,
    name: &str,
    key: &'static str,
) -> serenity::all::CreateCommandOption {
    let mut option = serenity::all::CreateCommandOption::new(kind, name, label("en", key));
    for locale in tags() {
        option = option.description_localized(locale, label(locale, key));
    }
    option
}
