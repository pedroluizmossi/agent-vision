import { createContext, useContext } from "react";
import { DEFAULT_SETTINGS, type UserSettings } from "@/lib/user-settings";

/** Configurações em vigor (com a prévia do diálogo), para componentes fundo na árvore. */
export const UserSettingsContext = createContext<UserSettings>(DEFAULT_SETTINGS);

export function useUserSettings() {
  return useContext(UserSettingsContext);
}
