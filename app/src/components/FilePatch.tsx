import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Textarea } from "@ui-sdk/react/textarea";
import { MessageSquarePlusIcon, XIcon } from "lucide-react";
import { cx } from "@/lib/cx";
import { patchLines, type ReviewComment } from "@/lib/review-comments";
import { defineControl } from "@/lib/control-actions";

const commentLineAction = defineControl("filePatch.commentLine", "review.commentLine");
const removeCommentAction = defineControl("filePatch.removeComment", "review.removeComment");
const cancelAction = defineControl("filePatch.cancel", "projects.cancel");
const addCommentAction = defineControl("filePatch.addComment", "review.addComment");


export interface PatchComments {
  path: string;
  comments: ReviewComment[];
  onChange: (comments: ReviewComment[]) => void;
}

// Pula o cabeçalho do git (`diff --git`, `index`, `---`, `+++`): o caminho já está no título.
export function FilePatch({ text, commenting }: { text: string; commenting?: PatchComments }) {
  const { t } = useTranslation();
  const lines = patchLines(text);
  const [editing, setEditing] = useState<number | null>(null);
  const [draft, setDraft] = useState("");
  const mine = commenting?.comments.filter((c) => c.path === commenting.path) ?? [];

  const save = (index: number) => {
    const target = lines[index];
    if (!commenting || target.line == null || !draft.trim()) return;
    commenting.onChange([
      ...commenting.comments,
      { path: commenting.path, line: target.line, kind: target.kind, code: target.text, text: draft.trim() },
    ]);
    setEditing(null);
    setDraft("");
  };

  return (
    <div className="overflow-x-auto py-2 font-mono text-xs leading-5">
      {lines.map((line) => {
        const here = mine.filter((c) => c.line === line.line && c.kind === line.kind && c.code === line.text);
        return (
          // As linhas de um patch não têm identidade além da posição.
          <div key={line.index}>
            <div
              className={cx(
                "group flex min-w-max items-start",
                line.kind === "add" && "bg-completed/15",
                line.kind === "del" && "bg-failed/15",
                line.kind === "hunk" && "text-muted-fg",
              )}
            >
              {commenting && (
                <span className="w-6 shrink-0">
                  {line.line != null && (
                    <Button
                      aria-label={t("review.commentLine", { line: line.line })}
                      title={t("review.commentLine", { line: line.line })}
                      {...commentLineAction.button(() => {
                        setEditing(line.index);
                        setDraft("");
                      })}
                      className="text-muted-fg h-5 border-transparent bg-transparent p-0.5 opacity-0 shadow-none group-hover:opacity-100 focus-visible:opacity-100"
                    >
                      <MessageSquarePlusIcon aria-hidden className="size-3" />
                    </Button>
                  )}
                </span>
              )}
              <span className={cx("whitespace-pre", commenting ? "pe-3" : "px-3")}>{line.text || " "}</span>
            </div>
            {here.map((comment) => (
              <div key={`${comment.line}-${comment.text}`} className="border-primary bg-muted mx-3 my-1 flex items-start gap-2 rounded-md border-s-2 px-2 py-1 font-sans whitespace-pre-wrap">
                <span className="min-w-0 flex-1">{comment.text}</span>
                <Button
                  aria-label={t("review.removeComment", { line: comment.line })}
                  title={t("review.removeComment", { line: comment.line })}
                  {...removeCommentAction.button(() => commenting!.onChange(commenting!.comments.filter((c) => c !== comment)))}
                  className="text-muted-fg h-5 border-transparent bg-transparent p-0.5 shadow-none"
                >
                  <XIcon aria-hidden className="size-3" />
                </Button>
              </div>
            ))}
            {editing === line.index && (
              <div className="mx-3 my-1 flex flex-col gap-2 font-sans">
                <Textarea
                  autoFocus
                  rows={2}
                  aria-label={t("review.commentLabel", { path: commenting?.path, line: line.line })}
                  value={draft}
                  onValueChange={setDraft}
                  submitShortcut="mod+enter"
                  onSubmit={() => save(line.index)}
                  placeholder={t("review.commentPlaceholder")}
                />
                <span className="flex justify-end gap-2">
                  <Button {...cancelAction.button(() => setEditing(null))}>{t("projects.cancel")}</Button>
                  <Button {...addCommentAction.button(() => save(line.index), { disabled: !draft.trim() })} className="bg-primary text-primary-fg border-primary">
                    {t("review.addComment")}
                  </Button>
                </span>
              </div>
            )}
          </div>
        );
      })}
    </div>
  );
}
