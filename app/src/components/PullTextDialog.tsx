import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useQuery } from "@tanstack/react-query";
import { Button } from "@ui-sdk/react/button";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@ui-sdk/react/dialog";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { Textarea } from "@ui-sdk/react/textarea";
import { ApiError, api, type PullDraft, type Task } from "@/api";

/** O teto do daemon (`task_pull::MAX_GIVEN_TITLE_CHARS`). */
const MAX_TITLE = 200;

export interface PullWords { title: string; body: string }

/**
 * O título e a descrição do pull request para revisar: antes de abrir, os que o daemon montou; com ele aberto, os que estão
 * no serviço. `save` recebe o texto e o que o usuário viu.
 */
export function PullTextDialog({ task, close, save }: {
  task: Task;
  close: () => void;
  save: (words: PullWords, seen: PullDraft) => Promise<unknown>;
}) {
  const { t } = useTranslation();
  const [saving, setSaving] = useState(false);
  const editing = !!task.pull;
  // Lido a cada abertura e nunca por conta própria: uma releitura apagaria o que está sendo escrito.
  const draft = useQuery({
    queryKey: ["pullDraft", task.id], queryFn: () => api.taskPullDraft(task.id),
    gcTime: 0, staleTime: Infinity, retry: false, refetchOnWindowFocus: false, refetchOnReconnect: false,
  });
  return (
    <Dialog open onOpenChange={(next) => { if (!next && !saving) close(); }}>
      <DialogBackdrop />
      <DialogContent className="modal-md">
        <div className="space-y-1">
          <DialogTitle className="text-lg font-semibold">{t(editing ? "pull.edit" : "pull.open")}</DialogTitle>
          <DialogDescription className="text-muted-fg text-sm">
            {t(editing ? "pull.editDescription" : "pull.reviewDescription", { number: task.pull?.number })}
          </DialogDescription>
        </div>
        {draft.isFetching
          ? <p role="status" className="text-muted-fg text-sm">{t("pull.draftLoading")}</p>
          : draft.data
            ? <PullTextForm key={draft.dataUpdatedAt} draft={draft.data} editing={editing} saving={saving} setSaving={setSaving}
                close={close} save={save} reload={() => void draft.refetch()} />
            : <>
                <p role="alert" className="text-failed text-sm wrap-anywhere">{t("pull.draftError")}: {draft.error?.message}</p>
                <div className="flex justify-end gap-2">
                  <DialogClose>{t("task.cancel")}</DialogClose>
                  <Button onClick={() => void draft.refetch()}>{t("pull.retrySearch")}</Button>
                </div>
              </>}
      </DialogContent>
    </Dialog>
  );
}

function PullTextForm({ draft, editing, saving, setSaving, close, save, reload }: {
  draft: PullDraft; editing: boolean; saving: boolean; setSaving: (saving: boolean) => void;
  close: () => void; save: (words: PullWords, seen: PullDraft) => Promise<unknown>; reload: () => void;
}) {
  const { t } = useTranslation();
  const [title, setTitle] = useState(draft.title);
  const [body, setBody] = useState(draft.body);
  const [error, setError] = useState<Error>();
  const changed = title !== draft.title || body !== draft.body;
  const blocked = saving || !title.trim() || (editing && !changed);
  const submit = () => {
    if (blocked) return;
    setSaving(true);
    setError(undefined);
    save({ title, body }, draft).then(close, setError).finally(() => setSaving(false));
  };
  return (
    <form className="flex min-h-0 flex-col gap-4" onSubmit={(e) => { e.preventDefault(); submit(); }}>
      <Field>
        <FieldLabel>{t("pull.title")}</FieldLabel>
        <Input value={title} onValueChange={setTitle} maxLength={MAX_TITLE} disabled={saving} />
        {!editing && <FieldDescription>{t("pull.titleHint")}</FieldDescription>}
      </Field>
      <Field>
        <FieldLabel>{t("pull.body")}</FieldLabel>
        <Textarea rows={14} value={body} onValueChange={setBody} submitShortcut="mod+enter" onSubmit={submit} disabled={saving}
          className="font-mono text-xs" />
        <FieldDescription>{draft.template && `${t("pull.templateHint")} `}{t("pull.bodyHint")}</FieldDescription>
      </Field>
      {draft.suggested && body !== draft.suggested && (
        <Button className="self-start" disabled={saving} onClick={() => setBody(draft.suggested!)}>{t("pull.useSuggested")}</Button>
      )}
      {error && (
        <div role="alert" className="text-failed flex flex-col items-start gap-1.5 text-sm wrap-anywhere">
          <p>{t(editing ? "pull.editError" : "pull.publishError")}: {error.message}</p>
          {editing && error instanceof ApiError && error.status === 409 && (
            <Button onClick={reload}>{t("pull.reload")}</Button>
          )}
        </div>
      )}
      <div className="flex justify-end gap-2">
        <DialogClose disabled={saving}>{t("task.cancel")}</DialogClose>
        <Button type="submit" disabled={blocked} data-agent-confirm={t(editing ? "pull.editConfirm" : "pull.openConfirm")}
          className="bg-primary text-primary-fg border-primary">
          {t(editing ? "pull.save" : saving ? "pull.saving" : "pull.open")}
        </Button>
      </div>
    </form>
  );
}
