import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useQuery } from "@tanstack/react-query";
import { Button } from "@ui-sdk/react/button";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "@ui-sdk/react/popover";
import { GitBranchIcon, ListTodoIcon, MessagesSquareIcon, XIcon } from "lucide-react";
import { api } from "@/api";
import { contextKey, type ContextOption } from "@/lib/context/registry";
import { defineControl } from "@/lib/control-actions";

const removeAction = defineControl("contextChips.remove", "context.remove");


const MAX_REFS = 5;

export function contextIcon(option: ContextOption) {
  return option.ref.kind === "git" ? GitBranchIcon : option.chat ? MessagesSquareIcon : ListTodoIcon;
}

function ContextChip({ option, projectId, taskId, remove, busy }: {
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
  const Icon = contextIcon(option);
  return (
    <span className="border-line bg-muted inline-flex max-w-full items-center rounded-md border text-xs">
      <Popover open={open} onOpenChange={setOpen}>
        <PopoverTrigger className="hover:text-primary flex min-w-0 items-center gap-1 px-2 py-1" aria-label={t("context.preview", { name: option.label })}>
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
      <Button className="text-muted-fg hover:text-fg p-1" aria-label={t("context.remove", { name: option.label })} {...removeAction.button(remove, { disabled: busy })}>
        <XIcon aria-hidden className="size-3.5" />
      </Button>
    </span>
  );
}

export function useContextDraft(projectId?: string, taskId?: string) {
  const { t } = useTranslation();
  const [draft, setDraft] = useState<{ projectId?: string; taskId?: string; items: ContextOption[] }>({ projectId, taskId, items: [] });
  const [busy, setBusy] = useState(false);
  // Nunca reaproveite referências ao trocar de projeto ou de conversa.
  if (draft.projectId !== projectId || draft.taskId !== taskId) setDraft({ projectId, taskId, items: [] });
  const { items } = draft;
  const clear = () => setDraft(current => current === draft ? { ...current, items: [] } : current);
  const add = (option: ContextOption) => {
    if (busy || items.length >= MAX_REFS || items.some(item => contextKey(item.ref) === contextKey(option.ref))) return;
    setDraft({ ...draft, items: [...items, option] });
  };
  const resolve = async (prompt: string) => {
    if (!items.length) return prompt;
    setBusy(true);
    try {
      if (!projectId) throw new Error();
      const result = await api.resolveContext(projectId, items.map(item => item.ref), taskId);
      if (result.items.length !== items.length || result.items.some(item => !item.text?.trim())) throw new Error();
      return prompt + "\n\n" + t("context.data") + "\n" + JSON.stringify(result.items);
    } catch {
      throw new Error(t("context.failed"));
    } finally {
      setBusy(false);
    }
  };
  return {
    taskId, busy, add, resolve, clear, hasItems: items.length > 0, full: items.length >= MAX_REFS,
    chips: projectId && items.length > 0 && (
      <div className="flex flex-wrap items-center gap-1 px-3 pt-2">
        {items.map(option => (
          <ContextChip key={contextKey(option.ref)} option={option} projectId={projectId} taskId={taskId} busy={busy}
            remove={() => setDraft({ ...draft, items: items.filter(item => item !== option) })} />
        ))}
        {items.length >= MAX_REFS && <span className="text-muted-fg text-xs">{t("context.limit")}</span>}
      </div>
    ),
  };
}

export type ContextDraft = ReturnType<typeof useContextDraft>;
