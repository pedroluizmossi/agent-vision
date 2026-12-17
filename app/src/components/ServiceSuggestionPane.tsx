import { useState } from "react";
import { useTranslation } from "react-i18next";
import { PencilIcon, PlayIcon, PlusIcon, TriangleAlertIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Input } from "@ui-sdk/react/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import type { Project, ServiceSuggestion } from "@/api";
import { cx } from "@/lib/cx";
import { isWindowsPath, parentPath } from "@/lib/paths";
import { useServiceProfiles, useServiceSuggestions } from "@/lib/services";
import { suggestionKey, warningText } from "./ServiceDialog";

/** Com poucas sugestões a lista inteira cabe na tela: o filtro só ocuparia espaço. */
const FILTER_FROM = 6;

/** As duas últimas pastas bastam para reconhecer o grupo; o caminho inteiro fica no `title`. */
const shortPath = (path: string) => path.split(isWindowsPath(path) ? /[\\/]/ : "/").slice(-2).join("/");

function groupByFolder(list: ServiceSuggestion[]): [string, ServiceSuggestion[]][] {
  // A ordem do daemon vale: ele põe na frente as sugestões mais prováveis.
  const groups = new Map<string, ServiceSuggestion[]>();
  for (const suggestion of list) {
    // É pela pasta que contém a do serviço que se procura ("o front do pedidos").
    const folder = parentPath(suggestion.cwd);
    groups.set(folder, [...(groups.get(folder) ?? []), suggestion]);
  }
  return [...groups];
}

function useProfileLabel() {
  const profiles = useServiceProfiles().data;
  return (id: string) => profiles?.find((profile) => profile.id === id)?.label ?? id;
}

/**
 * Sugestões de um projeto na coluna da esquerda da janela Serviços: uma linha por sugestão, agrupadas
 * por pasta. Escolher só mostra o detalhe ao lado (`SuggestionDetail`); nada é criado daqui.
 */
