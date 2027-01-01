import { useMemo } from "react";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { DEFAULT_VIEWS, readViews, sameView, viewOf, type LiveView, type LiveViews } from "@/lib/live-view";

/** Como o usuário vê o Canvas, e as vistas que ele salvou. */
export function useLiveView() {
  const [stored, setStored] = usePersistentState<LiveViews>("av.live.view", DEFAULT_VIEWS);
  const views = useMemo(() => readViews(stored), [stored]);
  const { view, active, saved } = views;
  const origin = viewOf(views, active);
  return {
    view,
    saved,
    /** A vista de onde a da tela saiu; `changed`, se já não é igual a ela. */
    active: origin ? active : null,
    changed: !origin || !sameView(origin, view),
    change: (next: Partial<LiveView>) => setStored({ ...views, view: { ...view, ...next } }),
    use: (id: string) => {
      const next = viewOf(views, id);
      if (next) setStored({ ...views, view: next, active: id });
    },
    save: (name: string) => {
      const id = crypto.randomUUID();
      setStored({ view, active: id, saved: [...saved, { id, name, view }] });
    },
    update: () => setStored({ ...views, saved: saved.map((other) => (other.id === active ? { ...other, view } : other)) }),
    /** A tela continua como está. */
    remove: () => setStored({ view, active: "", saved: saved.filter((other) => other.id !== active) }),
  };
}
export type LiveViewState = ReturnType<typeof useLiveView>;
