import { en as vaultEn, pt as vaultPt } from "@/locales/vault";
import { en as storeEn, pt as storePt } from "@/locales/store";
import { en as workflowsEn, pt as workflowsPt } from "@/locales/workflows";
import i18n from "i18next";
import { initReactI18next } from "react-i18next";
import { en as foundationEn, pt as foundationPt } from "@/locales/foundation";
import { en as homeEn, pt as homePt } from "@/locales/home";
import { en as projectsEn, pt as projectsPt } from "@/locales/projects";
import { en as taskEn, pt as taskPt } from "@/locales/task";
import { en as botLinksEn, pt as botLinksPt } from "@/locales/bot-links";
import { en as botsEn, pt as botsPt } from "@/locales/bots";
import { en as memoryEn, pt as memoryPt } from "@/locales/memory";
import { en as rulesEn, pt as rulesPt } from "@/locales/rules";
import { loadUserSettings, type LanguagePreference } from "@/lib/user-settings";

function resolveLanguage(preference: LanguagePreference): Exclude<LanguagePreference, "system"> {
  if (preference !== "system") return preference;
  const language = typeof navigator === "undefined" ? "" : navigator.language;
  return /^pt(?:-|$)/i.test(language) ? "pt-BR" : "en";
}

export function applyLanguage(preference: LanguagePreference) {
  const language = resolveLanguage(preference);
  if (language !== i18n.language) void i18n.changeLanguage(language);
}

i18n.on("languageChanged", (language) => {
  if (typeof document !== "undefined") document.documentElement.lang = language;
});

void i18n.use(initReactI18next).init({
  resources: {
    en: { translation: { ...foundationEn, ...homeEn, ...projectsEn, ...taskEn, ...botLinksEn, ...botsEn, ...vaultEn, ...workflowsEn, ...storeEn, ...memoryEn, ...rulesEn } },
    "pt-BR": { translation: { ...foundationPt, ...homePt, ...projectsPt, ...taskPt, ...botLinksPt, ...botsPt, ...vaultPt, ...workflowsPt, ...storePt, ...memoryPt, ...rulesPt } },
  },
  lng: resolveLanguage(loadUserSettings().language),
  fallbackLng: "en",
  supportedLngs: ["en", "pt-BR"],
  initAsync: false,
  keySeparator: false,
  interpolation: { escapeValue: false },
});

// No Vite, a árvore React pode atualizar sem reinicializar o catálogo usado pelo i18next.
if (import.meta.hot) {
  import.meta.hot.accept(["@/locales/foundation", "@/locales/home", "@/locales/projects", "@/locales/task", "@/locales/bot-links", "@/locales/bots", "@/locales/vault", "@/locales/workflows", "@/locales/store", "@/locales/memory", "@/locales/rules"], () => {
    window.location.reload();
  });
}

export default i18n;