export function SuggestionList({
  projects,
  projectId,
  onProject,
  selected,
  onSelect,
}: {
  projects: Project[];
  projectId: string;
  onProject: (id: string) => void;
  selected: ServiceSuggestion | null;
  onSelect: (suggestion: ServiceSuggestion) => void;
}) {
  const { t } = useTranslation();
  const suggestions = useServiceSuggestions(projectId);
  const labelOf = useProfileLabel();
  const [filter, setFilter] = useState("");
  const list = suggestions.data ?? [];
  const filterable = list.length >= FILTER_FROM;
  const words = filterable ? filter.toLowerCase().split(/\s+/).filter(Boolean) : [];
  const shown = list.filter((s) => {
    const text = `${s.name} ${s.cwd} ${s.command} ${labelOf(s.profile)}`.toLowerCase();
    return words.every((word) => text.includes(word));
  });
  const note = "text-muted-fg px-3 py-1 text-xs";
  return (
    <section aria-label={t("services.suggestions")} className="flex min-w-0 flex-col gap-1">
      {(projects.length > 1 || filterable) && (
        <div className="bg-bg sticky top-0 z-10 flex flex-col gap-2 px-3 py-2">
          {projects.length > 1 && (
            <div className="flex min-w-0 items-center gap-2">
              <span aria-hidden className="text-muted-fg shrink-0 text-xs">{t("services.form.projectLabel")}</span>
              <Select
                value={projectId}
                onValueChange={(value) => {
                  if (typeof value !== "string") return;
                  setFilter("");
                  onProject(value);
                }}
                items={projects.map((p) => ({ value: p.id, label: p.name }))}
              >
                <SelectTrigger aria-label={t("services.suggestionsFor")} className="min-w-0 flex-1 justify-between text-xs">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {projects.map((p) => (
                    <SelectItem key={p.id} value={p.id}>{p.name}</SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </div>
          )}
          {filterable && (
            <Input
              type="search"
              value={filter}
              onChange={(e) => setFilter(e.target.value)}
              aria-label={t("services.suggestionsFilter")}
              placeholder={t("services.suggestionsFilter")}
              className="w-full min-w-0 text-xs"
            />
          )}
        </div>
      )}
      {suggestions.isPending ? (
        <p role="status" className={cx(note, "av-shimmer")}>{t("services.suggestionsLoading")}</p>
      ) : suggestions.isError ? (
        <p className={note}>{t("services.suggestionsError", { message: suggestions.error.message })}</p>
      ) : list.length === 0 ? (
        <p className={note}>{t("services.suggestionsEmpty")}</p>
      ) : shown.length === 0 ? (
        <p role="status" className={note}>{t("services.suggestionsNoMatch")}</p>
      ) : (
        groupByFolder(shown).map(([folder, entries]) => (
          <div key={folder}>
            <p title={folder || undefined} className="text-muted-fg truncate px-3 py-1 text-xs font-medium">
              {folder ? shortPath(folder) : t("services.form.cwdPlaceholder")}
            </p>
            <ul>
              {entries.map((entry) => {
                const active = !!selected && suggestionKey(selected) === suggestionKey(entry);
                return (
                  <li key={suggestionKey(entry)} className={cx("px-2", active && "bg-muted")}>
                    <button
                      type="button"
                      aria-current={active || undefined}
                      title={entry.cwd || undefined}
                      onClick={() => onSelect(entry)}
                      className="hover:bg-muted focus-visible:outline-primary flex w-full min-w-0 items-center gap-2 rounded-md px-2 py-1 text-start focus-visible:outline-2"
                    >
                      <span className="min-w-0 flex-1 truncate text-sm">{entry.name}</span>
                      {entry.warning && (
                        <TriangleAlertIcon aria-label={t("services.suggestionWarning")} className="text-cancelled size-3.5 shrink-0" />
                      )}
                      <span className="text-muted-fg shrink-0 text-xs">{labelOf(entry.profile)}</span>
                    </button>
                  </li>
                );
              })}
            </ul>
          </div>
        ))
      )}
    </section>
  );
}

/**
 * A revisão de uma sugestão antes de criar: o que vem dos arquivos do projeto não é confiável, então
 * o comando, a pasta e a preparação aparecem inteiros, sem corte, ao lado dos botões que os usam.
 */
export function SuggestionDetail({
  suggestion,
  pending,
  error,
  onCreate,
  onEdit,
}: {
  suggestion: ServiceSuggestion;
  pending: boolean;
  error: string | null;
  onCreate: (start: boolean) => void;
  onEdit: () => void;
}) {
  const { t } = useTranslation();
  const labelOf = useProfileLabel();
  const env = Object.keys(suggestion.env);
  const { prepare } = suggestion;
  const rows: [label: string, value: string | null | undefined][] = [
    [t("services.form.command"), suggestion.command],
    [t("services.form.cwd"), suggestion.cwd || t("services.form.cwdPlaceholder")],
    [t("services.form.prepareCommand"), prepare?.command],
    [t("services.form.prepareCwd"), prepare && (prepare.cwd || t("services.form.cwdPlaceholder"))],
    // Só os nomes, como no formulário, que mascara os valores: "Editar" os revela.
    [t("services.form.env"), env.join(", ")],
    [t("services.form.envFile"), suggestion.env_file],
    [t("services.form.healthUrl"), suggestion.health_url],
    [t("services.suggestionOrigin"), suggestion.source],
  ];
  return (
    <section aria-label={t("services.suggestionDetail", { name: suggestion.name })} className="min-h-0 min-w-0 overflow-y-auto p-4">
      <div className="flex max-w-3xl flex-col gap-4">
        <header className="flex min-w-0 items-baseline gap-2">
          <h3 className="min-w-0 text-sm font-semibold wrap-anywhere">{suggestion.name}</h3>
          <span className="text-muted-fg shrink-0 text-xs">{labelOf(suggestion.profile)}</span>
        </header>
        <dl className="grid grid-cols-[max-content_minmax(0,1fr)] gap-x-4 gap-y-2 text-xs">
          {rows.map(([label, value]) => value && (
            <div key={label} className="contents">
              <dt className="text-muted-fg">{label}</dt>
              <dd className="font-mono whitespace-pre-wrap wrap-anywhere">{value}</dd>
            </div>
          ))}
        </dl>
        {suggestion.warning && (
          <p className="text-cancelled flex items-start gap-1.5 text-xs">
            <TriangleAlertIcon aria-hidden className="mt-0.5 size-3.5 shrink-0" /> {warningText(t, suggestion.warning)}
          </p>
        )}
        {error && <p role="alert" className="text-failed text-xs wrap-anywhere">{t("services.actionError", { message: error })}</p>}
        <div className="flex flex-wrap items-center gap-2">
          <Button onClick={() => onCreate(true)} disabled={pending} className="bg-primary text-primary-fg border-primary">
            <PlayIcon aria-hidden className="size-4" /> {t("services.createAndStart")}
          </Button>
          <Button onClick={() => onCreate(false)} disabled={pending}>
            <PlusIcon aria-hidden className="size-4" /> {t("services.createOnly")}
          </Button>
          <Button onClick={onEdit} disabled={pending} className="border-transparent bg-transparent shadow-none">
            <PencilIcon aria-hidden className="size-4" /> {t("services.editFirst")}
          </Button>
        </div>
        <p className="text-muted-fg text-xs">{t("services.suggestionReview")}</p>
      </div>
    </section>
  );
}
