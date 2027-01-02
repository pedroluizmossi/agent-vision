import { useRef, useState, type RefObject } from "react";
import { useTranslation } from "react-i18next";
import { HistoryIcon, StarIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Field, FieldDescription, FieldError, FieldLabel } from "@ui-sdk/react/field";
import { Textarea } from "@ui-sdk/react/textarea";
import { toast } from "@ui-sdk/react/toast";
import { useFavoritePrompts, useSetFavoritePrompts } from "@/lib/daemon";
import { cx } from "@/lib/cx";
import { isFavorite, stepHistory, toggleFavorite } from "@/lib/prompt-history";
import { insertReference, typedMention } from "@/lib/file-match";
import { AttachButton, AttachmentStrip, type AttachmentDraft } from "@/components/ComposerParts";
import { ContextPicker } from "@/components/ContextPicker";
import { PromptMenu } from "./PromptMenu";

const ghostButton = "text-muted-fg h-auto border-transparent bg-transparent px-1.5 py-0.5 text-xs shadow-none";

/** As instruções: anexos (botão, colar ou arrastar), `@arquivo`, favoritos, prompts recentes (também por ↑/↓) e o erro do envio. */
export function PromptField({ projectId, prompt, onPromptChange, promptRef, history, historyIndex, onHistoryIndexChange, attachments, error, textOnly = false }: {
  projectId: string | undefined;
  prompt: string;
  onPromptChange: (prompt: string) => void;
  promptRef: RefObject<HTMLTextAreaElement | null>;
  history: string[];
  historyIndex: number;
  onHistoryIndexChange: (index: number) => void;
  attachments: AttachmentDraft;
  error: string | null;
  /** Para outra máquina vai só o texto: sem anexos nem `@arquivo`, que são deste computador. */
  textOnly?: boolean;
}) {
  const { t } = useTranslation();
  const favorites = useFavoritePrompts().data ?? [];
  const setFavorites = useSetFavoritePrompts();
  const favorite = isFavorite(favorites, prompt);
  // `@arquivo`: o seletor abre pelo botão ou ao digitar `@`; `mention` é a posição desse `@`.
  const [filePicker, setFilePicker] = useState(false);
  const [mention, setMention] = useState<number | null>(null);
  const caret = useRef(0);

  return (
    <Field invalid={error != null} className="flex min-h-64 flex-1 shrink-0 flex-col">
      <span className="flex flex-wrap items-center justify-between gap-2">
        <FieldLabel>{t("delegate.instructions")}</FieldLabel>
        <span className="flex items-center gap-1">
          {!textOnly && <AttachButton draft={attachments} className={ghostButton}>{t("delegate.attach")}</AttachButton>}
          {!textOnly && <ContextPicker
            projectId={projectId}
            open={filePicker}
            onOpenChange={(next) => {
              setFilePicker(next);
              if (!next) setMention(null);
            }}
            onPick={(path) => {
              const result = insertReference(prompt, path, mention != null ? { mention } : { caret: caret.current });
              onPromptChange(result.text);
              setMention(null);
              setFilePicker(false);
              requestAnimationFrame(() => {
                promptRef.current?.focus();
                promptRef.current?.setSelectionRange(result.caret, result.caret);
              });
            }}
          />}
          {prompt.trim() && (
            <Button
              aria-pressed={favorite}
              aria-label={t(favorite ? "delegate.unfavorite" : "delegate.favorite")}
              title={t(favorite ? "delegate.unfavorite" : "delegate.favorite")}
              onClick={() => setFavorites.mutate(toggleFavorite(favorites, prompt), {
                onError: (e) => toast.error(t("delegate.favoriteError"), { description: e.message }),
              })} disabled={setFavorites.isPending}
              className={ghostButton}
            >
              <StarIcon aria-hidden className={cx("size-3.5", favorite && "fill-current text-primary")} />
            </Button>
          )}
          <PromptMenu
            prompts={favorites}
            icon={<StarIcon aria-hidden className="size-3.5" />}
            label={t("delegate.favorites")}
            className={ghostButton}
            onPick={(text) => onPromptChange(text)}
          />
          <PromptMenu
            prompts={history}
            icon={<HistoryIcon aria-hidden className="size-3.5" />}
            label={t("delegate.recentPrompts")}
            className={ghostButton}
            onPick={(text, index) => {
              onPromptChange(text);
              onHistoryIndexChange(index);
            }}
          />
        </span>
      </span>
      {!textOnly && <AttachmentStrip draft={attachments} />}
      {textOnly && attachments.pending.length > 0 && <p role="status" className="text-cancelled text-xs">{t("remote.noAttachments", { count: attachments.pending.length })}</p>}
      <Textarea
        autoFocus
        rows={6}
        value={prompt}
        ref={promptRef}
        onValueChange={(value) => {
          const at = projectId && !textOnly ? typedMention(prompt, value) : null;
          onPromptChange(value);
          onHistoryIndexChange(-1);
          if (at != null) {
            setMention(at);
            setFilePicker(true);
          }
        }}
        {...(!textOnly && { onPaste: attachments.onPaste, onDragOver: attachments.onDragOver, onDrop: attachments.onDrop })}
        // Guarda o cursor ao sair do campo: o botão de arquivo insere ali.
        onBlur={(event: React.FocusEvent<HTMLTextAreaElement>) => {
          caret.current = event.currentTarget.selectionStart;
        }}
        onKeyDown={(event) => {
          // ↑/↓ percorrem os prompts recentes só com o campo vazio ou já navegando no histórico.
          if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return;
          if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
          // O pedido do histórico mudado por fora do teclado (`@arquivo`, favorito) já é texto da pessoa: ↑ não o troca.
          const at = historyIndex >= 0 && prompt === history[historyIndex] ? historyIndex : -1;
          if (prompt.trim() && at === -1) return;
          const next = stepHistory(at, event.key === "ArrowUp" ? 1 : -1, history.length);
          if (next === at) return;
          event.preventDefault();
          onHistoryIndexChange(next);
          onPromptChange(next === -1 ? "" : history[next]);
        }}
        submitShortcut="mod+enter"
        required
        placeholder={t("delegate.instructionsPlaceholder")}
        className="min-h-36 flex-1 resize-none font-mono text-sm leading-relaxed"
      />
      {attachments.error && <p role="alert" className="text-failed text-sm">{attachments.error}</p>}
      {error !== null ? (
        <FieldError match>
          {error ? t("projects.errorWithDetail", { message: t("delegate.submitError"), detail: error }) : t("delegate.submitError")}
        </FieldError>
      ) : (
        <FieldDescription>{t("delegate.submitShortcut")}</FieldDescription>
      )}
    </Field>
  );
}
