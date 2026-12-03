const { regionalTranslations } = require("../gui/translations.mjs");
const languages = "en fr es de ru zh ko ja id it pt pl tr".split(" ");
const translations = Object.fromEntries(languages.map(language => [language, require("../gui/locales/" + language + ".mjs").default]));
module.exports = { translations, regionalTranslations };
