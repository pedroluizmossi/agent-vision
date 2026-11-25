import { memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type Dispatch, type ReactNode, type SetStateAction } from "react";
import { timeoutLabel } from "@/lib/timeout";
import { TASK_TIMEOUTS } from "@/lib/user-settings";
import { useNavigate, useParams } from "@tanstack/react-router";
import { useCommand } from "@/lib/commands";
import { useTranslation } from "react-i18next";
import { BookmarkPlusIcon, CheckIcon, CopyIcon, HistoryIcon, StarIcon, LayoutTemplateIcon, PlusIcon, SendIcon, TriangleAlertIcon } from "lucide-react";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@ui-sdk/react/menu";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "@ui-sdk/react/popover";
import { Input } from "@ui-sdk/react/input";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import {
  Autocomplete,
  AutocompleteContent,
  AutocompleteInput,
  AutocompleteItem,
  AutocompleteLabel,
  AutocompleteList,
} from "@ui-sdk/react/autocomplete";
import { Button } from "@ui-sdk/react/button";
import {
  Dialog,
  DialogBackdrop,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogShortcut,
  DialogTitle,
  DialogTrigger,
} from "@ui-sdk/react/dialog";
import {
  Field,
  FieldDescription,
  FieldError,
  FieldLabel,
  FieldLegend,
  FieldSet,
} from "@ui-sdk/react/field";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import {
  SegmentedControl,
  SegmentedControlIndicator,
  SegmentedControlItem,
} from "@ui-sdk/react/segmented-control";
import { Textarea } from "@ui-sdk/react/textarea";
import { toast } from "@ui-sdk/react/toast";
import { AGENT_LABEL, isAgentKind, isTerminal, type AgentKind, type TaskSpec, type Autonomy, type Preset, type Project, type Task, type TaskTemplate, type WorkItem, type WorkItemRef } from "@/api";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { useAgents, useFavoritePrompts, usePresets, useSetFavoritePrompts, useProjectGit, useProjects, useSaveTemplate, useSubmitTask, useTask, useTasks, useTemplates } from "@/lib/daemon";
import { cx } from "@/lib/cx";
import { taskTitle } from "@/lib/task-actions";
import { isFavorite, recentPrompts, stepHistory, toggleFavorite } from "@/lib/prompt-history";
import { insertReference, typedMention } from "@/lib/file-match";
import { FileReferencePicker } from "./FileReferencePicker";
import { SpecPreview } from "./SpecPreview";
import { relative, shortId } from "@/lib/format";
import { findDuplicate } from "@/lib/duplicate-prompt";
import { projectOf } from "@/lib/projects";
import { isPrefill, type DelegatePrefill } from "@/lib/ask-agent";
import type { UserSettings } from "@/lib/user-settings";
import { AGENT_BRAND } from "@/lib/brands";
import { ModelFields } from "./ModelFields";
import { EstimateHint } from "./EstimateHint";
import { LimitWarning } from "./UsageLimits";
import { BrandDot } from "./StatusBadge";
import { WorkItemPicker, toWorkItemRef, workItemPrompt } from "./WorkItems";

const AUTONOMY: Autonomy[] = ["read_only", "edit", "full"];

const NOW = "now";

type Schedule = { at: string; daily: boolean };

const isTask = (value: unknown): value is Task =>
  typeof value === "object" && value !== null && "prompt" in value && "agent" in value && "cwd" in value;

