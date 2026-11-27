import { useEffect, useState, type ClipboardEvent } from "react";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import {
  CheckIcon,
  ClipboardPasteIcon,
  EyeIcon,
  EyeOffIcon,
  LightbulbIcon,
  PlusIcon,
  TrashIcon,
  TriangleAlertIcon,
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
import type { Project, Service, ServiceInput, ServiceSuggestion, SuggestionWarning } from "@/api";
import { cx } from "@/lib/cx";
import { looksLikeEnvList, parseEnvList } from "@/lib/env-paste";
import { useCreateService, useServiceSuggestions, useUpdateService } from "@/lib/services";

interface EnvRow {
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

function draftOf(service: ServiceInput | null, projectId: string | null): Draft {
  return {
    projectId,
    name: service?.name ?? "",
    command: service?.command ?? "",
    cwd: service?.cwd ?? "",
    envFile: service?.env_file ?? "",
    healthUrl: service?.health_url ?? "",
    env: Object.entries(service?.env ?? {}).map(([name, value]) => row(name, value)),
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
    if (at >= 0) out[at] = { ...out[at], name, value };
    else out.push(row(name, value));
  }
  return out;
}

const suggestionKey = (s: ServiceSuggestion) => `${s.cwd}\n${s.command}`;

type Problem = "required" | "name" | "command" | "envName" | "envDuplicate";

/** Monta o corpo do POST/PUT; linhas de variável vazias somem e preparação sem comando vira `null`. */
export function serviceInput(draft: Draft): ServiceInput | Problem {
  const name = draft.name.trim();
  const command = draft.command.trim();
  if (!name && !command) return "required";
  if (!name) return "name";
  if (!command) return "command";
  const env: Record<string, string> = {};
  for (const { name: rawName, value } of draft.env) {
    const key = rawName.trim();
    if (!key && !value) continue;
    if (!key) return "envName";
    if (Object.hasOwn(env, key)) return "envDuplicate";
    env[key] = value;
  }
  const prepare = draft.prepareCommand.trim();
  return {
    name,
    command,
    cwd: draft.cwd.trim(),
    env,
    env_file: draft.envFile.trim() || null,
    health_url: draft.healthUrl.trim() || null,
    prepare: prepare ? { command: prepare, cwd: draft.prepareCwd.trim(), every_start: draft.prepareEveryStart } : null,
  };
}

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
  if (!projectId) return null;
  const list = suggestions.data ?? [];
  return (
    <section aria-label={t("services.suggestions")} className="flex flex-col gap-1.5 text-start">
      <h3 className="text-muted-fg flex items-center gap-1.5 text-xs font-medium">
        <LightbulbIcon aria-hidden className="size-3.5" /> {t("services.suggestions")}
      </h3>
      {suggestions.isPending ? (
        <p role="status" className="text-muted-fg text-xs">{t("services.suggestionsLoading")}</p>
      ) : suggestions.isError ? (
        <p className="text-muted-fg text-xs">{t("services.suggestionsError", { message: suggestions.error.message })}</p>
      ) : list.length === 0 ? (
        <p className="text-muted-fg text-xs">{t("services.suggestionsEmpty")}</p>
      ) : (
        <>
          <ul className="flex flex-col gap-1">
            {list.map((s) => {
              const key = suggestionKey(s);
              const active = selected === key;
              return (
                <li key={key}>
                  <Button
                    aria-label={t("services.suggestionUse", { name: s.name, command: s.command })}
                    aria-pressed={selected === undefined ? undefined : active}
                    onClick={() => onPick(s)}
                    className={cx(
                      "hover:bg-muted h-auto w-full flex-col items-start gap-0.5 px-2 py-1.5 text-start",
                      active && "border-primary bg-muted",
                    )}
                  >
                    <span className="flex items-center gap-1.5 text-sm font-medium">
                      {active && <CheckIcon aria-hidden className="text-primary size-3.5" />}
                      {s.name}
                    </span>
                    <code className="text-muted-fg max-w-full truncate font-mono text-xs">
                      {s.cwd ? `${s.cwd}/ $ ` : "$ "}{s.command}
                    </code>
                    {s.prepare && (
                      <code className="text-muted-fg max-w-full truncate font-mono text-xs">
                        {t("services.suggestionPrepare", { command: s.prepare.command })}
                      </code>
                    )}
                    <span className="text-muted-fg text-xs">{t("services.suggestionSource", { source: s.source })}</span>
                    {s.warning && (
                      <span className="text-cancelled flex items-start gap-1 text-xs">
                        <TriangleAlertIcon aria-hidden className="mt-0.5 size-3 shrink-0" /> {warningText(t, s.warning)}
                      </span>
                    )}
                  </Button>
                </li>
              );
            })}
          </ul>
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
  onSaved,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  /** `null`: criar um novo. */
  service: Service | null;
  projects: Project[];
  /** Projeto do contexto na criação (grupo, serviço escolhido ou tela aberta); sem ele, o primeiro. */
  projectId?: string | null;
  /** Sugestão escolhida antes de abrir (estado vazio da janela): o formulário nasce dela. */
  suggestion?: ServiceSuggestion | null;
  onSaved?: (service: Service) => void;
}) {
  const { t } = useTranslation();
  const create = useCreateService();
  const update = useUpdateService();
  const initialProject = service?.project_id ?? projectId ?? projects[0]?.id ?? null;
  const [draft, setDraft] = useState<Draft>(() => draftOf(service ?? suggestion ?? null, initialProject));
  const [edited, setEdited] = useState<ReadonlySet<FieldGroup>>(() => new Set());
  // Sugestão aplicada e o projeto cujas sugestões já preencheram o formulário.
  const [picked, setPicked] = useState<ServiceSuggestion | null>(suggestion ?? null);
  const [autoFor, setAutoFor] = useState<string | null>(service || suggestion ? initialProject : null);
  const [advancedOpen, setAdvancedOpen] = useState(() => hasAdvanced(draftOf(service ?? suggestion ?? null, null)));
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

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogBackdrop />
      <DialogContent className="flex max-h-[calc(100dvh-2rem)] w-[min(40rem,calc(100vw-2rem))] flex-col">
        <form
          noValidate
          className="flex min-h-0 flex-col gap-4 overflow-y-auto"
          onSubmit={(e) => {
            e.preventDefault();
            void save();
          }}
        >
          <div className="flex flex-col gap-1">
            <DialogTitle className="text-lg font-semibold">{title}</DialogTitle>
            <DialogDescription className="text-muted-fg text-sm">{t("services.formDescription")}</DialogDescription>
          </div>
          {service ? (
            <p className="text-sm">
              <span className="text-muted-fg">{t("services.form.projectLabel")}: </span>
              <span title={project?.path}>{project?.name ?? t("services.unknownProject")}</span>
            </p>
          ) : (
            <Field>
              <FieldLabel>{t("services.form.projectLabel")}</FieldLabel>
              <Select
                value={draft.projectId}
                onValueChange={(value) => typeof value === "string" && setDraft((d) => ({ ...d, projectId: value }))}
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
          {!service && (
            <ServiceSuggestions
              projectId={draft.projectId}
              selected={picked ? suggestionKey(picked) : null}
              onPick={applySuggestion}
            />
          )}
          {picked && !service && (
            <p role="status" className="border-line bg-muted flex flex-col gap-0.5 rounded-md border px-2 py-1.5 text-xs">
              <span>{t("services.form.filledFrom", { name: picked.name, source: picked.source })}</span>
              {picked.warning && <span className="text-cancelled">{warningText(t, picked.warning)}</span>}
            </p>
          )}
          <Field invalid={attempted && (problem === "name" || problem === "required")}>
            <FieldLabel>{t("services.form.name")}</FieldLabel>
            <Input autoFocus value={draft.name} onValueChange={(name) => edit("name", { name })} placeholder="API" />
          </Field>
          <Field invalid={attempted && (problem === "command" || problem === "required")}>
            <FieldLabel>{t("services.form.command")}</FieldLabel>
            <Input
              value={draft.command}
              onValueChange={(command) => edit("command", { command })}
              placeholder="mvn spring-boot:run"
              spellCheck={false}
              className={mono}
            />
            <FieldDescription>{t("services.form.commandHint")}</FieldDescription>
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

          <fieldset className="flex flex-col gap-2">
            <legend className="mb-1 text-sm font-medium">{t("services.form.env")}</legend>
            {draft.env.length === 0 && <p className="text-muted-fg text-xs">{t("services.form.envEmpty")}</p>}
            {draft.env.map((r, i) => (
              <div key={r.key} className="flex items-center gap-2">
                <Input
                  aria-label={t("services.form.envName", { index: i + 1 })}
                  value={r.name}
                  onValueChange={(name) => setRow(r.key, { name })}
                  onPaste={pasteIntoName}
                  placeholder="NOME"
                  spellCheck={false}
                  className={cx("w-2/5 min-w-0", mono)}
                />
                <PasswordInput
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
                </PasswordInput>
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
                    disabled={parsedPaste.vars.length === 0}
                    onClick={() => {
                      mergeVars(parsedPaste.vars, parsedPaste.invalid);
                      setPasting(null);
                    }}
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
            <CollapsibleTrigger className="h-auto w-full justify-start border-0 bg-transparent px-3 py-2 text-start text-sm font-medium">
              {t("services.form.advanced")}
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
                    placeholder="http://localhost:8080/actuator/health"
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
                      placeholder="mvn -q generate-sources"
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

          {error && <p role="alert" className="text-failed text-sm">{error}</p>}
          <div className="flex justify-end gap-2">
            <DialogClose>{t("services.cancel")}</DialogClose>
            <Button type="submit" disabled={pending} className="bg-primary text-primary-fg border-primary">
              {t(pending ? "services.saving" : "services.save")}
            </Button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}
