import { VaultSecretField } from "./settings/VaultSecretField";
import { useEffect, useState, type ClipboardEvent } from "react";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import {
  CheckIcon,
  ChevronDownIcon,
  ClipboardPasteIcon,
  EyeIcon,
  EyeOffIcon,
  LightbulbIcon,
  PlusIcon,
  TrashIcon,
  TriangleAlertIcon,
  XIcon,
} from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import {
  Dialog,
  DialogBackdrop,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "@ui-sdk/react/dialog";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { PasswordInput, PasswordInputControl, PasswordInputToggle } from "@ui-sdk/react/password-input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { Textarea } from "@ui-sdk/react/textarea";
import type { Project, Service, ServiceDraft, ServiceInput, ServiceSuggestion, SuggestionWarning } from "@/api";
import { cx } from "@/lib/cx";
import { looksLikeEnvList, parseEnvList } from "@/lib/env-paste";
import { useDaemonShell } from "@/lib/daemon";
import { useCreateService, useServiceProfiles, useServiceSuggestions, useUpdateService } from "@/lib/services";
import { ServiceAssistant } from "./ServiceAssistant";

interface EnvRow {
  vault?: boolean;
  key: number;
  name: string;
  value: string;
}

export interface Draft {
  projectId: string | null;
  name: string;
  command: string;
  cwd: string;
  envFile: string;
  healthUrl: string;
  env: EnvRow[];
  prepareCommand: string;
  prepareCwd: string;
  prepareEveryStart: boolean;
}

/** Grupos de campos que o usuário pode ter editado: uma sugestão nova só repreenche os outros. */
type FieldGroup = "name" | "command" | "cwd" | "envFile" | "healthUrl" | "env" | "prepare";

let nextRow = 0;
const row = (name = "", value = ""): EnvRow => ({ key: nextRow++, name, value });

/** Em que shell o comando roda: o do daemon (`AV_SHELL`), que no Windows costuma ser o PowerShell. */
function commandHint(t: TFunction, shell: ReturnType<typeof useDaemonShell>): string {
  switch (shell?.kind) {
    case "powershell":
      return t("services.form.commandHintPowershell", { shell: shell.program });
    case "cmd":
      return t("services.form.commandHintCmd", { shell: shell.program });
    default:
      return t("services.form.commandHint");
  }
}

function draftOf(service: ServiceInput | null, projectId: string | null): Draft {
  return {
    projectId,
    name: service?.name ?? "",
    command: service?.command ?? "",
    cwd: service?.cwd ?? "",
    envFile: service?.env_file ?? "",
    healthUrl: service?.health_url ?? "",
    env: [
      ...Object.entries(service?.env ?? {}).map(([name, value]) => row(name, value)),
      ...Object.entries(service?.vault_env ?? {}).map(([name, value]) => ({ ...row(name, value), vault: true })),
    ],
    prepareCommand: service?.prepare?.command ?? "",
    prepareCwd: service?.prepare?.cwd ?? "",
    prepareEveryStart: service?.prepare?.every_start ?? true,
  };
}

/** Os campos de `source` entram só onde o usuário não mexeu. */
function fill(draft: Draft, source: Draft, edited: ReadonlySet<FieldGroup>): Draft {
  const keep = (group: FieldGroup) => edited.has(group);
  return {
    ...draft,
    name: keep("name") ? draft.name : source.name,
    command: keep("command") ? draft.command : source.command,
    cwd: keep("cwd") ? draft.cwd : source.cwd,
    envFile: keep("envFile") ? draft.envFile : source.envFile,
    healthUrl: keep("healthUrl") ? draft.healthUrl : source.healthUrl,
    env: keep("env") ? draft.env : source.env,
    prepareCommand: keep("prepare") ? draft.prepareCommand : source.prepareCommand,
    prepareCwd: keep("prepare") ? draft.prepareCwd : source.prepareCwd,
    prepareEveryStart: keep("prepare") ? draft.prepareEveryStart : source.prepareEveryStart,
  };
}

const hasAdvanced = (d: Draft) => !!(d.envFile.trim() || d.healthUrl.trim() || d.prepareCommand.trim() || d.prepareCwd.trim());

/** Junta variáveis coladas às linhas: nome repetido troca o valor; linhas vazias somem. */
export function mergeEnv(rows: EnvRow[], vars: [string, string][]): EnvRow[] {
  const out = rows.filter((r) => r.name.trim() || r.value);
  for (const [name, value] of vars) {
    const at = out.findIndex((r) => r.name.trim() === name);
    if (at >= 0) out[at] = { key: out[at].key, name, value };
    else out.push(row(name, value));
  }
  return out;
}

export const suggestionKey = (s: ServiceSuggestion) => `${s.cwd}\n${s.command}`;

type Problem = "required" | "name" | "command" | "envName" | "envDuplicate";

/** Monta o corpo do POST/PUT; linhas de variável vazias somem e preparação sem comando vira `null`. */
export function serviceInput(draft: Draft): ServiceInput | Problem {
  const name = draft.name.trim();
  const command = draft.command.trim();
  if (!name && !command) return "required";
  if (!name) return "name";
  if (!command) return "command";
  const env: Record<string, string> = {};
  const vaultEnv: Record<string, string> = {};
  for (const { name: rawName, value, vault } of draft.env) {
    const key = rawName.trim();
    if (!key && !value) continue;
    if (!key) return "envName";
    if (Object.hasOwn(env, key) || Object.hasOwn(vaultEnv, key)) return "envDuplicate";
    if (vault) vaultEnv[key] = value;
    else env[key] = value;
  }
  const prepare = draft.prepareCommand.trim();
  return {
    name,
    command,
    cwd: draft.cwd.trim(),
    env,
    ...(Object.keys(vaultEnv).length ? { vault_env: vaultEnv } : {}),
    env_file: draft.envFile.trim() || null,
    health_url: draft.healthUrl.trim() || null,
    prepare: prepare ? { command: prepare, cwd: draft.prepareCwd.trim(), every_start: draft.prepareEveryStart } : null,
  };
}

/** A sugestão como vai no POST, com a mesma limpeza do formulário. */
export const suggestionInput = (suggestion: ServiceSuggestion) => serviceInput(draftOf(suggestion, null));

export function warningText(t: TFunction, warning: SuggestionWarning): string {
  return warning.found == null
    ? t("services.warning.jdkMissing", { required: warning.required })
    : t("services.warning.jdkMissingFound", { required: warning.required, found: warning.found });
}

/**
 * Sugestões dos perfis de linguagem para um projeto (o daemon lê os arquivos de build). Escolher uma
 * só devolve a sugestão: quem chama preenche o formulário, e o usuário ainda revisa e salva.
 */
export function ServiceSuggestions({
  projectId,
  onPick,
  selected,
}: {
  projectId: string | null;
  onPick: (suggestion: ServiceSuggestion) => void;
  /** Sugestão aplicada no formulário (`cwd` + comando), marcada na lista. */
  selected?: string | null;
}) {
  const { t } = useTranslation();
  const suggestions = useServiceSuggestions(projectId);
  const profiles = useServiceProfiles().data;
  if (!projectId) return null;
  const list = suggestions.data ?? [];
  const groups = new Map<string, ServiceSuggestion[]>();
  for (const suggestion of list) {
    const group = groups.get(suggestion.profile) ?? [];
    group.push(suggestion);
    groups.set(suggestion.profile, group);
  }
  return (
    <section aria-label={t("services.suggestions")} className="flex flex-col gap-1.5 text-start">
      <h3 className="text-muted-fg flex items-center gap-1.5 text-xs font-medium">
        <LightbulbIcon aria-hidden className="size-3.5" /> {t("services.suggestions")}
      </h3>
      {suggestions.isPending ? (
        <p role="status" className="av-shimmer text-muted-fg text-xs">{t("services.suggestionsLoading")}</p>
      ) : suggestions.isError ? (
        <p className="text-muted-fg text-xs">{t("services.suggestionsError", { message: suggestions.error.message })}</p>
      ) : list.length === 0 ? (
        <p className="text-muted-fg text-xs">{t("services.suggestionsEmpty")}</p>
      ) : (
        <>
          <div className="border-line max-h-44 divide-y divide-line sm:max-h-52 overflow-y-auto rounded-lg border">
            {Array.from(groups, ([profile, entries]) => (
              <div key={profile}>
                <p className="bg-muted/55 text-muted-fg px-3 py-1.5 text-xs font-medium">
                  {profiles?.find((item) => item.id === profile)?.label ?? profile}
                </p>
                <ul className="divide-y divide-line">
                  {entries.map((entry) => {
                    const key = suggestionKey(entry);
                    const active = selected === key;
                    return (
                      <li key={key}>
                        <Button
                          aria-label={t("services.suggestionUse", { name: entry.name, command: entry.command })}
                          aria-pressed={selected === undefined ? undefined : active}
                          onClick={() => onPick(entry)}
                          className={cx(
                            "hover:bg-muted h-auto w-full justify-start gap-2 rounded-none border-0 bg-transparent px-3 py-2 text-start shadow-none",
                            active && "bg-muted",
                          )}
                        >
                          <span className="grid size-4 shrink-0 place-items-center">
                            {active && <CheckIcon aria-hidden className="text-primary size-3.5" />}
                          </span>
                          <span className="flex min-w-0 flex-1 flex-col gap-0.5">
                            <span className="truncate text-sm font-medium">{entry.name}</span>
                            <code className="text-muted-fg truncate text-xs" title={entry.command}>
                              {entry.cwd ? `${entry.cwd}/ $ ` : "$ "}{entry.command}
                            </code>
                            <span className="text-muted-fg truncate text-xs">
                              {t("services.suggestionSource", { source: entry.source })}
                            </span>
                            {entry.prepare && (
                              <code className="text-muted-fg truncate text-xs">
                                {t("services.suggestionPrepare", { command: entry.prepare.command })}
                              </code>
                            )}
                            {entry.warning && !active && (
                              <span className="text-cancelled flex items-start gap-1 whitespace-normal text-xs">
                                <TriangleAlertIcon aria-hidden className="mt-0.5 size-3 shrink-0" /> {warningText(t, entry.warning)}
                              </span>
                            )}
                          </span>
                        </Button>
                      </li>
                    );
                  })}
                </ul>
              </div>
            ))}
          </div>
          <p className="text-muted-fg text-xs">{t("services.suggestionHint")}</p>
        </>
      )}
    </section>
  );
}

/**
 * Criar ou editar um serviço. Na criação o projeto é escolhido aqui e as sugestões dele já preenchem
 * o formulário (a primeira; trocar de opção só repreenche o que o usuário não editou). Nada é salvo
 * sem o clique em Salvar. O formulário nasce do serviço ao montar: quem abre troca a `key`.
 */
export function ServiceDialog({
  open,
  onOpenChange,
  service,
  projects,
  projectId,
  suggestion,
  initial,
  onSaved,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  /** `null`: criar um novo. */
  service: Service | null;
  projects: Project[];
  /** Projeto do contexto na criação (grupo, serviço escolhido ou tela aberta); sem ele, o primeiro. */
  projectId?: string | null;
  /** Sugestão escolhida antes de abrir ("Editar" no detalhe dela): o formulário nasce dela. */
  suggestion?: ServiceSuggestion | null;
  /** Rascunho de fora (o `service_propose` de um agent, ADR 0032): o formulário nasce dele. */
  initial?: ServiceInput | null;
  onSaved?: (service: Service) => void;
}) {
  const { t } = useTranslation();
  const shell = useDaemonShell();
  const create = useCreateService();
  const update = useUpdateService();
  const initialProject = service?.project_id ?? projectId ?? projects[0]?.id ?? null;
  const source = service ?? initial ?? suggestion ?? null;
  const [draft, setDraft] = useState<Draft>(() => draftOf(source, initialProject));
  const [edited, setEdited] = useState<ReadonlySet<FieldGroup>>(() => new Set());
  // Sugestão aplicada e o projeto cujas sugestões já preencheram o formulário.
  const [picked, setPicked] = useState<ServiceSuggestion | null>(suggestion ?? null);
  const [autoFor, setAutoFor] = useState<string | null>(source ? initialProject : null);
  const [advancedOpen, setAdvancedOpen] = useState(() => hasAdvanced(draftOf(source, null)));
  const [attempted, setAttempted] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [pasting, setPasting] = useState<string | null>(null);
  const [ignored, setIgnored] = useState<string[]>([]);
  const suggestions = useServiceSuggestions(service ? null : draft.projectId);
  const project = projects.find((p) => p.id === draft.projectId) ?? null;
  const pending = create.isPending || update.isPending;

  // Atualizações funcionais: duas mudanças seguidas (nome e valor de uma linha) não se apagam.
  const edit = (group: FieldGroup, patch: Partial<Draft> | ((d: Draft) => Partial<Draft>)) => {
    setEdited((all) => (all.has(group) ? all : new Set(all).add(group)));
    setDraft((d) => ({ ...d, ...(typeof patch === "function" ? patch(d) : patch) }));
  };
  const setRow = (key: number, patch: Partial<EnvRow>) =>
    edit("env", (d) => ({ env: d.env.map((r) => (r.key === key ? { ...r, ...patch } : r)) }));
  const apply = (source: Draft, chosen: ServiceSuggestion | null) => {
    const next = fill(draft, source, edited);
    setDraft(next);
    setPicked(chosen);
    if (hasAdvanced(next)) setAdvancedOpen(true);
  };
  const applySuggestion = (s: ServiceSuggestion) => apply(draftOf(s, draft.projectId), s);
  // O rascunho da IA foi pedido e aplicado de propósito: troca tudo, inclusive o que o usuário editou.
  const applyAssist = ({ input }: ServiceDraft) => {
    const next = draftOf(input, draft.projectId);
    setDraft(next);
    setEdited(new Set());
    setPicked(null);
    if (hasAdvanced(next)) setAdvancedOpen(true);
  };
  const currentInput = (() => {
    const input = serviceInput(draft);
    return typeof input === "string" ? null : input;
  })();
  const [approved, approve] = useState<Draft | null>(null);
  const blocked = draft.env.some((r) => r.vault) && approved !== draft;
  const changeProject = (projectId: string) => {
    if (projectId === draft.projectId) return;
    const next = draftOf(null, projectId);
    next.name = projects.find((candidate) => candidate.id === projectId)?.name ?? "";
    setDraft((current) => fill({ ...current, projectId }, next, edited));
    setPicked(null);
    setAutoFor(null);
  };

  // Projeto novo (ao abrir ou ao trocar): a primeira sugestão dele preenche o que não foi editado; sem
  // sugestão, o nome do projeto vira o nome padrão.
  useEffect(() => {
    if (service || !draft.projectId || autoFor === draft.projectId || !suggestions.isSuccess) return;
    setAutoFor(draft.projectId);
    const first = suggestions.data[0];
    if (first) applySuggestion(first);
    else apply({ ...draftOf(null, draft.projectId), name: project?.name ?? "" }, null);
    // `apply` lê o estado atual; o efeito só reage ao projeto e às sugestões dele.
  }, [service, draft.projectId, autoFor, suggestions.isSuccess, suggestions.data, project?.name]);

  const mergeVars = (vars: [string, string][], invalid: string[]) => {
    edit("env", (d) => ({ env: mergeEnv(d.env, vars) }));
    setIgnored(invalid);
  };
  const pasteIntoName = (event: ClipboardEvent<HTMLInputElement>) => {
    const text = event.clipboardData.getData("text");
    if (!looksLikeEnvList(text)) return;
    event.preventDefault();
    const parsed = parseEnvList(text);
    mergeVars(parsed.vars, parsed.invalid);
  };
  const parsedPaste = pasting === null ? null : parseEnvList(pasting);

  const problem = (() => {
    const input = serviceInput(draft);
    return typeof input === "string" ? input : null;
  })();
  const save = async () => {
    if (blocked) return;
    setAttempted(true);
    const input = serviceInput(draft);
    if (typeof input === "string" || (!service && !draft.projectId)) return;
    setSaveError(null);
    try {
      const saved = service
        ? await update.mutateAsync({ id: service.id, input })
        : await create.mutateAsync({ projectId: draft.projectId!, input });
      if (saved) onSaved?.(saved);
      onOpenChange(false);
    } catch (e) {
      setSaveError(e instanceof Error ? e.message : String(e));
    }
  };
  const formError = !attempted
    ? null
    : problem
      ? t(`services.form.error.${problem}`)
      : !service && !draft.projectId
        ? t("services.form.project")
        : null;
  const error = formError ?? saveError;

  const title = service ? t("services.editTitle", { name: service.name }) : t("services.newTitle");
  const mono = "font-mono text-xs";
  const section = "border-line min-w-0 rounded-lg border p-3";
  const legend = "px-1.5 text-sm font-medium";

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogBackdrop />
      <DialogContent className={cx(
        "modal-lg h-[min(49rem,calc(100dvh-2rem))] max-w-[48rem] gap-0 overflow-clip p-0",
        // A IA fica numa coluna grudada à direita do formulário; em tela estreita, embaixo dele.
        draft.projectId && "grid grid-rows-[minmax(0,1fr)_auto] lg:w-[min(72rem,calc(100vw-2rem))] lg:max-w-[72rem] lg:grid-cols-[minmax(0,1fr)_22rem] lg:grid-rows-1",
      )}>
        <form
          noValidate
          className="grid min-h-0 min-w-0 flex-1 grid-rows-[auto_minmax(0,1fr)_auto]"
          onSubmit={(e) => {
            e.preventDefault();
            void save();
          }}
        >
          <header className="border-line flex shrink-0 items-start justify-between gap-3 border-b px-4 py-3 sm:px-6">
            <div className="min-w-0">
              <DialogTitle className="text-lg font-semibold">{title}</DialogTitle>
              <DialogDescription className="text-muted-fg mt-0.5 text-sm">{t("services.formDescription")}</DialogDescription>
            </div>
            <DialogClose
              aria-label={t("settings.close")}
              className="text-muted-fg border-transparent bg-transparent px-1.5 shadow-none"
            >
              <XIcon aria-hidden className="size-4" />
            </DialogClose>
          </header>
          <div className="flex min-h-0 flex-col gap-4 overflow-y-auto overscroll-y-contain px-4 py-4 sm:px-6 [&>*]:shrink-0">
            {service ? (
              <dl className="border-line grid grid-cols-[auto_minmax(0,1fr)] gap-x-4 rounded-lg border p-3 text-sm">
                <dt className="text-muted-fg">{t("services.form.projectLabel")}</dt>
                <dd className="min-w-0 truncate" title={project?.path}>{project?.name ?? t("services.unknownProject")}</dd>
              </dl>
            ) : (
              <Field>
                <FieldLabel>{t("services.form.projectLabel")}</FieldLabel>
                <Select
                  value={draft.projectId}
                  onValueChange={(value) => typeof value === "string" && changeProject(value)}
                  items={projects.map((p) => ({ value: p.id, label: p.name }))}
                  placeholder={t("services.form.chooseProject")}
                >
                  <SelectTrigger className="min-w-0 justify-between">
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    {projects.map((p) => (
                      <SelectItem key={p.id} value={p.id}>{p.name}</SelectItem>
                    ))}
                  </SelectContent>
                </Select>
                {project && <FieldDescription className={mono}>{project.path}</FieldDescription>}
              </Field>
            )}
            <fieldset className={cx(section, "grid gap-3 sm:grid-cols-2")}>
              <legend className={legend}>{t("services.form.execution")}</legend>
              <Field invalid={attempted && (problem === "name" || problem === "required")}>
                <FieldLabel>{t("services.form.name")}</FieldLabel>
                <Input autoFocus value={draft.name} onValueChange={(name) => edit("name", { name })} placeholder="API" />
              </Field>
              <Field>
                <FieldLabel>{t("services.form.cwd")}</FieldLabel>
                <Input
                  value={draft.cwd}
                  onValueChange={(cwd) => edit("cwd", { cwd })}
                  placeholder={t("services.form.cwdPlaceholder")}
                  spellCheck={false}
                  className={mono}
                />
                <FieldDescription>{t("services.form.cwdHint")}</FieldDescription>
              </Field>

              <Field className="sm:col-span-2" invalid={attempted && (problem === "command" || problem === "required")}>
                <FieldLabel>{t("services.form.command")}</FieldLabel>
                <Textarea
                  rows={2}
                  value={draft.command}
                  onValueChange={(command) => edit("command", { command })}
                  placeholder={t("services.form.commandExample")}
                  spellCheck={false}
                  className={cx(mono, "min-h-14 resize-y break-all")}
                />
                <FieldDescription>{commandHint(t, shell)}</FieldDescription>
              </Field>
            </fieldset>

            {picked && !service && (
              <p role="status" className="text-muted-fg flex flex-col gap-1 text-xs">
                <span>{t("services.form.filledFrom", { name: picked.name, source: picked.source })}</span>
                {picked.warning && (
                  <span className="text-cancelled flex items-start gap-1.5">
                    <TriangleAlertIcon aria-hidden className="mt-0.5 size-3 shrink-0" /> {warningText(t, picked.warning)}
                  </span>
                )}
              </p>
            )}
            {!service && (
              <ServiceSuggestions
                projectId={draft.projectId}
                selected={picked ? suggestionKey(picked) : null}
                onPick={applySuggestion}
              />
            )}

            <fieldset className={cx(section, "flex flex-col gap-2")}>
              <legend className={legend}>{t("services.form.env")}</legend>
              {draft.env.length === 0 && <p className="text-muted-fg text-xs">{t("services.form.envEmpty")}</p>}
              {draft.env.map((r, i) => (
                <div key={r.key} className="flex items-center gap-2">
                  <Input
                    aria-label={t("services.form.envName", { index: i + 1 })}
                    value={r.name}
                    onValueChange={(name) => setRow(r.key, { name })}
                    onPaste={pasteIntoName}
                    placeholder={t("services.form.envNamePlaceholder")}
                    spellCheck={false}
                    className={cx("w-2/5 min-w-0", mono)}
                  />
                  {r.vault ? <VaultSecretField open={open} value={r.value} onChange={(value) => setRow(r.key, { value })} /> : <PasswordInput
                    value={r.value}
                    onValueChange={(value) => setRow(r.key, { value })}
                    autoComplete="off"
                    className="flex min-w-0 flex-1 items-center gap-1"
                  >
                    <PasswordInputControl
                      aria-label={t("services.form.envValue", { index: i + 1 })}
                      placeholder={t("services.form.envValuePlaceholder")}
                      spellCheck={false}
                      className={cx("min-w-0 flex-1", mono)}
                    />
                    <PasswordInputToggle
                      aria-label={t("services.form.envShow", { index: i + 1 })}
                      title={t("services.form.envShow", { index: i + 1 })}
                      className="text-muted-fg shrink-0 border-transparent bg-transparent px-1.5 shadow-none"
                    >
                      {(state) => (state.visible ? <EyeOffIcon aria-hidden className="size-4" /> : <EyeIcon aria-hidden className="size-4" />)}
                    </PasswordInputToggle>
                  </PasswordInput>}
                  <Button
                    aria-label={t("services.form.envRemove", { index: i + 1 })}
                    title={t("services.form.envRemove", { index: i + 1 })}
                    onClick={() => edit("env", (d) => ({ env: d.env.filter((other) => other.key !== r.key) }))}
                    className="text-muted-fg shrink-0 border-transparent bg-transparent px-1.5 shadow-none"
                  >
                    <TrashIcon aria-hidden className="size-4" />
                  </Button>
                </div>
              ))}
              <Button type="button" onClick={() => edit("env", (d) => ({ env: [...d.env, { ...row(), vault: true }] }))}>
                {t("vault.addBinding")}
              </Button>
              {ignored.length > 0 && (
                <p className="text-cancelled text-xs">{t("services.form.envPasteInvalid", { names: ignored.join(", ") })}</p>
              )}
              {parsedPaste && pasting !== null ? (
                <div className="border-line flex flex-col gap-2 rounded-md border p-2">
                  <Field>
                    <FieldLabel>{t("services.form.envPasteLabel")}</FieldLabel>
                    <Textarea
                      autoFocus
                      rows={3}
                      value={pasting}
                      onValueChange={setPasting}
                      spellCheck={false}
                      placeholder="DB_URL=jdbc:postgresql://localhost/db;DB_USER=app"
                      className={mono}
                    />
                    <FieldDescription>{t("services.form.envPasteHint")}</FieldDescription>
                  </Field>
                  <p role="status" className="text-xs">
                    {t("services.form.envPasteCount", { count: parsedPaste.vars.length })}
                    {parsedPaste.invalid.length > 0 && (
                      <span className="text-cancelled"> {t("services.form.envPasteInvalid", { names: parsedPaste.invalid.join(", ") })}</span>
                    )}
                  </p>
                  <div className="flex justify-end gap-2">
                    <Button onClick={() => setPasting(null)} className="h-7 px-2 text-xs">{t("services.cancel")}</Button>
                    <Button
                      onClick={() => {
                        mergeVars(parsedPaste.vars, parsedPaste.invalid);
                        setPasting(null);
                      }} disabled={parsedPaste.vars.length === 0}
                      className="bg-primary text-primary-fg border-primary h-7 px-2 text-xs"
                    >
                      {t("services.form.envPasteApply")}
                    </Button>
                  </div>
                </div>
              ) : (
                <div className="flex flex-wrap gap-2">
                  <Button onClick={() => edit("env", (d) => ({ env: [...d.env, row()] }))} className="h-7 gap-1 px-2 text-xs">
                    <PlusIcon aria-hidden className="size-3.5" /> <span>{t("services.form.envAdd")}</span>
                  </Button>
                  <Button onClick={() => setPasting("")} className="h-7 gap-1 px-2 text-xs">
                    <ClipboardPasteIcon aria-hidden className="size-3.5" /> <span>{t("services.form.envPaste")}</span>
                  </Button>
                </div>
              )}
              <p className="text-muted-fg text-xs">{t("services.form.envPlainText")}</p>
            </fieldset>

            <Collapsible open={advancedOpen} onOpenChange={setAdvancedOpen} className="border-line rounded-md border">
              <CollapsibleTrigger className="hover:bg-muted h-auto w-full justify-between gap-2 border-0 bg-transparent px-3 py-2 text-start text-sm font-medium shadow-none">
                {t("services.form.advanced")}
                <ChevronDownIcon aria-hidden className={cx("size-4 shrink-0 transition-transform", advancedOpen && "rotate-180")} />
              </CollapsibleTrigger>
              <CollapsiblePanel className="flex flex-col gap-4 px-3 pb-3">
                <div className="grid gap-4 sm:grid-cols-2">
                  <Field>
                    <FieldLabel>{t("services.form.envFile")}</FieldLabel>
                    <Input
                      value={draft.envFile}
                      onValueChange={(envFile) => edit("envFile", { envFile })}
                      placeholder=".env"
                      spellCheck={false}
                      className={mono}
                    />
                    <FieldDescription>{t("services.form.envFileHint")}</FieldDescription>
                  </Field>
                  <Field>
                    <FieldLabel>{t("services.form.healthUrl")}</FieldLabel>
                    <Input
                      value={draft.healthUrl}
                      onValueChange={(healthUrl) => edit("healthUrl", { healthUrl })}
                      placeholder="http://localhost:8080/health"
                      spellCheck={false}
                      inputMode="url"
                      className={mono}
                    />
                    <FieldDescription>{t("services.form.healthUrlHint")}</FieldDescription>
                  </Field>
                </div>
                <fieldset className="flex flex-col gap-3">
                  <legend className="mb-1 text-sm font-medium">{t("services.form.prepare")}</legend>
                  <p className="text-muted-fg text-xs">{t("services.form.prepareHint")}</p>
                  <div className="grid gap-4 sm:grid-cols-[minmax(0,2fr)_minmax(0,1fr)]">
                    <Field>
                      <FieldLabel>{t("services.form.prepareCommand")}</FieldLabel>
                      <Input
                        value={draft.prepareCommand}
                        onValueChange={(prepareCommand) => edit("prepare", { prepareCommand })}
                        spellCheck={false}
                        className={mono}
                      />
                    </Field>
                    <Field>
                      <FieldLabel>{t("services.form.prepareCwd")}</FieldLabel>
                      <Input
                        value={draft.prepareCwd}
                        onValueChange={(prepareCwd) => edit("prepare", { prepareCwd })}
                        placeholder={t("services.form.cwdPlaceholder")}
                        spellCheck={false}
                        className={mono}
                      />
                    </Field>
                  </div>
                  <label data-slot="label" className="flex items-center gap-2 text-sm">
                    <Checkbox
                      checked={draft.prepareEveryStart}
                      onCheckedChange={(v) => edit("prepare", { prepareEveryStart: v === true })}
                    >
                      <CheckboxIndicator>
                        <CheckIcon aria-hidden="true" />
                      </CheckboxIndicator>
                    </Checkbox>
                    {t("services.form.prepareEveryStart")}
                  </label>
                  <p className="text-muted-fg -mt-2 text-xs">{t("services.form.prepareEveryStartHint")}</p>
                </fieldset>
              </CollapsiblePanel>
            </Collapsible>

          </div>
          <footer className="border-line flex shrink-0 flex-wrap items-center justify-end gap-2 border-t px-4 py-3 sm:px-6">
            {draft.env.some((r) => r.vault) && (
              <label className="flex items-center gap-2 text-sm">
                <Checkbox checked={!blocked} onCheckedChange={(v) => approve(v === true ? draft : null)}>
                  <CheckboxIndicator><CheckIcon aria-hidden /></CheckboxIndicator>
                </Checkbox>
                {t("vault.serviceConsent")}
              </label>
            )}
            {error && <p role="alert" className="text-failed me-auto text-sm">{error}</p>}
            <DialogClose>{t("services.cancel")}</DialogClose>
            <Button type="submit" disabled={blocked || pending} className="bg-primary text-primary-fg border-primary">
              {t(pending ? "services.saving" : "services.save")}
            </Button>
          </footer>
        </form>
        {draft.projectId && (
          <ServiceAssistant key={draft.projectId} projectId={draft.projectId} current={currentInput} onApply={applyAssist}
            className="border-line bg-muted/30 max-h-[45dvh] border-t lg:max-h-none lg:border-s lg:border-t-0" />
        )}
      </DialogContent>
    </Dialog>
  );
}
