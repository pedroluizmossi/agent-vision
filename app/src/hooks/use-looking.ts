import { useSyncExternalStore } from "react";

/** A janela está visível e em foco. */
export const looking = () => document.visibilityState === "visible" && document.hasFocus();

function subscribe(listener: () => void) {
  window.addEventListener("focus", listener);
  window.addEventListener("blur", listener);
  document.addEventListener("visibilitychange", listener);
  return () => {
    window.removeEventListener("focus", listener);
    window.removeEventListener("blur", listener);
    document.removeEventListener("visibilitychange", listener);
  };
}

/** O usuário está com a janela do app em foco. */
export const useLooking = () => useSyncExternalStore(subscribe, looking);
