import { useSyncExternalStore } from "react";

/** Se a media query vale agora; acompanha mudanças. Sem `matchMedia` (jsdom), vale `fallback`. */
export function useMediaQuery(query: string, fallback = true) {
  return useSyncExternalStore(
    (notify) => {
      if (typeof matchMedia !== "function") return () => {};
      const media = matchMedia(query);
      media.addEventListener("change", notify);
      return () => media.removeEventListener("change", notify);
    },
    () => (typeof matchMedia === "function" ? matchMedia(query).matches : fallback),
    () => fallback,
  );
}
