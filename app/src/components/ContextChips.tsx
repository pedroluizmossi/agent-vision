import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQuery } from "@tanstack/react-query";
import { Button } from "@ui-sdk/react/button";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "@ui-sdk/react/popover";
import { CircleDotIcon, FileIcon, GitBranchIcon, GitPullRequestIcon, ListTodoIcon, MessagesSquareIcon, PuzzleIcon, XIcon } from "lucide-react";
import { api } from "@/api";
import { useDraftState } from "@/lib/drafts";
import { contextKey, type ContextOption } from "@/lib/context/registry";

const MAX_REFS = 5;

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

function ContextChip({ option, projectId, taskId, remove, busy, previews }: {
  previews: WeakMap<ContextOption, string>;
  option: ContextOption; projectId: string; taskId?: string; remove: () => void; busy: boolean;
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const preview = useQuery({
    queryKey: ["context-preview", projectId, taskId, option.ref],
    queryFn: () => api.resolveContext(projectId, [option.ref], taskId),
    enabled: open,
    retry: false,
    gcTime: 0,
  });
  const shown = preview.data?.items[0]?.text;
  useEffect(() => {
    if (open && shown && !preview.isFetching && !preview.isError) previews.set(option, shown);
  }, [open, shown, preview.isFetching, preview.isError, previews, option]);
  const Icon = contextIcon(option);
  return (
    <span className="border-line bg-muted inline-flex h-7 max-w-full items-center rounded-md border text-xs">
      <Popover open={open} onOpenChange={setOpen}>
        <PopoverTrigger className="hover:text-primary flex h-full min-h-0 min-w-0 items-center gap-1.5 border-0 bg-transparent py-0 ps-2 pe-1 text-xs font-normal shadow-none" aria-label={t("context.preview", { name: option.label })}>
          <Icon aria-hidden className="size-3.5 shrink-0" />
          <span className="max-w-52 truncate">{option.label}</span>
        </PopoverTrigger>
        <PopoverContent className="flex w-[min(28rem,90vw)] flex-col gap-2">
          <PopoverTitle className="truncate">{option.label}</PopoverTitle>
          {preview.isFetching ? t("context.loading") : preview.isError ? t("context.failed") : (
            <pre className="max-h-64 overflow-auto text-xs whitespace-pre-wrap break-words">{preview.data?.items[0]?.text}</pre>
          )}
          <p className="text-muted-fg text-xs">{t("context.refresh")}</p>
        </PopoverContent>
      </Popover>
      <Button className="text-muted-fg hover:text-fg h-full min-h-0 w-6 shrink-0 border-0 bg-transparent p-0 shadow-none" aria-label={t("context.remove", { name: option.label })} onClick={remove} disabled={busy}>
        <XIcon aria-hidden className="size-3.5" />
      </Button>
    </span>
  );
}

interface ContextRefs {
  projectId?: string;
  taskId?: string;
  items: ContextOption[];
}
const NO_REFS: ContextRefs = { items: [] };

/** As referências do `@` no campo. Com `scope` (`lib/drafts.ts`), continuam nele depois de trocar de aba e voltar. */
export function useContextDraft(projectId?: string, taskId?: string, scope?: string) {
  const { t } = useTranslation();
  const [draft, setDraft] = useDraftState(scope, "context", NO_REFS);
  const [previews] = useState(() => new WeakMap<ContextOption, string>());
  const [busy, setBusy] = useState(false);
  // Nunca reaproveite referências ao trocar de projeto ou de conversa.
  const stale = draft !== NO_REFS && (draft.projectId !== projectId || draft.taskId !== taskId);
  useEffect(() => {
    if (stale) setDraft(NO_REFS);
  }, [stale, setDraft]);
  const { items } = stale ? NO_REFS : draft;
  const clear = () => setDraft(current => current === draft ? NO_REFS : current);
  const add = (option: ContextOption) => {
    if (busy || items.length >= MAX_REFS || items.some(item => contextKey(item.ref) === contextKey(option.ref))) return;
    setDraft({ projectId, taskId, items: [...items, option] });
  };
  const [review, setReview] = useState<{ draft: typeof draft; text: string[] }>();
  useEffect(() => {
    if (review && review.draft !== draft) setReview(undefined);
  }, [draft, review]);
  const resolve = async (prompt: string) => {
    if (!items.length) return prompt;
    setBusy(true);
    try {
      if (!projectId) throw new Error();
      const result = await api.resolveContext(projectId, items.map(item => item.ref), taskId);
      if (result.items.length !== items.length || result.items.some(item => !item.text?.trim())) throw new Error();
      const files = items.flatMap((item, i) => item.ref.kind === "project_file" ? [{ item, text: result.items[i].text }] : []);
      if (files.some(({ item, text }) => previews.get(item) !== text)) {
        for (const { item, text } of files) previews.set(item, text);
        setReview({ draft, text: files.map(file => file.text) });
        throw new Error(t("ws.review"));
      }
      return prompt + "\n\n" + t("context.data") + "\n" + JSON.stringify(result.items);
    } catch (error) {
      if (error instanceof Error && error.message === t("ws.review")) throw error;
      throw new Error(t("context.failed"));
    } finally {
      setBusy(false);
    }
  };
  return {
    taskId, busy, add, resolve, clear, hasItems: items.length > 0, full: items.length >= MAX_REFS,
    chips: projectId && items.length > 0 && (
      <div className="flex flex-wrap items-center gap-1 px-3 pt-2.5">
        {items.map(option => (
          <ContextChip previews={previews} key={contextKey(option.ref)} option={option} projectId={projectId} taskId={taskId} busy={busy}
            remove={() => setDraft({ ...draft, items: items.filter(item => item !== option) })} />
        ))}
        {review?.draft === draft && <div className="bg-muted w-full rounded-md p-2 text-xs">
          <p>{t("ws.review")}</p>
          {review.text.map((value, i) => <pre key={i} className="max-h-40 overflow-auto whitespace-pre-wrap break-words">{value}</pre>)}
        </div>}
        {items.length >= MAX_REFS && <span className="text-muted-fg text-xs">{t("context.limit")}</span>}
      </div>
    ),
  };
}

export type ContextDraft = ReturnType<typeof useContextDraft>;
