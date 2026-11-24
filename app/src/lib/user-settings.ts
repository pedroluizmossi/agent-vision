import { isAgentKind, type AgentKind, type Autonomy } from "@/api";

export type Theme = "system" | "light" | "dark";
export type LanguagePreference = "en" | "pt-BR" | "system";
export type DefaultAutonomy = Exclude<Autonomy, "full">;

export type UserSettings = {
  theme: Theme;
  language: LanguagePreference;
  agent: AgentKind;
  autonomy: DefaultAutonomy;
};

const KEY = "av.settings";

export const DEFAULT_SETTINGS: UserSettings = {
  theme: "system",
  language: "en",
  agent: "claude_code",
  autonomy: "edit",
};

function readValue(key: string): unknown {
  try {
    return JSON.parse(localStorage.getItem(key) ?? "null");
  } catch {
    return null;
  }
}

export function loadUserSettings(): UserSettings {
  const saved = readValue(KEY);
  const values = saved && typeof saved === "object" && !Array.isArray(saved)
    ? (saved as Partial<Record<keyof UserSettings, unknown>>)
    : { agent: readValue("av.agent"), autonomy: readValue("av.autonomy") };

  return {
    theme: values.theme === "light" || values.theme === "dark" ? values.theme : DEFAULT_SETTINGS.theme,
    language: values.language === "pt-BR" || values.language === "system"
      ? values.language
      : DEFAULT_SETTINGS.language,
    agent: isAgentKind(values.agent) ? values.agent : DEFAULT_SETTINGS.agent,
    autonomy: values.autonomy === "read_only" ? values.autonomy : DEFAULT_SETTINGS.autonomy,
  };
}

export function saveUserSettings(settings: UserSettings) {
  localStorage.setItem(KEY, JSON.stringify(settings));
}
