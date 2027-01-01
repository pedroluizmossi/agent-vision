import { memo, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Textarea } from "@ui-sdk/react/textarea";
import { MessageSquarePlusIcon, XIcon } from "lucide-react";
import { cx } from "@/lib/cx";
import { patchLines, type PatchLine, type ReviewComment } from "@/lib/review-comments";

export interface PatchComments {
  path: string;
  comments: ReviewComment[];
  onChange: (comments: ReviewComment[]) => void;
}

type Target = Pick<PatchLine, "kind" | "line" | "text">;
const sameLine = (a: Target, b: Target) => a.line === b.line && a.kind === b.kind && a.text === b.text;

// Pula o cabeçalho do git (`diff --git`, `index`, `---`, `+++`): o caminho já está no título.
export function FilePatch({ text, commenting }: { text: string; commenting?: PatchComments }) {
  const { t } = useTranslation();
  const lines = useMemo(() => patchLines(text), [text]);
  // A linha, e não a posição dela: o patch relido com o agent trabalhando pode ter linhas a mais antes.
  const [editing, setEditing] = useState<Target | null>(null);
  // Escolher outra linha leva junto o texto já começado; só cancelar ou guardar o esvazia.
  const [draft, setDraft] = useState("");
  const mine = commenting?.comments.filter((c) => c.path === commenting.path) ?? [];
  const edited = editing && (lines.find((line) => sameLine(line, editing)) ?? moved(lines, editing));
  // Onde cada comentário aparece: na linha dele, para onde ela foi ou, se saiu do patch, antes de tudo. Ele
  // continua contado no envio, então precisa continuar à vista para poder ser tirado.
  const placed = mine.map((comment) => {
    const target = { kind: comment.kind, line: comment.line, text: comment.code };
    return { comment, at: lines.find((line) => sameLine(line, target)) ?? moved(lines, target) };
  });
  const note = (comment: ReviewComment) => (
    <div key={`${comment.line}-${comment.text}`} className="border-primary bg-muted mx-3 my-1 flex items-start gap-2 rounded-md border-s-2 px-2 py-1 font-sans whitespace-pre-wrap">
      <span className="min-w-0 flex-1">{comment.text}</span>
      <Button
        aria-label={t("review.removeComment", { line: comment.line })}
        title={t("review.removeComment", { line: comment.line })}
        onClick={() => commenting!.onChange(commenting!.comments.filter((c) => c !== comment))}
        className="text-muted-fg h-5 border-transparent bg-transparent p-0.5 shadow-none"
      >
        <XIcon aria-hidden className="size-3" />
      </Button>
    </div>
  );

  const cancel = () => {
    setEditing(null);
    setDraft("");
  };
  const save = (target: PatchLine) => {
    if (!commenting || target.line == null || !draft.trim()) return;
    commenting.onChange([
      ...commenting.comments,
      { path: commenting.path, line: target.line, kind: target.kind, code: target.text, text: draft.trim() },
    ]);
    cancel();
  };

  return (
    <div className="overflow-x-auto py-2 font-mono text-xs leading-5">
      {placed.filter(({ at }) => !at).map(({ comment }) => note(comment))}
      {lines.map((line) => {
        const here = placed.filter(({ at }) => at === line);
        return (
          // As linhas de um patch não têm identidade além da posição.
          <div key={line.index}>
            <PatchRow line={line} onComment={commenting && setEditing} />
            {here.map(({ comment }) => note(comment))}
            {edited === line && (
              <div className="mx-3 my-1 flex flex-col gap-2 font-sans">
                <Textarea
                  autoFocus
                  rows={2}
                  aria-label={t("review.commentLabel", { path: commenting?.path, line: line.line })}
                  value={draft}
                  onValueChange={setDraft}
                  submitShortcut="mod+enter"
                  onSubmit={() => save(line)}
                  placeholder={t("review.commentPlaceholder")}
                />
                <span className="flex justify-end gap-2">
                  <Button onClick={cancel}>{t("projects.cancel")}</Button>
                  <Button onClick={() => save(line)} disabled={!draft.trim()} className="bg-primary text-primary-fg border-primary">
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

/** A linha com o mesmo conteúdo mais perto de onde ela estava; `undefined` se saiu do patch. */
function moved(lines: PatchLine[], from: Target): PatchLine | undefined {
  const away = (line: PatchLine) => Math.abs((line.line ?? 0) - (from.line ?? 0));
  return lines
    .filter((line) => line.line != null && line.kind === from.kind && line.text === from.text)
    .reduce<PatchLine | undefined>((best, line) => (best && away(best) <= away(line) ? best : line), undefined);
}

/** Memoizada: digitar um comentário não refaz as linhas do patch, que podem ser milhares. */
const PatchRow = memo(function PatchRow({ line, onComment }: { line: PatchLine; onComment?: (line: PatchLine) => void }) {
  const { t } = useTranslation();
  return (
    <div
      className={cx(
        "group flex min-w-max items-start",
        line.kind === "add" && "bg-completed/15",
        line.kind === "del" && "bg-failed/15",
        line.kind === "hunk" && "text-muted-fg",
      )}
    >
      {onComment && (
        <span className="w-6 shrink-0">
          {line.line != null && (
            <Button
              aria-label={t("review.commentLine", { line: line.line })}
              title={t("review.commentLine", { line: line.line })}
              onClick={() => onComment(line)}
              className="text-muted-fg h-5 border-transparent bg-transparent p-0.5 opacity-0 shadow-none group-hover:opacity-100 focus-visible:opacity-100"
            >
              <MessageSquarePlusIcon aria-hidden className="size-3" />
            </Button>
          )}
        </span>
      )}
      <span className={cx("whitespace-pre", onComment ? "pe-3" : "px-3")}>{line.text || " "}</span>
    </div>
  );
});
