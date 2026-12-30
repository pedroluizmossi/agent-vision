import { useEffect, useRef, useState } from "react";
import { mergeShown, settleShown, type Shown } from "@/lib/live-presence";
import { reducedMotion } from "@/lib/use-flip";

/** Ao abrir a tela, as listas chegam em partes: nesse começo ninguém está chegando de verdade. */
const OPENING_MS = 2500;

/** Os itens com a chegada e a partida deles (`lib/live-presence.ts`). `items` precisa manter a identidade enquanto nada muda. */
export function usePresence<T extends { key: string }>(items: readonly T[]): Shown<T>[] {
  const opened = useRef(0);
  const [state, setState] = useState(() => ({ items, shown: mergeShown([], items, 0, true) }));
  let { shown } = state;
  if (state.items !== items) {
    const now = Date.now();
    shown = mergeShown(shown, items, now, opened.current === 0 || now - opened.current < OPENING_MS || reducedMotion());
    setState({ items, shown });
  }
  useEffect(() => {
    opened.current = Date.now();
  }, []);
  const next = Math.min(...shown.filter((entry) => entry.phase !== "here").map((entry) => entry.until));
  useEffect(() => {
    if (!Number.isFinite(next)) return;
    const timer = setTimeout(() => setState((old) => ({ ...old, shown: settleShown(old.shown, Date.now()) })), Math.max(0, next - Date.now()) + 10);
    return () => clearTimeout(timer);
  }, [next]);
  return shown;
}
