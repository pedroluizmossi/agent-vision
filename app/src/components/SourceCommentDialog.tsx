import { panelsAsText } from "@/lib/agent-panel-text";
import { useRef, useState } from "react";
import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import {
  createDialogController,
  Dialog,
  DialogBackdrop,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogTitle,
  DialogTrigger,
} from "@ui-sdk/react/dialog";
import { Field, FieldDescription, FieldError, FieldLabel } from "@ui-sdk/react/field";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import { Textarea } from "@ui-sdk/react/textarea";
import { toast } from "@ui-sdk/react/toast";
import { MessageSquareReplyIcon, SendIcon } from "lucide-react";
import { AGENT_LABEL, api, type Task } from "@/api";
import { costText, taskParts, useCostDisplay, type CostDisplay } from "@/lib/cost";
import { commentFormat, sourceCommentLabel } from "@/lib/work-item-sources";
import { WorkItemMarkdown } from "./WorkItemMarkdown";

/** Texto inicial do comentário: o resultado da tarefa, para o usuário revisar antes de enviar. */
export function defaultComment(task: Task, t: TFunction, mode: CostDisplay = "equivalent"): string {
  const lines = [
    t("sourceComment.header", { agent: AGENT_LABEL[task.agent], status: t(`task.status.${task.status}`) }),
    "",
    panelsAsText(task.summary?.trim() ?? "") || t("sourceComment.noSummary"),
  ];
  const extra = [
    task.worktree ? t("sourceComment.branch", { branch: task.worktree.branch }) : null,
    costText(taskParts(task), mode) != null ? t("sourceComment.cost", { cost: costText(taskParts(task), mode) }) : null,
  ].filter(Boolean);
  if (extra.length) lines.push("", extra.join(" · "));
  return lines.join("\n");
}

const newController = () => createDialogController();
export type DialogController = ReturnType<typeof newController>;

/** Sem `controller`, traz o próprio botão; com ele, quem abre é quem tem o controller (ex.: um item de menu). */
export function SourceCommentDialog({ task, controller }: { task: Task; controller?: DialogController }) {
  const { t } = useTranslation();
  const costMode = useCostDisplay();
  const [own] = useState(() => createDialogController());
  const dialog = controller ?? own;
  const [body, setBody] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [preview, setPreview] = useState(false);
  const [sending, setSending] = useState(false);
  const source = task.source!;
  // O estado só desliga o botão no próximo quadro, e o Ctrl+Enter não passa por ele.
  const busy = useRef(false);
  const send = async () => {
    if (busy.current || !body.trim()) return;
    busy.current = true;
    setSending(true);
    setError(null);
    try {
      await api.commentOnSource(task.id, body);
      dialog.close();
      toast.success(t("sourceComment.sent", { title: source.title }));
    } catch (e) {
      setError(e instanceof Error ? e.message : "");
    } finally {
      busy.current = false;
      setSending(false);
    }
  };
  return (
    <Dialog controller={dialog} onOpenChange={(next) => {
      if (next) {
        setPreview(false);
        setBody(defaultComment(task, t, costMode));
        setError(null);
      }
    }}>
      {!controller && (
        <DialogTrigger>
          <MessageSquareReplyIcon aria-hidden /> {sourceCommentLabel(t, source.provider)}
        </DialogTrigger>
      )}
      <DialogBackdrop />
      <DialogContent className="modal-sm">
        <form className="flex flex-col gap-4" onSubmit={(e) => {
          e.preventDefault();
          void send();
        }}>
          <div className="space-y-1">
            <DialogTitle className="text-lg font-semibold">{sourceCommentLabel(t, source.provider)}</DialogTitle>
            <DialogDescription className="text-muted-fg text-sm">
              {t("sourceComment.description", { title: source.title })}
            </DialogDescription>
          </div>
          <Field invalid={error != null}>
            <FieldLabel>{t("sourceComment.body")}</FieldLabel>
            <SegmentedControl aria-label={t("sourceComment.mode")} value={preview ? "preview" : "edit"}
              onValueChange={(value) => value && setPreview(value === "preview")} className="self-start text-xs">
              <SegmentedControlIndicator />
              <SegmentedControlItem value="edit">{t("sourceComment.edit")}</SegmentedControlItem>
              <SegmentedControlItem value="preview">{t("sourceComment.preview")}</SegmentedControlItem>
            </SegmentedControl>
            {preview ? (
              <div role="region" aria-label={t("sourceComment.preview")} tabIndex={0}
                className="border-line max-h-96 min-h-40 overflow-y-auto rounded-lg border px-3 py-2 text-sm">
                {commentFormat(source.provider) === "markdown"
                  ? <WorkItemMarkdown text={body} />
                  : <p className="whitespace-pre-wrap wrap-anywhere">{body}</p>}
              </div>
            ) : (
              <Textarea rows={8} value={body} onValueChange={setBody} submitShortcut="mod+enter" required />
            )}
            {preview && commentFormat(source.provider) === "plain" && (
              <FieldDescription>{t("sourceComment.plainHint")}</FieldDescription>
            )}
            {error !== null
              ? <FieldError match>{error || t("sourceComment.error")}</FieldError>
              : <FieldDescription>{t("sourceComment.hint")}</FieldDescription>}
          </Field>
          <div className="flex justify-end gap-2">
            <DialogClose>{t("projects.cancel")}</DialogClose>
            <Button type="submit" disabled={sending || !body.trim()} className="bg-primary text-primary-fg border-primary">
              <SendIcon aria-hidden /> {t("sourceComment.send")}
            </Button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}
