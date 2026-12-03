import en from "./locales/en.mjs";

export const translations = { en };
const loaders = {
  fr: () => import("./locales/fr.mjs"),
  es: () => import("./locales/es.mjs"),
  de: () => import("./locales/de.mjs"),
  ru: () => import("./locales/ru.mjs"),
  zh: () => import("./locales/zh.mjs"),
  ko: () => import("./locales/ko.mjs"),
  ja: () => import("./locales/ja.mjs"),
  id: () => import("./locales/id.mjs"),
  it: () => import("./locales/it.mjs"),
  pt: () => import("./locales/pt.mjs"),
  pl: () => import("./locales/pl.mjs"),
  tr: () => import("./locales/tr.mjs"),
};

export async function loadLanguage(language) {
  if (Object.hasOwn(translations, language)) return translations[language];
  if (!Object.hasOwn(loaders, language)) return en;
  try {
    const { default: words } = await loaders[language]();
    translations[language] = words;
    return words;
  } catch {
    return en;
  }
}

export const regionalTranslations = {
  "en-US": {
    "personalizationTitle": "Customize Relay your way.",
    "accentColor": "Accent color",
    "previewCopy": "Readable text with your chosen accent color.",
    "privacyCategoryPhone": "Phone numbers",
    "privacyCategoryAddress": "ZIP and postal addresses",
    "customActionClearMessages": "Clear messages",
    "customAllowedChannels": "Allowed command channel IDs"
  },
  "en-GB": {
    "personalizationTitle": "Personalise Relay your way.",
    "accentColor": "Accent colour",
    "previewCopy": "Readable text with your chosen accent colour.",
    "privacyCategoryPhone": "Telephone numbers",
    "privacyCategoryAddress": "Postal addresses",
    "customActionClearMessages": "Delete messages",
    "customAllowedChannels": "Allowed command channel IDs"
  },
  "en-IN": {
    "personalizationTitle": "Personalise Relay for your workspace.",
    "accentColor": "Accent colour",
    "previewCopy": "Readable text with your chosen accent colour.",
    "privacyCategoryPhone": "Mobile and telephone numbers",
    "privacyCategoryAddress": "Postal addresses and PIN codes",
    "customActionClearMessages": "Delete messages",
    "customAllowedChannels": "Permitted command channel IDs"
  }
};
