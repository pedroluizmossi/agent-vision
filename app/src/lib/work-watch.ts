// Vigia dos work items (o daemon relê os boards e avisa o que mudou; `crates/daemon/src/work_watch.rs`).
// O aviso `work_watch_changed` do WebSocket invalida o estado da vigia e as listas dos projetos citados
// (`lib/daemon.ts`); o que é novo e o que já foi visto é do daemon, não do app.
import { useMutation, useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";
import type { TFunction } from "i18next";
import { api, type IntegrationProvider, type WorkItemChange, type WorkWatchStatus } from "@/api";
import { dayMonth, dueInstant } from "@/lib/format";
import { itemHome } from "@/lib/providers";

export const WORK_WATCH_KEY = ["work-watch"] as const;

export function useWorkWatch(enabled = true) {
  return useQuery({ queryKey: WORK_WATCH_KEY, queryFn: api.workWatch, staleTime: Infinity, retry: false, enabled });
}

type ItemRef = Pick<WorkItemChange, "provider" | "id" | "url">;

/** Onde o item mora: o mesmo número em outro repositório é outro item. */
const placeOf = (item: ItemRef) => itemHome(item.provider, item.url) ?? item.url;

const sameItem = (a: ItemRef, b: ItemRef) => a.provider === b.provider && a.id === b.id && placeOf(a) === placeOf(b);

/** Ids dos itens da fonte com mudança ainda não vista. */
export function unseenItems(status: WorkWatchStatus | undefined, provider: IntegrationProvider, projectId?: string | null): Set<string> {
  const out = new Set<string>();
  for (const change of status?.changes ?? []) {
    if (change.seen || change.provider !== provider || change.kind === "removed") continue;
    if (projectId && !change.projects.includes(projectId)) continue;
    out.add(change.id);
  }
  return out;
}

/** O item tem mudança ainda não vista, em qualquer projeto. */
export function isUnseen(status: WorkWatchStatus | undefined, item: ItemRef): boolean {
  return (status?.changes ?? []).some((change) => !change.seen && change.kind !== "removed" && sameItem(change, item));
}

/** Quantos itens, de qualquer fonte, têm mudança ainda não vista. */
export function unseenCount(status: WorkWatchStatus | undefined): number {
  const items = new Set<string>();
  for (const change of status?.changes ?? []) {
    if (!change.seen && change.kind !== "removed") items.add(`${change.provider}:${change.id}:${placeOf(change)}`);
  }
  return items.size;
}

/** A menção ainda não foi vista. */
export function unseenMention(status: WorkWatchStatus | undefined, provider: IntegrationProvider, id: string): boolean {
  return (status?.changes ?? []).some((c) => c.kind === "mentioned" && !c.seen && c.provider === provider && c.id === id);
}

/** A última leitura e o erro da fonte nos boards que o projeto vê (o mais antigo vale). */
export function boardCheck(status: WorkWatchStatus | undefined, provider: IntegrationProvider, projectId: string | null) {
  const boards = (status?.boards ?? []).filter((b) => b.provider === provider && (!projectId || b.projects.includes(projectId)));
  if (boards.length === 0) return null;
  const checked = boards.map((b) => b.checked_at).filter((at): at is string => !!at).sort()[0] ?? null;
  return { checkedAt: checked, error: boards.find((b) => b.error)?.error ?? null };
}

/** Uma linha sobre a mudança, para o aviso e a lista. */
export function changeText(change: WorkItemChange, t: TFunction): string {
  const value = (v: string | null) => (v == null || v === "" ? t("workWatch.none") : v);
  switch (change.kind) {
    case "commented":
      return t("workWatch.change.commented", { count: Number(change.to ?? 1) });
    case "due":
      return t("workWatch.change.due", { to: change.to ? dayMonth(dueInstant(change.to)) : t("workWatch.none") });
    case "blocked":
      return t(change.to === "true" ? "workWatch.change.blocked" : "workWatch.change.unblocked");
    case "state":
    case "column":
    case "assignee":
      return t(`workWatch.change.${change.kind}`, { from: value(change.from), to: value(change.to) });
    default:
      return t(`workWatch.change.${change.kind}`);
  }
}

/** Relê o estado da vigia e, das mudanças novas, as listas e os itens abertos dos projetos citados. */
export function applyWorkWatch(qc: QueryClient, changes: WorkItemChange[]) {
  void qc.invalidateQueries({ queryKey: WORK_WATCH_KEY });
  const projects = new Set(changes.flatMap((c) => c.projects));
  for (const projectId of projects) void qc.invalidateQueries({ queryKey: ["work-items", projectId] });
  for (const change of changes) {
    for (const projectId of change.projects) {
      void qc.invalidateQueries({ queryKey: ["work-item", projectId, change.provider, change.id] });
    }
  }
}

/** O usuário abriu o item: some o ponto de novo (o daemon avisa os outros clientes). */
export function useMarkWorkItemSeen() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ provider, id, url }: ItemRef) => api.markWorkItemSeen(provider, id, url),
    onMutate: (item) => {
      qc.setQueryData<WorkWatchStatus>(WORK_WATCH_KEY, (status) =>
        status && {
          ...status,
          changes: status.changes.map((c) => (sameItem(c, item) ? { ...c, seen: true } : c)),
        });
    },
  });
}
