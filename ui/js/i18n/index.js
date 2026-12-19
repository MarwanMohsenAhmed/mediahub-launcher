/**
 * i18n registry: `S` is the live strings object; `setLanguage` swaps its contents
 * in place so views reading `S` at render time pick up the new language.
 */
import { AR, formatBytes, formatDuration } from "./ar.js";
import { EN } from "./en.js";

export { formatBytes, formatDuration };

export const LANGUAGES = {
  ar: { dict: AR, dir: "rtl", label: "العربية" },
  en: { dict: EN, dir: "ltr", label: "English" },
};

export const S = {};
let current = "ar";

function assign(dst, src) {
  for (const k of Object.keys(dst)) delete dst[k];
  Object.assign(dst, src);
}

assign(S, AR);

export function currentLanguage() {
  return current;
}

export function setLanguage(lang) {
  const entry = LANGUAGES[lang] || LANGUAGES.ar;
  current = LANGUAGES[lang] ? lang : "ar";
  assign(S, entry.dict);
  if (typeof document !== "undefined" && document.documentElement) {
    document.documentElement.lang = current;
    document.documentElement.dir = entry.dir;
  }
  return current;
}

export function translateError(err) {
  if (err && typeof err === "object" && err.code && S.errors[err.code]) {
    return S.errors[err.code];
  }
  return S.errors.engine_failure;
}
