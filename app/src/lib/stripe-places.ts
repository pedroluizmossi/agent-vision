import { useEffect, useLayoutEffect, useRef } from "react";
import { defaultLayout, placesOf, samePlaces, toolWindows, type StripePlaces } from "@/lib/tool-windows";
import type { UserSettings } from "@/lib/user-settings";

/**
 * Mantém o lugar dos ícones das faixas ligado às preferências do daemon: aplica o que chegou de
 * outra janela, publica o que o usuário move e, na primeira abertura depois da atualização,
 * publica o lugar local se ninguém escolheu ainda (`places` nulo).
 */
export function useStripePlaces(
  places: StripePlaces | null,
  ready: boolean,
  update: (patch: Partial<UserSettings>) => void,
) {
  const migrated = useRef(false);

  useLayoutEffect(() => {
    if (places) toolWindows.applyPlaces(places);
  }, [places]);

  useEffect(() => toolWindows.onPlaced((stripePlaces) => update({ stripePlaces })), [update]);

  useEffect(() => {
    if (!ready || migrated.current) return;
    migrated.current = true;
    if (places !== null) return;
    const local = placesOf(toolWindows.get());
    if (!samePlaces(local, placesOf(defaultLayout()))) update({ stripePlaces: local });
  }, [ready, places, update]);
}
