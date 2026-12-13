import { useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import {
  Autocomplete,
  AutocompleteContent,
  AutocompleteInput,
  AutocompleteItem,
  AutocompleteList,
} from "@ui-sdk/react/autocomplete";
import { Button } from "@ui-sdk/react/button";
import { toast } from "@ui-sdk/react/toast";
import { TagIcon, XIcon } from "lucide-react";
import type { Task } from "@/api";
import { cx } from "@/lib/cx";
import { useAnnotateTask, useLabels } from "@/lib/daemon";
import { MAX_LABEL_LEN, MAX_LABELS, normalizeLabel } from "@/lib/labels";
import { defineControl } from "@/lib/control-actions";

const labelAction = defineControl("taskLabels.label", "contextMenu.actions");
const labelRemoveAction = defineControl("taskLabels.labelRemove", "task.labelRemove");


const CHIP = "border-line bg-muted text-muted-fg inline-flex max-w-full items-center gap-1 rounded-pill border px-2 text-xs leading-5";

/** Uma etiqueta como pílula. Com `onClick`, vira botão (no quadro, aplica o filtro). */
export function LabelChip({
  label,
  onClick,
  title,
  children,
  className,
}: {
  label: string;
  onClick?: () => void;
  title?: string;
  children?: ReactNode;
  className?: string;
}) {
  const content = (
    <>
      <span className="truncate">{label}</span>
      {children}
    </>
  );
  if (!onClick) return <span className={cx(CHIP, className)}>{content}</span>;
  return (
    <button
      type="button"
      title={title}
      aria-label={title}
      {...labelAction.button(onClick)}
      className={cx(CHIP, "hover:border-primary hover:text-fg cursor-pointer", className)}
    >
      {content}
    </button>
  );
}

/** Lista compacta de etiquetas (lateral e cartões). Nada quando a tarefa não tem nenhuma. */
export function LabelList({
  labels,
  onPick,
  className,
}: {
  labels: string[] | undefined;
  /** Clicar numa etiqueta; sem isso, as pílulas são só texto. */
  onPick?: (label: string) => void;
  className?: string;
}) {
  const { t } = useTranslation();
  if (!labels?.length) return null;
  return (
    <span className={cx("flex min-w-0 flex-wrap items-center gap-1", className)}>
      <span className="sr-only">{t("task.labelsList")} </span>
      {labels.map((label) => (
        <LabelChip
          key={label}
          label={label}
          onClick={onPick && (() => onPick(label))}
          title={onPick && t("board.filterByLabel", { label })}
        />
      ))}
    </span>
  );
}

/** Etiquetas da tarefa: pílulas com remover e um campo com sugestões das etiquetas em uso. */
export function TaskLabels({ task }: { task: Task }) {
  const { t } = useTranslation();
  const annotate = useAnnotateTask();
  const known = useLabels().data ?? [];
  const labels = task.labels ?? [];
  const [text, setText] = useState("");
  const [error, setError] = useState<string | null>(null);
  const suggestions = known.map((l) => l.label).filter((label) => !labels.includes(label));

  const save = async (next: string[]) => {
    try {
      await annotate.mutateAsync({ id: task.id, labels: next });
      return true;
    } catch (e) {
      toast.error(t("task.annotateError"), { description: e instanceof Error ? e.message : undefined });
      return false;
    }
  };

  const add = async (raw: string) => {
    const label = normalizeLabel(raw);
    if (label === "") return;
    if (label === null) return setError(t("task.labelInvalid", { max: MAX_LABEL_LEN }));
    if (labels.includes(label)) return setText("");
    if (labels.length >= MAX_LABELS) return setError(t("task.labelsFull", { max: MAX_LABELS }));
    setError(null);
    if (await save([...labels, label])) setText("");
  };

  return (
    <section aria-label={t("task.labels")} className="flex flex-col gap-1.5">
      <h3 className="flex items-center gap-1.5 text-sm font-medium">
        <TagIcon aria-hidden className="text-muted-fg size-3.5" />
        {t("task.labels")}
      </h3>
      {labels.length > 0 ? (
        <ul className="flex flex-wrap gap-1">
          {labels.map((label) => (
            <li key={label}>
              <LabelChip label={label} className="pe-0.5">
                <Button
                  aria-label={t("task.labelRemove", { label })}
                  title={t("task.labelRemove", { label })}
                  {...labelRemoveAction.button(() => void save(labels.filter((l) => l !== label)), { disabled: annotate.isPending })}
                  className="text-muted-fg size-4 min-h-0 shrink-0 rounded-pill border-0 bg-transparent p-0 shadow-none"
                >
                  <XIcon aria-hidden className="size-3" />
                </Button>
              </LabelChip>
            </li>
          ))}
        </ul>
      ) : (
        <p className="text-muted-fg text-xs">{t("task.labelsNone")}</p>
      )}
      {labels.length < MAX_LABELS && (
        <Autocomplete
          value={text}
          onValueChange={(value) => {
            setText(value);
            setError(null);
          }}
          onSubmit={(value, details) => {
            details.event?.preventDefault();
            void add(value);
          }}
          submitOnSelect
          disabled={annotate.isPending}
        >
          <AutocompleteInput
            aria-label={t("task.labelsAdd")}
            placeholder={t("task.labelsPlaceholder")}
            maxLength={MAX_LABEL_LEN + 8}
            className="h-8 text-sm"
          />
          {suggestions.length > 0 && (
            <AutocompleteContent>
              <AutocompleteList>
                {suggestions.map((label) => (
                  <AutocompleteItem key={label} value={label}>
                    {label}
                  </AutocompleteItem>
                ))}
              </AutocompleteList>
            </AutocompleteContent>
          )}
        </Autocomplete>
      )}
      <p role="status" className={cx("text-xs", error ? "text-failed" : "text-muted-fg")}>
        {error ?? t("task.labelsHint", { max: MAX_LABELS })}
      </p>
    </section>
  );
}
