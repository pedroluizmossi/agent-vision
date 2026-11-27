import { createContext, useContext } from "react";
import { DEFAULT_SETTINGS, type UserSettings } from "@/lib/user-settings";

/** Configurações em vigor (com a prévia do diálogo), para componentes fundo na árvore. */
export const UserSettingsContext = createContext<UserSettings>(DEFAULT_SETTINGS);

export function useUserSettings() {
  return useContext(UserSettingsContext);
}

/** Muda e grava preferências fora do diálogo (como o botão de modo compacto do log dos serviços). */
export const UpdateUserSettingsContext = createContext<(patch: Partial<UserSettings>) => void>(() => {});

export function useUpdateUserSettings() {
  return useContext(UpdateUserSettingsContext);
}