/** Próxima hora cheia, no formato do `datetime-local`. */
function defaultScheduleTime(): string {
  const d = new Date(Date.now() + 60 * 60_000);
  d.setMinutes(0, 0, 0);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

// Callback com identidade fixa que sempre chama a versão mais nova: as seções memoizadas não
// renderizam de novo a cada tecla digitada nas instruções.
function useStableCallback<A extends unknown[], R>(fn: (...args: A) => R) {
  const ref = useRef(fn);
  useLayoutEffect(() => {
    ref.current = fn;
  });
  return useCallback((...args: A) => ref.current(...args), []);
}

const MemoWorkItemPicker = memo(WorkItemPicker);
const MemoEstimateHint = memo(EstimateHint);

export function DelegateDialog({ disabled, defaults }: { disabled: boolean; defaults: UserSettings }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const { data: agents = [] } = useAgents();
  const submitTask = useSubmitTask();
  const [open, setOpen] = useState(false);
  const [agent, setAgent] = useState(defaults.agent);
  const { data: projects = [] } = useProjects();
  const params = useParams({ strict: false });
  const current = useTask(params.taskId ?? "").data;
  const [lastProject, setLastProject] = usePersistentState<string | null>("av.lastProject", null);
  const [projectId, setProjectId] = useState<string | null>(null);
  const [autonomy, setAutonomy] = useState<Autonomy>(defaults.autonomy);
  // Nome de um preset ou uma função livre; é o nome que diz se há preset.
  const [role, setRole] = useState("");
  const { data: presets = [] } = usePresets();
  const preset = presets.find((p) => p.name.toLowerCase() === role.trim().toLowerCase());
  // Com preset, a worktree segue o que ele pede sem mexer na preferência guardada.
  const [presetIsolate, setPresetIsolate] = useState<boolean | null>(null);
  // `null` = padrão do agent. O Combobox guarda o id e mostra o nome amigável.
  const [model, setModel] = useState<string | null>(null);
  const [effort, setEffort] = useState<string | null>(null);
  // Conta do Claude Code; `null` = a do daemon. Fica entre envios, como a escolha do agent.
  const [account, setAccount] = useState<string | null>(null);
  // O rascunho sobrevive a fechar o diálogo e a recarregar o app; some ao enviar.
  const [prompt, setPrompt] = usePersistentState("av.delegateDraft", "", 400);
  // Posição no histórico de prompts (↑/↓ com o campo vazio ou já navegando); -1 = rascunho.
  const [historyIndex, setHistoryIndex] = useState(-1);
  // `@arquivo`: o seletor abre pelo botão ou ao digitar `@`; `mention` é a posição desse `@`.
  const [filePicker, setFilePicker] = useState(false);
  const [mention, setMention] = useState<number | null>(null);
  const promptRef = useRef<HTMLTextAreaElement>(null);
  const caret = useRef(0);
  // Issue ou work item de onde a tarefa sai; vale só para o projeto em que foi escolhido.
  const [source, setSource] = useState<WorkItemRef | null>(null);
  const [error, setError] = useState<string | null>(null);
  // Tarefa ativa do mesmo projeto que precisa terminar antes; `null` começa agora.
  const [after, setAfter] = useState<string | null>(null);
  // Comparar agents: o mesmo pedido também vai para estas CLIs, cada uma na sua worktree.
  const [alsoTo, setAlsoTo] = useState<AgentKind[]>([]);
  // Reenvios automáticos se falhar (0 = não).
  const [autoRetry, setAutoRetry] = useState(0);
  const [timeout, setTimeoutMins] = useState(Number(defaults.taskTimeout));
  // Preset que revisa o diff ao concluir (só com worktree).
  const [reviewWith, setReviewWith] = useState<string | null>(null);
  // Critérios de aceite, um por linha.
  const [criteria, setCriteria] = useState("");
  const criteriaList = criteria.split("\n").map((c) => c.trim()).filter(Boolean);
  // Agendar: horário local (`datetime-local`) e se repete todo dia.
  const [schedule, setSchedule] = useState<Schedule | null>(null);
  const scheduledAt = schedule && schedule.at ? new Date(schedule.at) : null;
  const scheduleInvalid = schedule != null && (!scheduledAt || Number.isNaN(scheduledAt.getTime()) || scheduledAt.getTime() < Date.now() - 60_000);
  const [isolate, setIsolate] = usePersistentState("av.isolate", false);

  const selected = agents.find((a) => a.kind === agent);
  const project = projects.find((p) => p.id === projectId);
  const cwd = project?.path ?? "";
  const { data: allTasks = [] } = useTasks();
  const history = useMemo(() => recentPrompts(allTasks), [allTasks]);
  const favorites = useFavoritePrompts().data ?? [];
  const setFavorites = useSetFavoritePrompts();
  const favorite = isFavorite(favorites, prompt);
  const waitable = useMemo(
    () => project
      ? allTasks.filter((task) => !task.parent_id && !isTerminal(task.status) && projectOf(task.cwd, projects)?.id === project.id)
      : [],
    [allTasks, project, projects],
  );
  // Pedido repetido: compara o prompt (com debounce) às tarefas que o app já tem.
  const typed = useDebounced(prompt, 300);
  const duplicate = useMemo(
    () => open && defaults.warnDuplicatePrompt && project
      ? findDuplicate(typed, allTasks, (dir) => projectOf(dir, projects)?.id === project.id, Date.now())
      : null,
    [open, defaults.warnDuplicatePrompt, project, typed, allTasks, projects],
  );
  // `null` = a pasta não é um repositório; sem commits não há de onde criar a branch.
  const git = useProjectGit(open ? project?.id : undefined).data;
  const canIsolate = git === undefined || git?.head != null;
  const hasRepo = git != null;
  const comparing = alsoTo.filter((kind) => kind !== agent).length > 0 && canIsolate && hasRepo;
  const isolated = comparing || ((presetIsolate ?? isolate) && canIsolate);
  const changeRole = useStableCallback((value: string) => {
    setRole(value);
    const next = presets.find((p) => p.name.toLowerCase() === value.trim().toLowerCase());
    if (next?.id === preset?.id) return;
    // Escolher um preset preenche o formulário; ainda dá para ajustar antes de enviar.
    if (next) {
      setAgent(next.agent);
      setModel(next.model);
      setEffort(next.effort);
      setAutonomy(next.autonomy);
    }
    setPresetIsolate(next ? next.isolated : null);
  });
  const autonomyLabel = t(`delegate.autonomy.${autonomy}`);
  const ompEdit = agent === "omp" && autonomy === "edit";
  const canSubmit =
    !scheduleInvalid &&
    prompt.trim() !== "" && project != null && !submitTask.isPending && selected?.available !== false;

  // O pedido como vai para o daemon; a prévia usa o mesmo.
  const currentSpec = (): TaskSpec => ({
    agent,
    prompt,
    cwd,
    role: preset ? null : role.trim() || null,
    preset_id: preset?.id ?? null,
    model: model?.trim() || null,
    effort,
    autonomy,
    isolated,
    source,
    // Só vai quando há espera: sem ela o pedido fica igual ao de antes.
    ...(after && waitable.some((w) => w.id === after) ? { after } : {}),
    ...(schedule && scheduledAt ? { start_at: scheduledAt.toISOString(), repeat_daily: schedule.daily } : {}),
    ...(autoRetry > 0 ? { auto_retry: autoRetry } : {}),
    ...(timeout > 0 ? { timeout_secs: timeout * 60 } : {}),
    ...(criteriaList.length > 0 ? { criteria: criteriaList } : {}),
    ...(isolated && reviewWith && presets.some((p) => p.id === reviewWith) ? { review_with: reviewWith } : {}),
    ...(agent === "claude_code" && account ? { account } : {}),
  });

  const submit = async () => {
    if (!canSubmit) return;
    setError(null);
    try {
      const task = await submitTask.mutateAsync(currentSpec());
      // Os outros agents recebem o mesmo pedido, sem o modelo e o esforço (são de outra CLI).
      const others = comparing
        ? await Promise.all(
            alsoTo
              .filter((kind) => kind !== agent)
              .map((kind) =>
                submitTask.mutateAsync({
                  agent: kind,
                  prompt,
                  cwd,
                  role: role.trim() || null,
                  autonomy,
                  isolated: true,
                  source,
                }),
              ),
          )
        : [];
      setAlsoTo([]);
      setLastProject(project!.id);
      setPrompt("");
      setSource(null);
      setRole("");
      setPresetIsolate(null);
      setModel(null);
      setEffort(null);
      setAfter(null);
      setSchedule(null);
      setOpen(false);
      toast.success(t("delegate.submitted"), { description: task.role ?? task.prompt.slice(0, 80) });
      if (others.length > 0) void navigate({ to: "/compare", search: { ids: [task, ...others].map((x) => x.id).join(",") } });
      else void navigate({ to: "/tasks/$taskId", params: { taskId: task.id }, search: (s) => s });
    } catch (e) {
      setError(e instanceof Error ? e.message : "");
    }
  };

  const { data: templates = [] } = useTemplates();
  const saveTemplate = useSaveTemplate();
  const [saveOpen, setSaveOpen] = useState(false);
  const [templateName, setTemplateName] = useState("");
  const existingTemplate = templates.find((tpl) => tpl.name.toLowerCase() === templateName.trim().toLowerCase());
  const applyTemplate = (template: TaskTemplate) => {
    const templatePreset = presets.find((p) => p.id === template.preset_id);
    setRole(templatePreset?.name ?? template.role ?? "");
    setAgent(template.agent);
    setModel(template.model);
    setEffort(template.effort);
    setAutonomy(template.autonomy === "full" ? "edit" : template.autonomy);
    setPresetIsolate(template.isolated);
    setPrompt(template.prompt);
    if (template.project_id && projects.some((p) => p.id === template.project_id)) setProjectId(template.project_id);
  };
  const storeTemplate = async () => {
    try {
      const saved = await saveTemplate.mutateAsync({
        id: existingTemplate?.id ?? null,
        input: {
          name: templateName.trim(),
          agent,
          prompt,
          project_id: project?.id ?? null,
          preset_id: preset?.id ?? null,
          role: preset ? null : role.trim() || null,
          model: model?.trim() || null,
          effort,
          autonomy,
          isolated,
        },
      });
      setSaveOpen(false);
      toast.success(t("templates.saved", { name: saved.name }));
    } catch (e) {
      toast.error(t("templates.saveError"), { description: e instanceof Error ? e.message : undefined });
    }
  };

  // Padrões do projeto (agent, preset, autonomia, worktree) por cima das preferências.
  const applyProjectDefaults = (id: string | null) => {
    const own = projects.find((p) => p.id === id)?.defaults;
    if (!own) return;
    const ownPreset = presets.find((p) => p.id === own.preset_id);
    if (ownPreset) {
      setRole(ownPreset.name);
      setAgent(ownPreset.agent);
      setModel(ownPreset.model);
      setEffort(ownPreset.effort);
      setAutonomy(ownPreset.autonomy === "full" ? "edit" : ownPreset.autonomy);
      setPresetIsolate(ownPreset.isolated);
    }
    if (own.agent) {
      setAgent(own.agent);
      if (!ownPreset) setModel(defaults.defaultModels[own.agent] ?? null);
    }
    if (own.autonomy && own.autonomy !== "full") setAutonomy(own.autonomy);
    if (own.isolated != null) setPresetIsolate(own.isolated);
  };
  const changeProject = useStableCallback((next: string | null) => {
    if (next === projectId) return;
    setSource(null);
    setProjectId(next);
    applyProjectDefaults(next);
  });
  const changeIsolate = useStableCallback((value: boolean) => (preset ? setPresetIsolate(value) : setIsolate(value)));
  const changeAgent = useStableCallback((next: AgentKind) => {
    if (next === agent) return;
    setAgent(next);
    setModel(defaults.defaultModels[next] ?? null);
    setEffort(null);
  });
  const pickWorkItem = useStableCallback((item: WorkItem | null) => {
    setSource(item && toWorkItemRef(item));
    if (!item) return;
    // Preenche as instruções; o que já estava escrito fica antes.
    const text = workItemPrompt(item, t("workItems.sourceLabel"));
    setPrompt((current) => (current.trim() ? `${current.trimEnd()}\n\n${text}` : text));
  });
  const estimateQuery = useMemo(
    () => ({ agent, model, preset_id: preset?.id ?? null, project: projectId }),
    [agent, model, preset?.id, projectId],
  );

  const change = (next: boolean) => {
    if (next) {
      setAgent(defaults.agent);
      const initialProject = defaultProject(projects, params.taskId ? current?.cwd ?? null : null, lastProject);
      setProjectId(initialProject);
      setAutonomy(defaults.autonomy);
      setTimeoutMins(Number(defaults.taskTimeout));
      setModel(defaults.defaultModels[defaults.agent] ?? null);
      setEffort(null);
      setSource(null);
      setRole("");
      setPresetIsolate(null);
      setAfter(null);
      setSchedule(null);
      setAlsoTo([]);
      setAutoRetry(0);
      setReviewWith(null);
      setCriteria("");
      applyProjectDefaults(initialProject);
    }
    setOpen(next);
  };
  useCommand("delegate", (payload) => {
    if (disabled || projects.length === 0) return;
    change(true);
    // Editar e reenviar: o formulário começa com a tarefa de origem.
    if (isTask(payload)) applyTask(payload);
    // "Pedir ao agent" no editor: só o prompt e o projeto; o resto fica nos padrões.
    else if (isPrefill(payload)) applyPrefill(payload);
  });
  const applyPrefill = ({ prompt: given, cwd: dir, role: givenRole }: DelegatePrefill) => {
    if (givenRole) changeRole(givenRole);
    // Sem texto (ex.: "Delegar neste projeto"), só escolhe o projeto e mantém o rascunho.
    const text = given || prompt;
    if (given) setPrompt(given);
    setHistoryIndex(-1);
    const origin = projectOf(dir, projects);
    if (origin) setProjectId(origin.id);
    // O pedido vai no fim, depois do trecho: o cursor espera ali.
    requestAnimationFrame(() => {
      const field = promptRef.current;
      if (!field) return;
      field.focus();
      field.setSelectionRange(text.length, text.length);
      field.scrollTop = field.scrollHeight;
    });
  };
  const applyTask = (task: Task) => {
    const taskPreset = presets.find((p) => p.id === task.preset_id);
    setRole(taskPreset?.name ?? task.role ?? "");
    setAgent(task.agent);
    setModel(task.model ?? null);
    setEffort(task.effort ?? null);
    setAccount(task.account ?? null);
    setAutonomy(task.autonomy === "full" ? "edit" : task.autonomy);
    setPresetIsolate(task.isolated ?? false);
    setPrompt(task.prompt);
    setSource(task.source ?? null);
    const origin = projectOf(task.cwd, projects);
    if (origin) setProjectId(origin.id);
  };

  const ghostButton = "text-muted-fg h-auto border-transparent bg-transparent px-1.5 py-0.5 text-xs shadow-none";

  return (
    <Dialog open={open} onOpenChange={change}>
      <DialogTrigger shortcut={defaults.keyboardShortcuts ? "n" : undefined} disabled={disabled || projects.length === 0}
        title={projects.length === 0 ? t("delegate.noProject") : undefined} className="bg-primary text-primary-fg border-primary">
        <PlusIcon /> {t("delegate.title")} <DialogShortcut className="opacity-70" />
      </DialogTrigger>
      <DialogBackdrop />
      <DialogContent className="h-[min(58rem,calc(100dvh-2rem))] w-[min(84rem,calc(100vw-2rem))] gap-0 overflow-hidden p-0">
        <form
          className="flex h-full min-h-0 flex-col"
          onSubmit={(e) => {
            e.preventDefault();
            void submit();
          }}
        >
          <header className="border-line flex shrink-0 items-start justify-between gap-4 border-b px-6 py-4">
            <div className="flex min-w-0 flex-col gap-1">
              <DialogTitle className="text-lg font-semibold">{t("delegate.title")}</DialogTitle>
              <DialogDescription className="text-muted-fg text-sm">
                {t("delegate.description")}
              </DialogDescription>
            </div>
            {templates.length > 0 && (
              <Menu onAction={(value) => {
                const template = templates.find((tpl) => tpl.id === value);
                if (template) applyTemplate(template);
              }}>
                <MenuTrigger className="shrink-0">
                  <LayoutTemplateIcon aria-hidden /> {t("templates.use")}
                </MenuTrigger>
                <MenuContent className="min-w-56">
                  {templates.map((template) => (
                    <MenuItem key={template.id} value={template.id}>
                      <BrandDot brand={AGENT_BRAND[template.agent]} />
                      {template.name}
                    </MenuItem>
                  ))}
                </MenuContent>
              </Menu>
            )}
          </header>

          <div className="grid min-h-0 flex-1 grid-cols-1 overflow-y-auto lg:grid-cols-[minmax(0,1fr)_minmax(20rem,26rem)] lg:overflow-hidden">
            <div className="flex min-h-0 flex-col gap-5 px-6 py-5 lg:overflow-y-auto">
              <div className="grid gap-4 md:grid-cols-2">
                <RoleField role={role} preset={preset} presets={presets} onChange={changeRole} />
                <ProjectField projects={projects} projectId={projectId} cwd={cwd} onChange={changeProject} />
              </div>

              {project && (
                <MemoWorkItemPicker key={project.id} projectId={project.id} value={source} onChange={pickWorkItem} />
              )}

              <Field invalid={error != null} className="flex min-h-80 flex-1 flex-col">
                <span className="flex flex-wrap items-center justify-between gap-2">
                  <FieldLabel>{t("delegate.instructions")}</FieldLabel>
                  <span className="flex items-center gap-1">
                    <FileReferencePicker
                      projectId={project?.id}
                      open={filePicker}
                      onOpenChange={(next) => {
                        setFilePicker(next);
                        if (!next) setMention(null);
                      }}
                      onPick={(path) => {
                        const result = insertReference(prompt, path, mention != null ? { mention } : { caret: caret.current });
                        setPrompt(result.text);
                        setMention(null);
                        setFilePicker(false);
                        requestAnimationFrame(() => {
                          promptRef.current?.focus();
                          promptRef.current?.setSelectionRange(result.caret, result.caret);
                        });
                      }}
                    />
                    {prompt.trim() && (
                      <Button
                        aria-pressed={favorite}
                        aria-label={t(favorite ? "delegate.unfavorite" : "delegate.favorite")}
                        title={t(favorite ? "delegate.unfavorite" : "delegate.favorite")}
                        disabled={setFavorites.isPending}
                        onClick={() => setFavorites.mutate(toggleFavorite(favorites, prompt), {
                          onError: (e) => toast.error(t("delegate.favoriteError"), { description: e.message }),
                        })}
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
                      onPick={(text) => setPrompt(text)}
                    />
                    <PromptMenu
                      prompts={history}
                      icon={<HistoryIcon aria-hidden className="size-3.5" />}
                      label={t("delegate.recentPrompts")}
                      className={ghostButton}
                      onPick={(text, index) => {
                        setPrompt(text);
                        setHistoryIndex(index);
                      }}
                    />
                  </span>
                </span>
                <Textarea
                  autoFocus
                  rows={10}
                  value={prompt}
                  ref={promptRef}
                  onValueChange={(value) => {
                    const at = project ? typedMention(prompt, value) : null;
                    setPrompt(value);
                    setHistoryIndex(-1);
                    if (at != null) {
                      setMention(at);
                      setFilePicker(true);
                    }
                  }}
                  // Guarda o cursor ao sair do campo: o botão de arquivo insere ali.
                  onBlur={(event: React.FocusEvent<HTMLTextAreaElement>) => {
                    caret.current = event.currentTarget.selectionStart;
                  }}
                  onKeyDown={(event) => {
                    // ↑/↓ percorrem os prompts recentes só com o campo vazio ou já navegando no histórico.
                    if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return;
                    if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
                    if (prompt.trim() && historyIndex === -1) return;
                    const next = stepHistory(historyIndex, event.key === "ArrowUp" ? 1 : -1, history.length);
                    if (next === historyIndex) return;
                    event.preventDefault();
                    setHistoryIndex(next);
                    setPrompt(next === -1 ? "" : history[next]);
                  }}
                  submitShortcut="mod+enter"
                  required
                  placeholder={t("delegate.instructionsPlaceholder")}
                  className="min-h-56 flex-1 resize-none font-mono text-sm leading-relaxed"
                />
                {error !== null ? (
                  <FieldError match>
                    {error ? t("projects.errorWithDetail", { message: t("delegate.submitError"), detail: error }) : t("delegate.submitError")}
                  </FieldError>
                ) : (
                  <FieldDescription>{t("delegate.submitShortcut")}</FieldDescription>
                )}
              </Field>

              {duplicate && (
                <p role="status" className="text-muted-fg flex items-center gap-1.5 text-xs">
                  <CopyIcon aria-hidden className="text-queued size-3.5 shrink-0" />
                  <span>
                    {duplicate.status === "completed"
                      ? t("delegate.duplicate.completed", { when: relative(duplicate.finished_at ?? duplicate.created_at, Date.now()) })
                      : t(`delegate.duplicate.${duplicate.status}`)}
                  </span>
                  <a href={`#/tasks/${duplicate.id}`} onClick={() => setOpen(false)} className="text-primary underline-offset-2 hover:underline">
                    {t("delegate.duplicate.open", { id: shortId(duplicate.id) })}
                  </a>
                </p>
              )}

              <CriteriaField value={criteria} onChange={setCriteria} />

              <SpecPreview spec={currentSpec} disabled={!prompt.trim() || !project} />
            </div>

            <aside className="border-line bg-muted/40 flex min-h-0 flex-col gap-6 border-t px-5 py-5 lg:overflow-y-auto lg:border-s lg:border-t-0">
              <AgentSection
                agent={agent}
                onAgentChange={changeAgent}
                catalogEnabled={open && selected?.available === true}
                model={model}
                effort={effort}
                autonomy={autonomy}
                onModelChange={setModel}
                onEffortChange={setEffort}
                onAutonomyChange={setAutonomy}
                account={account}
                onAccountChange={setAccount}
              />
              <RunSection
                schedule={schedule}
                scheduleInvalid={scheduleInvalid}
                onScheduleChange={setSchedule}
                waitable={waitable}
                after={after}
                onAfterChange={setAfter}
                isolated={isolated}
                canIsolate={canIsolate}
                hasRepo={hasRepo}
                comparing={comparing}
                onIsolateChange={changeIsolate}
                agent={agent}
                alsoTo={alsoTo}
                onAlsoToChange={setAlsoTo}
                presets={presets}
                reviewWith={reviewWith}
                onReviewWithChange={setReviewWith}
              />
              <LimitsSection
                autoRetry={autoRetry}
                onAutoRetryChange={setAutoRetry}
                timeout={timeout}
                onTimeoutChange={setTimeoutMins}
              />
            </aside>
          </div>

          <footer className="border-line flex shrink-0 flex-wrap items-center gap-x-4 gap-y-2 border-t px-6 py-3">
            <Popover open={saveOpen} onOpenChange={(next) => {
              if (next) setTemplateName(templates.find((tpl) => tpl.prompt === prompt)?.name ?? "");
              setSaveOpen(next);
            }}>
              <PopoverTrigger disabled={!prompt.trim()}>
                <BookmarkPlusIcon aria-hidden /> {t("templates.save")}
              </PopoverTrigger>
              <PopoverContent className="flex w-72 flex-col gap-3">
                <PopoverTitle className="font-medium">{t("templates.save")}</PopoverTitle>
                <Field>
                  <FieldLabel>{t("templates.name")}</FieldLabel>
                  <Input value={templateName} onChange={(e) => setTemplateName(e.currentTarget.value)}
                    placeholder={t("templates.namePlaceholder")} />
                  <FieldDescription>
                    {existingTemplate ? t("templates.overwrite") : t("templates.saveHint")}
                  </FieldDescription>
                </Field>
                <Button type="button" disabled={!templateName.trim() || saveTemplate.isPending}
                  className="bg-primary text-primary-fg border-primary" onClick={() => void storeTemplate()}>
                  {t(existingTemplate ? "templates.update" : "templates.saveConfirm")}
                </Button>
              </PopoverContent>
            </Popover>
            <div className="ms-auto flex min-w-0 flex-col items-end">
              <MemoEstimateHint enabled={open} timeoutSecs={timeout * 60} query={estimateQuery} />
              <LimitWarning agent={agent} />
            </div>
            <div className="flex gap-2">
              <DialogClose>{t("projects.cancel")}</DialogClose>
              <Button
                type="submit"
                disabled={!canSubmit}
                className="bg-primary text-primary-fg border-primary"
                data-agent-confirm={t(ompEdit ? "delegate.confirmUnsandboxedWrites" : "delegate.confirm", {
                  agent: selected?.label ?? t("delegate.defaultAgent"),
                  path: cwd,
                  autonomy: autonomyLabel,
                })}
              >
                <SendIcon /> {t(submitTask.isPending ? "delegate.submitting" : "delegate.submit")}
              </Button>
            </div>
          </footer>
        </form>
      </DialogContent>
    </Dialog>
  );
}

function useDebounced<T>(value: T, ms: number): T {
  const [debounced, setDebounced] = useState(value);
  useEffect(() => {
    const id = setTimeout(() => setDebounced(value), ms);
    return () => clearTimeout(id);
  }, [value, ms]);
  return debounced;
}

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-4">
      <h3 className="text-muted-fg text-xs font-semibold tracking-wide uppercase">{title}</h3>
      {children}
    </section>
  );
}

const PromptMenu = memo(function PromptMenu({ prompts, icon, label, className, onPick }: {
  prompts: string[];
  icon: ReactNode;
  label: string;
  className: string;
  onPick: (text: string, index: number) => void;
}) {
  if (prompts.length === 0) return null;
  return (
    <Menu onAction={(value) => {
      const index = Number(value);
      const chosen = prompts[index];
      if (chosen != null) onPick(chosen, index);
    }}>
      <MenuTrigger className={className}>
        {icon} {label}
      </MenuTrigger>
      <MenuContent className="max-w-[min(36rem,90vw)]">
        {prompts.map((text, i) => (
          <MenuItem key={text} value={String(i)} className="block max-w-full truncate">
            {text.split("\n", 1)[0]}
          </MenuItem>
        ))}
      </MenuContent>
    </Menu>
  );
});

const RoleField = memo(function RoleField({ role, preset, presets, onChange }: {
  role: string;
  preset: Preset | undefined;
  presets: Preset[];
  onChange: (value: string) => void;
}) {
  const { t } = useTranslation();
  return (
    // A raiz do Autocomplete não renderiza elemento; o div imita o layout do Field.
    <div className="flex min-w-0 flex-col gap-[calc(var(--ui-spacing)*1.5)]">
      <Autocomplete value={role} onValueChange={onChange} openOnFocus>
        <AutocompleteLabel>{t("delegate.role")}</AutocompleteLabel>
        <AutocompleteInput placeholder={t("delegate.roleExample")} className="w-full" />
        <AutocompleteContent>
          <AutocompleteList>
            {presets.map((p) => (
              <AutocompleteItem
                key={p.id}
                value={p.name}
                // Sem `label`, o campo recebe o texto do item inteiro (nome + descrição) e o preset não casa.
                label={p.name}
                keywords={[p.description, p.agent]}
                className="flex flex-col items-start gap-0.5"
              >
                <span className="flex w-full items-center gap-2">
                  <BrandDot brand={AGENT_BRAND[p.agent]} />
                  <span className="min-w-0 truncate font-medium">{p.name}</span>
                </span>
                {p.description && <span className="text-muted-fg text-xs">{p.description}</span>}
              </AutocompleteItem>
            ))}
          </AutocompleteList>
        </AutocompleteContent>
      </Autocomplete>
      <p data-slot="field-description" className="text-muted-fg text-sm">
        {preset
          ? t("delegate.presetHint", { name: preset.name })
          : t(role.trim() ? "delegate.roleFreeHint" : "delegate.roleHint")}
      </p>
    </div>
  );
});

const ProjectField = memo(function ProjectField({ projects, projectId, cwd, onChange }: {
  projects: Project[];
  projectId: string | null;
  cwd: string;
  onChange: (id: string | null) => void;
}) {
  const { t } = useTranslation();
  return (
    <Field>
      <FieldLabel>{t("delegate.project")}</FieldLabel>
      <Select
        value={projectId}
        onValueChange={(value) => onChange(typeof value === "string" ? value : null)}
        items={projects.map((p) => ({ value: p.id, label: p.name }))}
        placeholder={t("delegate.chooseProject")}
        required
      >
        <SelectTrigger className="w-full justify-between">
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          {projects.map((p) => (
            <SelectItem key={p.id} value={p.id} className="flex flex-col items-start gap-0">
              <span>{p.name}</span>
              <span className="text-muted-fg font-mono text-xs">{p.path}</span>
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
      <FieldDescription className="truncate font-mono text-xs" title={cwd || undefined}>
        {cwd || t("delegate.projectHint")}
      </FieldDescription>
    </Field>
  );
});

const CriteriaField = memo(function CriteriaField({ value, onChange }: { value: string; onChange: (value: string) => void }) {
  const { t } = useTranslation();
  return (
    <Field>
      <FieldLabel>{t("delegate.criteria")}</FieldLabel>
      <Textarea rows={3} value={value} onValueChange={onChange} placeholder={t("delegate.criteriaPlaceholder")} />
      <FieldDescription>{t("delegate.criteriaHint")}</FieldDescription>
    </Field>
  );
});

const AgentSection = memo(function AgentSection({
  agent, onAgentChange, catalogEnabled, model, effort, autonomy, onModelChange, onEffortChange, onAutonomyChange,
  account, onAccountChange,
}: {
  agent: AgentKind;
  onAgentChange: (agent: AgentKind) => void;
  catalogEnabled: boolean;
  model: string | null;
  effort: string | null;
  autonomy: Autonomy;
  onModelChange: (model: string | null) => void;
  onEffortChange: (effort: string | null) => void;
  onAutonomyChange: (autonomy: Autonomy) => void;
  account: string | null;
  onAccountChange: (account: string | null) => void;
}) {
  const { t } = useTranslation();
  const { data: agents = [] } = useAgents();
  // Só com mais de uma conta do Claude Code; a primeira é a do daemon (vai como `null`).
  const accounts = agent === "claude_code" ? agents.find((a) => a.kind === agent)?.accounts ?? [] : [];
  const names = accounts.map((a) => a.name);
  const currentAccount = account && names.includes(account) ? account : names[0];
  const ompEdit = agent === "omp" && autonomy === "edit";
  return (
    <Section title={t("delegate.section.agent")}>
      <FieldSet>
        <FieldLegend>{t("delegate.agent")}</FieldLegend>
        <SegmentedControl
          aria-label={t("delegate.agent")}
          value={agent}
          onValueChange={(v) => isAgentKind(v) && onAgentChange(v)}
          className="w-full"
        >
          <SegmentedControlIndicator />
          {agents.map((a) => (
            <SegmentedControlItem
              key={a.kind}
              value={a.kind}
              disabled={!a.available}
              className="h-auto min-w-0 flex-1 flex-col gap-0 py-1.5"
            >
              <span className="inline-flex max-w-full items-center gap-1.5 truncate font-medium">
                <BrandDot brand={AGENT_BRAND[a.kind]} />
                {a.label}
              </span>
              <span className="text-muted-fg max-w-full truncate font-mono text-xs">
                {a.available ? a.binary : t("delegate.notInstalled")}
              </span>
            </SegmentedControlItem>
          ))}
        </SegmentedControl>
      </FieldSet>

      {accounts.length > 1 && (
        <FieldSet>
          <FieldLegend>{t("delegate.account")}</FieldLegend>
          <SegmentedControl
            aria-label={t("delegate.account")}
            value={currentAccount}
            onValueChange={(v) => v && onAccountChange(v === names[0] ? null : v)}
            className="w-full"
          >
            <SegmentedControlIndicator />
            {accounts.map((a) => (
              <SegmentedControlItem key={a.name} value={a.name} title={a.name}
                className={cx("min-w-0 flex-1 truncate text-xs", !a.label && "font-mono")}>
                {a.label || a.name}
              </SegmentedControlItem>
            ))}
          </SegmentedControl>
          <FieldDescription>{t("delegate.accountHint")}</FieldDescription>
        </FieldSet>
      )}

      <ModelFields
        agent={agent}
        enabled={catalogEnabled}
        model={model}
        effort={effort}
        onModelChange={onModelChange}
        onEffortChange={onEffortChange}
      />

      <FieldSet>
        <FieldLegend>{t("delegate.autonomy")}</FieldLegend>
        <SegmentedControl
          aria-label={t("delegate.autonomy")}
          value={autonomy}
          onValueChange={(v) => v && onAutonomyChange(v as Autonomy)}
          className="w-full"
        >
          <SegmentedControlIndicator />
          {AUTONOMY.map((id) => (
            <SegmentedControlItem key={id} value={id} className="flex-1">
              {t(`delegate.autonomy.${id}`)}
            </SegmentedControlItem>
          ))}
        </SegmentedControl>
        <FieldDescription
          className={autonomy === "full" || ompEdit ? "text-cancelled flex items-center gap-1.5" : undefined}
        >
          {(autonomy === "full" || ompEdit) && <TriangleAlertIcon aria-hidden className="size-3.5 shrink-0" />}
          {t(ompEdit ? "delegate.ompEditHint" : `delegate.autonomyHint.${autonomy}`)}
        </FieldDescription>
      </FieldSet>
    </Section>
  );
});

const RunSection = memo(function RunSection({
  schedule, scheduleInvalid, onScheduleChange, waitable, after, onAfterChange, isolated, canIsolate, hasRepo, comparing,
  onIsolateChange, agent, alsoTo, onAlsoToChange, presets, reviewWith, onReviewWithChange,
}: {
  schedule: Schedule | null;
  scheduleInvalid: boolean;
  onScheduleChange: (schedule: Schedule | null) => void;
  waitable: Task[];
  after: string | null;
  onAfterChange: (id: string | null) => void;
  isolated: boolean;
  canIsolate: boolean;
  hasRepo: boolean;
  comparing: boolean;
  onIsolateChange: (value: boolean) => void;
  agent: AgentKind;
  alsoTo: AgentKind[];
  onAlsoToChange: Dispatch<SetStateAction<AgentKind[]>>;
  presets: Preset[];
  reviewWith: string | null;
  onReviewWithChange: (id: string | null) => void;
}) {
  const { t } = useTranslation();
  const { data: agents = [] } = useAgents();
  const others = agents.filter((a) => a.available && a.kind !== agent);
  return (
    <Section title={t("delegate.section.run")}>
      <Field>
        <FieldLabel>{t("delegate.when")}</FieldLabel>
        <SegmentedControl
          value={schedule ? "later" : "now"}
          onValueChange={(v) => onScheduleChange(v === "later" ? { at: defaultScheduleTime(), daily: false } : null)}
          className="w-full"
        >
          <SegmentedControlIndicator />
          <SegmentedControlItem value="now" className="flex-1">{t("delegate.whenNow")}</SegmentedControlItem>
          <SegmentedControlItem value="later" className="flex-1">{t("delegate.whenLater")}</SegmentedControlItem>
        </SegmentedControl>
        <FieldDescription className={scheduleInvalid ? "text-failed" : undefined}>
          {scheduleInvalid ? t("delegate.scheduleInvalid") : schedule ? t("delegate.scheduleHint") : t("delegate.whenNowHint")}
        </FieldDescription>
      </Field>
      {schedule && (
        <span className="flex flex-wrap items-center gap-3">
          <Input
            type="datetime-local"
            aria-label={t("delegate.scheduleAt")}
            value={schedule.at}
            onChange={(e) => onScheduleChange({ ...schedule, at: e.currentTarget.value })}
            className="min-w-0 flex-1"
          />
          <label data-slot="label" className="flex items-center gap-2 text-sm">
            <Checkbox checked={schedule.daily} onCheckedChange={(v) => onScheduleChange({ ...schedule, daily: v === true })}>
              <CheckboxIndicator><CheckIcon aria-hidden="true" /></CheckboxIndicator>
            </Checkbox>
            {t("delegate.repeatDaily")}
          </label>
        </span>
      )}

      {waitable.length > 0 && (
        <Field>
          <FieldLabel>{t("delegate.after")}</FieldLabel>
          <Select
            value={after ?? NOW}
            onValueChange={(value) => onAfterChange(typeof value === "string" && value !== NOW ? value : null)}
            items={[{ value: NOW, label: t("delegate.afterNow") }, ...waitable.map((w) => ({ value: w.id, label: taskTitle(w) }))]}
          >
            <SelectTrigger className="w-full justify-between">
              <SelectValue className="truncate" />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value={NOW}>{t("delegate.afterNow")}</SelectItem>
              {waitable.map((w) => (
                <SelectItem key={w.id} value={w.id} className="flex flex-col items-start gap-0">
                  <span className="max-w-full truncate">{taskTitle(w)}</span>
                  <span className="text-muted-fg text-xs">{t(`task.status.${w.status}`)} · {shortId(w.id)}</span>
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
          <FieldDescription>{t("delegate.afterHint")}</FieldDescription>
        </Field>
      )}

      <Field>
        <div className="flex items-start justify-between gap-4">
          <div className="flex min-w-0 flex-col gap-1">
            <FieldLabel>{t("delegate.isolate")}</FieldLabel>
            <FieldDescription>
              {t(canIsolate ? "delegate.isolateHint" : "delegate.isolateUnavailable")}
            </FieldDescription>
          </div>
          <Switch checked={isolated} onCheckedChange={onIsolateChange} disabled={!canIsolate || comparing}>
            <SwitchThumb />
          </Switch>
        </div>
      </Field>

      {isolated && presets.length > 0 && (
        <Field>
          <FieldLabel>{t("delegate.reviewWith")}</FieldLabel>
          <Select
            value={reviewWith ?? NOW}
            onValueChange={(value) => onReviewWithChange(typeof value === "string" && value !== NOW ? value : null)}
            items={[{ value: NOW, label: t("delegate.reviewNone") }, ...presets.map((p) => ({ value: p.id, label: p.name }))]}
          >
            <SelectTrigger className="w-full justify-between">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value={NOW}>{t("delegate.reviewNone")}</SelectItem>
              {presets.map((p) => <SelectItem key={p.id} value={p.id}>{p.name}</SelectItem>)}
            </SelectContent>
          </Select>
          <FieldDescription>{t("delegate.reviewHint")}</FieldDescription>
        </Field>
      )}

      {others.length > 0 && (
        <fieldset className="flex flex-col gap-1.5">
          <legend className="mb-1.5 text-sm font-medium">{t("delegate.compareWith")}</legend>
          <span className="flex flex-wrap gap-x-4 gap-y-2">
            {others.map((a) => (
              <label key={a.kind} data-slot="label" className="flex items-center gap-2 text-sm">
                <Checkbox
                  checked={alsoTo.includes(a.kind)}
                  disabled={!canIsolate || !hasRepo}
                  onCheckedChange={(v) =>
                    onAlsoToChange((current) => (v === true ? [...current, a.kind] : current.filter((k) => k !== a.kind)))
                  }
                >
                  <CheckboxIndicator><CheckIcon aria-hidden="true" /></CheckboxIndicator>
                </Checkbox>
                {AGENT_LABEL[a.kind]}
              </label>
            ))}
          </span>
          <p className="text-muted-fg text-xs">
            {t(canIsolate && hasRepo ? (comparing ? "delegate.compareOn" : "delegate.compareHint") : "delegate.compareUnavailable")}
          </p>
        </fieldset>
      )}
    </Section>
  );
});

const LimitsSection = memo(function LimitsSection({ autoRetry, onAutoRetryChange, timeout, onTimeoutChange }: {
  autoRetry: number;
  onAutoRetryChange: (n: number) => void;
  timeout: number;
  onTimeoutChange: (minutes: number) => void;
}) {
  const { t } = useTranslation();
  return (
    <Section title={t("delegate.section.limits")}>
      <Field>
        <FieldLabel>{t("delegate.autoRetry")}</FieldLabel>
        <SegmentedControl value={String(autoRetry)} onValueChange={(v) => v != null && onAutoRetryChange(Number(v))} className="w-full">
          <SegmentedControlIndicator />
          {[0, 1, 2, 3].map((n) => (
            <SegmentedControlItem key={n} value={String(n)} className="flex-1 px-1">
              {n === 0 ? t("delegate.autoRetryNo") : t("delegate.autoRetryTimes", { count: n })}
            </SegmentedControlItem>
          ))}
        </SegmentedControl>
        <FieldDescription>{t("delegate.autoRetryHint")}</FieldDescription>
      </Field>

      <Field>
        <FieldLabel>{t("delegate.timeout")}</FieldLabel>
        <SegmentedControl value={String(timeout)} onValueChange={(v) => v != null && onTimeoutChange(Number(v))} className="w-full">
          <SegmentedControlIndicator />
          {TASK_TIMEOUTS.map((m) => (
            <SegmentedControlItem key={m} value={m} className="flex-1 px-1">{timeoutLabel(Number(m), t)}</SegmentedControlItem>
          ))}
        </SegmentedControl>
        <FieldDescription>{t("delegate.timeoutHint")}</FieldDescription>
      </Field>
    </Section>
  );
});

function defaultProject(projects: Project[], taskCwd: string | null, last: string | null): string | null {
  return (
    projectOf(taskCwd, projects)?.id ??
    projects.find((p) => p.id === last)?.id ??
    projects[0]?.id ??
    null
  );
}
