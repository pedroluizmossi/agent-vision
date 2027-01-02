import { useEffect, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { useMutation, useQuery } from "@tanstack/react-query";
import { Button } from "@ui-sdk/react/button";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "@ui-sdk/react/popover";
import { CircleDotIcon, FileIcon, GitBranchIcon, GitPullRequestIcon, ListTodoIcon, MessagesSquareIcon, PuzzleIcon, RefreshCwIcon, XIcon, type LucideIcon } from "lucide-react";
import { api } from "@/api";
import type { ContextRef, MessagePart } from "@/bindings/core";
import { PartBody, partIcon, usePartTitle } from "@/components/transcript/PartCard";
import { addParts, draftKey, excess, fits, isReference, MAX_PLUGINS, MAX_REFERENCES, NO_PARTS, type DraftPart } from "@/lib/draft-parts";
import { useDraftState } from "@/lib/drafts";
import { messageLang, returnable } from "@/lib/message";
import { contextKey, type ContextOption } from "@/lib/context/registry";

export function contextIcon(option: ContextOption) {
  switch (option.ref.kind) {
    case "project_file": return FileIcon;
    case "git": return GitBranchIcon;
    case "work_item": return CircleDotIcon;
    case "pull": return GitPullRequestIcon;
    case "plugin_item": return PuzzleIcon;
    case "task": return option.chat ? MessagesSquareIcon : ListTodoIcon;
  }
}

/** Um item no campo: o nome abre a prévia e o X o tira. */
function Chip({ icon: Icon, label, open, onOpenChange, remove, busy, children }: {
  icon: LucideIcon; label: string; open: boolean; onOpenChange: (open: boolean) => void; remove: () => void; busy: boolean; children: ReactNode;
}) {
  const { t } = useTranslation();
  return (
    <span className="border-line bg-muted inline-flex h-7 max-w-full min-w-0 items-center rounded-md border text-xs">
      <Popover open={open} onOpenChange={onOpenChange}>
        <PopoverTrigger className="hover:text-primary flex h-full min-h-0 min-w-0 items-center gap-1.5 border-0 bg-transparent py-0 ps-2 pe-1 text-xs font-normal shadow-none" aria-label={t("context.preview", { name: label })}>
          <Icon aria-hidden className="size-3.5 shrink-0" />
          <span className="max-w-52 min-w-0 truncate">{label}</span>
        </PopoverTrigger>
        <PopoverContent className="flex w-[min(28rem,90vw)] flex-col gap-2">
          <PopoverTitle className="truncate">{label}</PopoverTitle>
          {children}
        </PopoverContent>
      </Popover>
      <Button className="text-muted-fg hover:text-fg h-full min-h-0 w-6 shrink-0 border-0 bg-transparent p-0 shadow-none" aria-label={t("context.remove", { name: label })} onClick={remove} disabled={busy}>
        <XIcon aria-hidden className="size-3.5" />
      </Button>
    </span>
  );
}

/** O que foi escolhido no `@`: o conteúdo é lido no envio. */
function PickChip({ option, projectId, taskId, previews, ...chip }: {
  previews: WeakMap<ContextOption, string>;
  option: ContextOption; projectId?: string; taskId?: string; remove: () => void; busy: boolean;
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const preview = useQuery({
    queryKey: ["context-preview", projectId, taskId, option.ref],
    queryFn: () => api.resolveContext(projectId!, [option.ref], { taskId, lang: messageLang() }),
    enabled: open && !!projectId,
    retry: false,
    gcTime: 0,
  });
  const item = preview.data?.items[0];
  const shown = item?.text;
  useEffect(() => {
    if (open && shown && !preview.isFetching && !preview.isError) previews.set(option, shown);
  }, [open, shown, preview.isFetching, preview.isError, previews, option]);
  return (
    <Chip icon={contextIcon(option)} label={option.label} open={open} onOpenChange={setOpen} {...chip}>
      {preview.isFetching ? t("context.loading") : preview.isError ? t("context.failed") : item && (
        <div className="flex max-h-64 flex-col gap-2 overflow-auto"><PartBody part={{ type: "reference", ...item }} /></div>
      )}
      <p className="text-muted-fg text-xs">{t("context.refresh")}</p>
    </Chip>
  );
}

/** O que voltou de uma mensagem já enviada: vai com o conteúdo daquela vez, e uma referência pode ser lida de novo. */
export function PartChip({ part, projectId, taskId, replace, ...chip }: {
  part: MessagePart; projectId?: string; taskId?: string; replace: (part: MessagePart) => void; remove: () => void; busy: boolean;
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const title = usePartTitle()(part);
  const target = part.type === "reference" ? part.target : undefined;
  const project = target?.kind === "project_file" ? target.projectId : projectId;
  const update = useMutation({
    mutationFn: async (ref: ContextRef) => {
      const item = (await api.resolveContext(project!, [ref], { taskId, lang: messageLang() })).items[0];
      if (!item?.text.trim()) throw new Error();
      const changed = part.type === "reference" && item.text !== part.text;
      if (changed) replace({ type: "reference", ...item });
      return changed;
    },
  });
  return (
    <Chip icon={partIcon(part)} label={title} open={open} onOpenChange={setOpen} {...chip}>
      <div className="flex max-h-64 flex-col gap-2 overflow-auto"><PartBody part={part} /></div>
      <p className="text-muted-fg text-xs">{t("part.asSent")}</p>
      {target && project && (
        <div className="flex flex-wrap items-center gap-2">
          <Button className="h-7 gap-1.5 px-2 text-xs" disabled={chip.busy || update.isPending} onClick={() => update.mutate(target)}>
            <RefreshCwIcon aria-hidden className="size-3.5" />{t("part.update")}
          </Button>
          {update.isSuccess && <p role="status" className="text-xs">{t(update.data ? "part.updated" : "part.same")}</p>}
          {update.isError && <p role="alert" className="text-failed text-xs">{t("part.nowError")}</p>}
        </div>
      )}
    </Chip>
  );
}

interface ContextRefs {
  projectId?: string;
  taskId?: string;
  items: DraftPart[];
}
const NO_REFS: ContextRefs = { items: NO_PARTS };

/** Onde os chips ficam quando o rascunho é guardado com o texto (a conversa que já existe, `lib/task-workspace.tsx`). */
export interface PartsStore {
  items: DraftPart[];
  change: (next: (items: DraftPart[]) => DraftPart[]) => void;
}

/** As partes do campo: as referências do `@` e o que voltou de outra mensagem. Com `scope` (`lib/drafts.ts`), continuam nele depois de trocar de aba e voltar. */
export function useContextDraft({ projectId, taskId, scope, store }: { projectId?: string; taskId?: string; scope?: string; store?: PartsStore }) {
  const { t } = useTranslation();
  const [draft, setDraft] = useDraftState(scope, "context", NO_REFS);
  const [previews] = useState(() => new WeakMap<ContextOption, string>());
  const [busy, setBusy] = useState(false);
  // Nunca reaproveite referências ao trocar de projeto ou de conversa.
  const stale = draft !== NO_REFS && (draft.projectId !== projectId || draft.taskId !== taskId);
  useEffect(() => {
    if (stale) setDraft(NO_REFS);
  }, [stale, setDraft]);
  const items = store ? store.items : stale ? NO_PARTS : draft.items;
  const change = (next: (items: DraftPart[]) => DraftPart[]) => {
    if (store) return store.change(next);
    setDraft((current) => {
      const items = next(current.projectId === projectId && current.taskId === taskId ? current.items : NO_PARTS);
      return items.length ? { projectId, taskId, items } : NO_REFS;
    });
  };
  const full = items.filter(isReference).length >= MAX_REFERENCES;
  const over = excess(items);
  const add = (option: ContextOption) => {
    const key = contextKey(option.ref);
    if (busy || full || items.some((item) => draftKey(item) === key)) return;
    change((items) => [...items, { kind: "pick", option }]);
  };
  const [review, setReview] = useState<{ items: DraftPart[]; text: string[] }>();
  useEffect(() => {
    if (review && review.items !== items) setReview(undefined);
  }, [items, review]);

  /** As partes prontas para o envio: o que foi escolhido no `@` é lido agora; o que voltou vai como estava. */
  const resolve = async (): Promise<MessagePart[]> => {
    const picks = items.flatMap((item) => (item.kind === "pick" ? item.option : []));
    if (!picks.length) return returnable(items.flatMap((item) => (item.kind === "part" ? item.part : [])));
    setBusy(true);
    try {
      if (!projectId) throw new Error();
      const result = await api.resolveContext(projectId, picks.map((option) => option.ref), { taskId, lang: messageLang() });
      if (result.items.length !== picks.length || result.items.some((item) => !item.text?.trim())) throw new Error();
      const files = picks.flatMap((option, i) => option.ref.kind === "project_file" ? [{ option, text: result.items[i]!.text }] : []);
      if (files.some(({ option, text }) => previews.get(option) !== text)) {
        for (const { option, text } of files) previews.set(option, text);
        setReview({ items, text: files.map((file) => file.text) });
        throw new Error(t("ws.review"));
      }
      const read = new Map(picks.map((option, i) => [option, result.items[i]!]));
      return returnable(items.map((item) => (item.kind === "pick" ? { type: "reference", ...read.get(item.option)! } : item.part)));
    } catch (error) {
      if (error instanceof Error && error.message === t("ws.review")) throw error;
      throw new Error(t("context.failed"));
    } finally {
      setBusy(false);
    }
  };
  return {
    taskId, busy, add, resolve, items, hasItems: items.length > 0, full,
    /** Há itens demais: nada é enviado até tirar os que sobram. */
    over: over.references + over.plugins > 0,
    /** O que foi enviado sai; o que entrou enquanto isso fica. */
    clear: () => change((current) => current.filter((item) => !items.includes(item))),
    /** O ↑ trouxe um pedido: as partes dele no lugar das do anterior. */
    recall: (parts: MessagePart[]) => change((current) => addParts(current.filter((item) => item.kind === "pick" || !item.recalled), parts, true)),
    chips: items.length > 0 && (
      <div className="flex flex-wrap items-center gap-1 px-3 pt-2.5">
        {items.map((item, i) => {
          const common = { projectId, taskId, busy, remove: () => change((current) => current.filter((other) => other !== item)) };
          const key = draftKey(item) ?? `${i}-${item.kind === "part" && item.part.type}`;
          return item.kind === "pick"
            ? <PickChip key={key} previews={previews} option={item.option} {...common} />
            : <PartChip key={key} part={item.part} {...common} replace={(part) => change((current) => current.map((other) => (other === item ? { ...item, part } : other)))} />;
        })}
        {review?.items === items && <div className="bg-muted w-full rounded-md p-2 text-xs">
          <p>{t("ws.review")}</p>
          {review.text.map((value, i) => <pre key={i} className="max-h-40 overflow-auto whitespace-pre-wrap break-words">{value}</pre>)}
        </div>}
        {full && over.references === 0 && <span className="text-muted-fg text-xs">{t("context.limit")}</span>}
        {over.references > 0 && <p role="alert" className="text-failed w-full text-xs">{t("context.over.references", { count: over.references, max: MAX_REFERENCES })}</p>}
        {over.plugins > 0 && <p role="alert" className="text-failed w-full text-xs">{t("context.over.plugins", { count: over.plugins, max: MAX_PLUGINS })}</p>}
      </div>
    ),
  };
}

export type ContextDraft = ReturnType<typeof useContextDraft>;

/** Põe uma parte no campo de outro lugar da tela, pelo `scope` do rascunho dele. Devolve se coube. */
export function useCitePart(scope: string, projectId?: string) {
  const [draft, setDraft] = useDraftState(scope, "context", NO_REFS);
  return (part: MessagePart) => {
    const items = draft.projectId === projectId ? draft.items : NO_PARTS;
    const room = fits(items, part);
    if (room) setDraft({ projectId, items: addParts(items, [part]) });
    return room;
  };
}
