import { useEffect, useState } from "react";

/** O valor depois de `ms` sem mudar: para não perguntar a um serviço a cada tecla. */
export function useDebounced<T>(value: T, ms: number): T {
  const [debounced, setDebounced] = useState(value);
  useEffect(() => {
    const id = setTimeout(() => setDebounced(value), ms);
    return () => clearTimeout(id);
  }, [value, ms]);
  return debounced;
}
