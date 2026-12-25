import { useSyncExternalStore } from "react";
import { currentAppearance, subscribeAppearance } from "@/lib/appearance";

const observe = () => typeof matchMedia !== "undefined";
const idle = () => () => {};
const empty = () => "";

/** Muda quando o tema do app muda. */
export function useAppearance() {
  const on = observe();
  return useSyncExternalStore(on ? subscribeAppearance : idle, on ? currentAppearance : empty, empty);
}
