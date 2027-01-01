import { useEffect, useRef, useState } from "react";

const write = (key: string, value: unknown) => {
  try {
    localStorage.setItem(key, JSON.stringify(value));
  } catch {
    // Armazenamento indisponível (janela privada): segue só em memória.
  }
};

const kind = (value: unknown) => (Array.isArray(value) ? "array" : value === null ? "null" : typeof value);

/** `delayMs` adia a gravação (ex.: rascunho digitado); o último valor é gravado ao desmontar. */
export function usePersistentState<T>(key: string, initial: T, delayMs = 0) {
  const [value, setValue] = useState<T>(() => {
    try {
      const raw = localStorage.getItem(key);
      if (!raw) return initial;
      const saved = JSON.parse(raw) as T;
      // Uma lista no lugar de um objeto (gravado à mão ou por outra versão) derrubaria a tela a cada abertura.
      return initial == null || kind(saved) === kind(initial) ? saved : initial;
    } catch {
      return initial;
    }
  });
  const pending = useRef<{ key: string; value: T } | null>(null);
  useEffect(() => {
    if (delayMs <= 0) {
      write(key, value);
      return;
    }
    pending.current = { key, value };
    const id = setTimeout(() => {
      write(key, value);
      pending.current = null;
    }, delayMs);
    return () => clearTimeout(id);
  }, [key, value, delayMs]);
  useEffect(
    () => () => {
      if (pending.current) write(pending.current.key, pending.current.value);
    },
    [],
  );
  return [value, setValue] as const;
}
