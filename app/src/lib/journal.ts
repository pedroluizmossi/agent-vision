import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import {
  api,
  type JournalEntry,
  type JournalQuery,
  type JournalTarget,
  type OverviewRequest,
  type Summary,
  type SummaryItem,
  type SummarySettings,
} from "@/api";
import { useStartJob } from "@/lib/jobs";

/** Prefixo das consultas do diário: o aviso `journal_changed` do barramento invalida todas. */
export const JOURNAL_KEY = ["journal"] as const;
const SETTINGS_KEY = ["journal-settings"] as const;

export const journalKey = (query: JournalQuery) => [...JOURNAL_KEY, query] as const;

/** Entradas do diário (das mais novas para as mais antigas). */
export function useJournal(query: JournalQuery, enabled = true) {
  return useQuery({ queryKey: journalKey(query), queryFn: () => api.journal(query), enabled });
}

/** O filtro do diário de uma origem (tarefa ou sessão). */
export function targetQuery(target: JournalTarget): JournalQuery {
  if (target.kind === "task") return { task: target.task_id };
  if (target.kind === "session") return { agent: target.agent, session: target.session_id };
  return { project: target.project_id };
}

export function useSummarySettings() {
  return useQuery({ queryKey: SETTINGS_KEY, queryFn: api.summarySettings, retry: false });
}

export function useSaveSummarySettings() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (settings: SummarySettings) => api.saveSummarySettings(settings),
    onSuccess: (data) => qc.setQueryData(SETTINGS_KEY, data),
  });
}

export function useSummaryKey() {
  const qc = useQueryClient();
  const refresh = () => qc.invalidateQueries({ queryKey: SETTINGS_KEY });
  const save = useMutation({ mutationFn: ({ key, baseUrl }: { key: string; baseUrl?: string }) => api.saveSummaryKey(key, baseUrl), onSuccess: refresh });
  const remove = useMutation({ mutationFn: api.deleteSummaryKey, onSuccess: refresh });
  return { save, remove };
}

function useLanguage(): "pt-BR" | "en" {
  const { i18n } = useTranslation();
  return i18n.resolvedLanguage?.startsWith("pt") ? "pt-BR" : "en";
}

/** A chave da origem, como o daemon grava (`JournalTarget::key`): é o `target` dos jobs do diário. */
export function targetKey(target: JournalTarget): string {
  if (target.kind === "task") return `task:${target.task_id}`;
  if (target.kind === "session") return `session:${target.agent}:${target.session_id}`;
  return `project:${target.project_id}`;
}

/** Abre o job do resumo (`journal.summary`); o fim relê o diário (`lib/jobs.ts`). */
export function useCreateSummary() {
  const language = useLanguage();
  return useStartJob(({ target, update }: { target: JournalTarget; update: boolean }) => api.createSummary(target, update, language));
}

/** Abre o job do panorama (`journal.overview`). */
export function useCreateOverview() {
  const language = useLanguage();
  return useStartJob((request: OverviewRequest) => api.createOverview({ ...request, language }));
}

export function useDeleteJournal() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => api.deleteJournal(id),
    onSettled: () => qc.invalidateQueries({ queryKey: JOURNAL_KEY }),
  });
}

/** As seções do resumo, na ordem em que aparecem. */
export const SUMMARY_SECTIONS = ["requested", "done", "decisions", "pending", "files", "tests", "risks"] as const;
export type SummarySection = (typeof SUMMARY_SECTIONS)[number];

/** O `data` de uma entrada de resumo, conferido: o daemon guarda JSON livre. */
export function summaryOf(entry: JournalEntry | undefined): Summary | null {
  const data = entry?.data;
  if (!data || typeof data !== "object") return null;
  const record = data as Record<string, unknown>;
  const out = {} as Summary;
  for (const key of SUMMARY_SECTIONS) {
    const list = Array.isArray(record[key]) ? (record[key] as unknown[]) : [];
    out[key] = list.flatMap((item): SummaryItem[] => {
      if (!item || typeof item !== "object") return [];
      const { text, sources } = item as { text?: unknown; sources?: unknown };
      if (typeof text !== "string" || !text.trim()) return [];
      return [{ text, sources: Array.isArray(sources) ? sources.filter((s): s is number => typeof s === "number") : [] }];
    });
  }
  return out;
}

/** O resumo em Markdown, com os títulos das seções já traduzidos. Seções vazias ficam de fora. */
export function summaryMarkdown(summary: Summary, titles: Record<SummarySection, string>, heading?: string): string {
  const parts: string[] = heading ? [`# ${heading}`] : [];
  for (const key of SUMMARY_SECTIONS) {
    if (summary[key].length === 0) continue;
    parts.push(`## ${titles[key]}\n\n${summary[key].map((item) => `- ${item.text}`).join("\n")}`);
  }
  return parts.join("\n\n");
}

/** Rascunho de descrição de PR: o pedido como contexto, o feito, os testes e o que ainda falta. */
export function prDraft(summary: Summary, titles: Record<SummarySection, string>, title: string): string {
  const pick: SummarySection[] = ["requested", "done", "decisions", "tests", "pending", "risks"];
  const parts = [`# ${title}`];
  for (const key of pick) {
    if (summary[key].length === 0) continue;
    parts.push(`## ${titles[key]}\n\n${summary[key].map((item) => `- ${item.text}`).join("\n")}`);
  }
  return parts.join("\n\n");
}

/** Rascunho de mensagem de commit: uma linha de título (até 72 caracteres) e o feito em tópicos. */
export function commitDraft(summary: Summary, title: string): string {
  const first = (summary.done[0]?.text ?? summary.requested[0]?.text ?? title).replace(/\s+/g, " ").trim();
  const subject = first.length > 72 ? `${first.slice(0, 71).trimEnd()}…` : first;
  const body = summary.done.slice(summary.done[0]?.text === first ? 1 : 0).map((item) => `- ${item.text}`);
  return body.length > 0 ? `${subject}\n\n${body.join("\n")}` : subject;
}
