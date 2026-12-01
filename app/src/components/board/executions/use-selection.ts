import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { Task } from "@/api";
import { pruneSelection, rangeIds } from "@/lib/bulk";
import type { Selection } from "./list-view";

const NONE: ReadonlySet<string> = new Set();

/**
 * A seleção da lista: só ids em memória. Os grupos continuam vindo do daemon, e um id que
 * some de todos os grupos carregados sai da seleção.
 */
export function useSelection(): Selection {
  const [active, setActive] = useState(false);
  const [selected, setSelected] = useState(NONE);
  const [sources, setSources] = useState<Record<string, Map<string, Task>>>({});
  const anchor = useRef<string | null>(null);

  const stop = useCallback(() => {
    setActive(false);
    setSelected(NONE);
    anchor.current = null;
  }, []);

  const set = useCallback((ids: readonly string[], on: boolean) => {
    setSelected((current) => {
      const next = new Set(current);
      for (const id of ids) {
        if (on) next.add(id);
        else next.delete(id);
      }
      return next;
    });
  }, []);

  const register = useCallback((source: string, tasks: Map<string, Task>) => {
    setSources((current) => ({ ...current, [source]: tasks }));
    return () =>
      setSources((current) => {
        const { [source]: _, ...rest } = current;
        return rest;
      });
  }, []);

  const present = useMemo(() => {
    const all = new Map<string, Task>();
    for (const tasks of Object.values(sources)) for (const [id, task] of tasks) all.set(id, task);
    return all;
  }, [sources]);

  useEffect(() => {
    setSelected((current) => pruneSelection(current, new Set(present.keys())));
  }, [present]);

  return {
    active,
    selected,
    start: () => setActive(true),
    stop,
    set,
    pick: (column, id, on, range) => {
      set(range ? rangeIds(column, anchor.current, id) : [id], on);
      anchor.current = id;
    },
    register,
    tasks: () => [...selected].flatMap((id) => present.get(id) ?? []),
  };
}
