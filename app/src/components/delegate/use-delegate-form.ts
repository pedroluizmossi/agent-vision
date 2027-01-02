import { useEffectiveProjects } from "@/lib/workspaces";
import { useCallback, useEffect, useLayoutEffect, useMemo, useReducer, useRef, useState, type SetStateAction } from "react";
import type { ToolsChoice } from "@/components/delegate/ToolsSection";
import { useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { toast } from "@ui-sdk/react/toast";
import { AGENT_LABEL, api, type AgentKind, type Autonomy, type Task, type TaskSpecInput, type WorkItem, type WorkItemRef } from "@/api";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { projectIntegrationsQuery, workItemQuery, useAgents, usePresets, useProjectGit, useSubmitTask, useTask, useTasks } from "@/lib/daemon";
import { useContextDraft } from "@/components/ContextChips";
import { addParts, type DraftPart, NO_PARTS } from "@/lib/draft-parts";
import { returnable } from "@/lib/message";
import { recentPrompts } from "@/lib/prompt-history";
import { taskRequest } from "@/lib/task-name";
import { findDuplicate } from "@/lib/duplicate-prompt";
import { projectOf } from "@/lib/projects";
import type { DelegatePrefill } from "@/lib/ask-agent";
import type { DelegatePlannedWork } from "@/lib/planned-work";
import type { UserSettings } from "@/lib/user-settings";
import {
  SUBMITTED_PATCH,
  buildSpec,
  compareSpecs,
  compareTargets,
  defaultProject,
  delegateReducer,
  findPreset,
  initialFields,
  isScheduleInvalid,
  openFields,
  projectDefaultsPatch,
  switchProjectPatch,
  taskPatch,
  waitableTasks,
  type DelegateFields,
  type Schedule,
} from "@/lib/delegate-form";
import { useRunAccount, useRunChoice } from "@/lib/run-choice";
import { deriveMode, folderConflict, isDelegateMode, modePatch, modePresets, modeUnavailable, offeredModes, projectOverridesMode, type DelegateMode } from "@/lib/delegate-modes";
import { useAttachmentDraft } from "@/components/ComposerParts";
import { toWorkItemRef } from "@/components/WorkItems";
import { citedItems, replaceWorkItemBlock, type CitedItem, sameSource, workItemPrompt, type DelegateWorkItem, type DraftWorkItem } from "@/lib/work-items";
import { MAX_RELATED } from "@/lib/work-items";
import { sourceOfLink } from "@/lib/work-item-sources";
import { dateTime } from "@/lib/format";

// Callback com identidade fixa que sempre chama a versão mais nova: as seções memoizadas não
// renderizam de novo a cada tecla digitada nas instruções.
function useStableCallback<A extends unknown[], R>(fn: (...args: A) => R) {
  const ref = useRef(fn);
  useLayoutEffect(() => {
    ref.current = fn;
  });
  return useCallback((...args: A) => ref.current(...args), []);
}

function useDebounced<T>(value: T, ms: number): T {
  const [debounced, setDebounced] = useState(value);
  useEffect(() => {
    const id = setTimeout(() => setDebounced(value), ms);
    return () => clearTimeout(id);
  }, [value, ms]);
  return debounced;
}

/**
 * Estado e regras do formulário do Delegar. Os campos ficam num reducer (`delegateReducer`, puro,
 * em `lib/delegate-form.ts`); o rascunho e o último projeto ficam no navegador, e a worktree começa pela
 * preferência `delegateIsolated`.
 */
export function useDelegateForm(defaults: UserSettings) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const { data: agents = [] } = useAgents();
  const projects = useEffectiveProjects();
  const { data: presets = [] } = usePresets();
  const { data: allTasks = [] } = useTasks();
  const params = useParams({ strict: false });
  const current = useTask(params.taskId ?? "").data;
  const submitTask = useSubmitTask();

  const [prefill, setPrefill] = useState<DelegatePrefill | null>(null);
  const [open, setOpen] = useState(false);
  const [optionsOpen, setOptionsOpen] = useState(false);
  const [fields, dispatch] = useReducer(delegateReducer, defaults, initialFields);
  const latestFields = useRef(fields);
  useLayoutEffect(() => {
    latestFields.current = fields;
  });
  const [lastProject, setLastProject] = usePersistentState<string | null>("av.lastProject", null);
  // O rascunho sobrevive a fechar o diálogo e a recarregar o app; some ao enviar.
  const [draftPrompt, setDraftPrompt] = usePersistentState("av.delegateDraft", "", 400);
  const [planned, setPlanned] = useState<DelegatePlannedWork | null>(null);
  const [plannedPrompt, setPlannedPrompt] = useState("");
  const prompt = planned ? plannedPrompt : draftPrompt;
  const setPrompt = useStableCallback((value: SetStateAction<string>) => {
    if (planned) setPlannedPrompt(value);
    else setDraftPrompt(value);
  });
  // O item cujo texto está no rascunho: escolher outro troca o bloco em vez de somar, e reabrir o
  // diálogo com o bloco ainda lá devolve o vínculo.
  const [draftItem, setDraftItem] = usePersistentState<DraftWorkItem | null>("av.delegateDraftItem", null);
  // Conferência da fonte do item ao trocar de projeto; nula quando não há uma em andamento. O ref
  // descarta a resposta de uma conferência que já não vale.
  const qc = useQueryClient();
  const sourceCheck = useRef<object | null>(null);
  const [checkingSource, setCheckingSource] = useState(false);
  const linkRun = useRef<object | null>(null);
  const [linking, setLinking] = useState<string | null>(null);
  const cancelSourceCheck = () => {
    linkRun.current = null;
    setLinking(null);
    sourceCheck.current = null;
    setCheckingSource(false);
  };
  // Posição no histórico de prompts (↑/↓ com o campo vazio ou já navegando); -1 = rascunho.
  const [historyIndex, setHistoryIndex] = useState(-1);
  const attachments = useAttachmentDraft((file) => api.uploadPendingAttachment(file));
  // Um envio que falhou pode ter consumido os anexos guardados: o próximo os guarda de novo.
  const attachmentsUsed = useRef(false);
  const [submitting, setSubmitting] = useState(false);
  const clearAttachments = () => {
    attachments.take();
    attachmentsUsed.current = false;
  };
  /** O rascunho foi usado em outro lugar (o pedido a um bot): some como no envio. */
  const clearDraft = () => {
    setCarried(NO_PARTS);
    setDraftPrompt("");
    setDraftItem(null);
    clearAttachments();
  };
  const promptRef = useRef<HTMLTextAreaElement>(null);
  // O que foi com o pedido que este repete ou continua: um chip por parte.
  const [carried, setCarried] = useState<DraftPart[]>(NO_PARTS);
  const [error, setError] = useState<string | null>(null);
  // Começa em cada abertura pela preferência `delegateIsolated`; a chave muda só este pedido.
  const [isolate, setIsolate] = useState(defaults.delegateIsolated);
  // Conexões e skills escolhidas só para esta tarefa; `null`: as das camadas, que o daemon resolve.
  const [tools, setTools] = useState<ToolsChoice>({ connections: null, skills: null });

  const preset = findPreset(presets, fields.role);
  const selected = agents.find((a) => a.kind === fields.agent);
  const project = projects.find((p) => p.id === fields.projectId);
  const cwd = project?.path ?? "";
  const context = useContextDraft({ projectId: project?.id, store: { items: carried, change: setCarried } });
  // A conta que ninguém escolheu aqui é a que o daemon usaria nesta pasta.
  const run = useRunAccount(fields.agent, fields.account, useRunChoice({ cwd, presetId: preset?.id, agent: fields.agent }, open));
  const history = useMemo(() => recentPrompts(allTasks), [allTasks]);
  const waitable = useMemo(() => waitableTasks(allTasks, project, projects), [allTasks, project, projects]);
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
  const comparing = compareTargets(fields).length > 0 && canIsolate && hasRepo;
  const isolated = comparing || ((fields.presetIsolate ?? isolate) && canIsolate);
  const roles = useMemo(() => modePresets(presets, defaults.coordinatorPreset), [presets, defaults.coordinatorPreset]);
  const mode = deriveMode(fields, roles, { isolated, canIsolate, preset });
  const modes = offeredModes(planned);
  const conflict = open ? folderConflict(allTasks, { cwd, fields, isolated }) : null;
  const scheduleInvalid = isScheduleInvalid(fields.schedule);
  const canSubmit =
    !scheduleInvalid && !checkingSource && !linking &&
    (prompt.trim() !== "" || context.hasItems) && !context.over && project != null && !submitting && !attachments.uploading && selected?.available !== false;

  // Setters com identidade fixa para as seções memoizadas.
  const set = useMemo(() => {
    const patch = (value: Partial<DelegateFields>) => dispatch({ type: "patch", patch: value });
    return {
      model: (model: string | null) => patch({ model }),
      effort: (effort: string | null) => patch({ effort }),
      autonomy: (autonomy: Autonomy) => patch({ autonomy }),
      account: (account: string | null) => patch({ account }),
      schedule: (schedule: Schedule | null) => patch({ schedule }),
      after: (after: string | null) => patch({ after }),
      reviewWith: (reviewWith: string | null) => patch({ reviewWith }),
      baseBranch: (baseBranch: string | null) => patch({ baseBranch }),
      criteria: (criteria: string) => patch({ criteria }),
      autoRetry: (autoRetry: number) => patch({ autoRetry }),
      timeout: (timeout: number) => patch({ timeout }),
      compare: (agent: AgentKind, on: boolean) => dispatch({ type: "compare", agent, on }),
    };
  }, []);

  const changeRole = useStableCallback((value: string) => dispatch({ type: "role", value, presets }));
  const changeProject = useStableCallback((next: string | null) => {
    if (planned || next === fields.projectId) return;
    const { projectId: from } = fields;
    const items = [...(fields.source ? [fields.source] : []), ...fields.related];
    // Trocar de novo com a conferência anterior em andamento desfaz o vínculo.
    const keepable = !sourceCheck.current && items.length > 0 && from && next ? { items, from, next } : null;
    cancelSourceCheck();
    if (!keepable) setDraftItem(null);
    dispatch({
      type: "patch",
      patch: {
        // O comentário vai pela fonte do projeto: o vínculo só fica se ela for a mesma no novo (o
        // board configurado vale para todos). Senão, o texto fica e o diálogo avisa.
        source: keepable ? fields.source : null,
        related: keepable ? fields.related : [],
        projectId: next,
        ...switchProjectPatch(fields, project, projects.find((p) => p.id === next), presets, defaults),
      },
    });
    if (keepable) void checkSource(keepable);
  });
  // Até a resposta chegar o envio espera: a tarefa não sai com um vínculo que o projeto não alcança.
  const checkSource = async ({ items, from, next }: { items: WorkItemRef[]; from: string; next: string }) => {
    const check = {};
    sourceCheck.current = check;
    setCheckingSource(true);
    const kept = await Promise.all([
      qc.fetchQuery(projectIntegrationsQuery(from)),
      qc.fetchQuery(projectIntegrationsQuery(next)),
    ]).then(([before, after]) => items.filter((item) => sameSource(item.provider, before, after)), (): WorkItemRef[] => []);
    if (sourceCheck.current !== check) return;
    cancelSourceCheck();
    const source = fields.source && kept.includes(fields.source) ? fields.source : null;
    setDraftItem((current) => current && source && { ...current, projectId: next });
    dispatch({ type: "patch", patch: { source, related: latestFields.current.related.filter((item) => kept.includes(item)) } });
  };
  const changeMode = (next: DelegateMode) => {
    if (!modes.includes(next) || modeUnavailable(next, roles, canIsolate)) return;
    dispatch({ type: "patch", patch: modePatch(next, fields, roles, presets, defaults, project) });
  };
  // Com a worktree já decidida pelo preset, pelo modo ou pelo projeto, a chave muda só este pedido.
  const changeIsolate = useStableCallback((value: boolean) =>
    preset || fields.presetIsolate !== null ? dispatch({ type: "patch", patch: { presetIsolate: value } }) : setIsolate(value),
  );
  const changeAgent = useStableCallback((next: AgentKind) =>
    dispatch({ type: "agent", agent: next, defaultModels: defaults.defaultModels }),
  );
  const itemBlock = (item: WorkItem) =>
    workItemPrompt(item, {
      source: t("workItems.sourceLabel"),
      parent: t("workItems.promptParent"),
      children: t("workItems.promptChildren"),
      comments: t("workItems.promptComments"),
      date: dateTime,
    });
  // Preenche as instruções com o item. O texto do item anterior, se ainda está inteiro, dá lugar
  // ao novo; o que o usuário escreveu fica onde estava.
  const insertWorkItem = (item: WorkItem, projectId: string | null) => {
    const block = itemBlock(item);
    const previous = draftItem?.block ?? null;
    setDraftPrompt((current) => replaceWorkItemBlock(current, previous, block));
    setDraftItem({ projectId, source: toWorkItemRef(item), block });
  };
  // "Vincular" no aviso: o item citado vira a origem (ou uma referência, se já há origem), sem mexer no texto.
  const linkCited = async ({ url, link }: CitedItem) => {
    const { projectId } = fields;
    if (!link || !projectId || linking) return;
    const run = {};
    linkRun.current = run;
    setLinking(url);
    try {
      const source = sourceOfLink(link, await qc.fetchQuery(projectIntegrationsQuery(projectId)));
      if (!source) throw new Error(t("workItems.foreignLink"));
      const item = await qc.fetchQuery(workItemQuery(projectId, source.provider, link.id));
      const latest = latestFields.current;
      // O diálogo fechou, ou o projeto ou o item mudou enquanto este carregava.
      if (linkRun.current !== run || latest.projectId !== projectId) return;
      const ref = toWorkItemRef(item);
      if (latest.source) {
        dispatch({ type: "patch", patch: { related: [...latest.related, ref].slice(0, MAX_RELATED) } });
        return;
      }
      dispatch({ type: "patch", patch: { source: ref } });
      const block = itemBlock(item);
      if (prompt.includes(block)) setDraftItem({ projectId, source: ref, block });
    } catch (e) {
      if (linkRun.current === run) toast.error(t("workItems.loadError"), { description: e instanceof Error ? e.message : undefined });
    } finally {
      if (linkRun.current === run) {
        linkRun.current = null;
        setLinking(null);
      }
    }
  };
  const removeRelated = (ref: WorkItemRef) => dispatch({ type: "patch", patch: { related: fields.related.filter((x) => x !== ref) } });
  const pickWorkItem = useStableCallback((item: WorkItem | null) => {
    cancelSourceCheck();
    dispatch({ type: "patch", patch: { source: item && toWorkItemRef(item) } });
    if (item) {
      insertWorkItem(item, fields.projectId);
      return;
    }
    // Desvincular tira o texto que veio do item.
    const previous = draftItem?.block ?? null;
    if (previous) setPrompt((current) => replaceWorkItemBlock(current, previous, null));
    setDraftItem(null);
  });
  // "Delegar" na janela Work Items: o projeto do item e o item já escolhido.
  const applyWorkItem = ({ projectId, item }: DelegateWorkItem) => {
    setOptionsOpen(true);
    dispatch({
      type: "patch",
      patch: {
        projectId,
        ...projectDefaultsPatch(projects.find((p) => p.id === projectId), presets, defaults.defaultModels),
        source: toWorkItemRef(item),
      },
    });
    insertWorkItem(item, projectId);
  };
  const estimateQuery = useMemo(
    () => ({ agent: fields.agent, model: fields.model, preset_id: preset?.id ?? null, project: fields.projectId }),
    [fields.agent, fields.model, preset?.id, fields.projectId],
  );

  // O pedido como vai para o daemon; a prévia usa o mesmo.
  const withTools = (spec: TaskSpecInput): TaskSpecInput => ({
    ...spec,
    ...(tools.connections ? { connections: tools.connections } : {}),
    ...(tools.skills ? { skills: tools.skills } : {}),
  });
  const currentSpec = (): TaskSpecInput => withTools(buildSpec(fields, { prompt, cwd, preset, presets, isolated, waitable }));

  const submit = async () => {
    if (!canSubmit) return;
    setError(null);
    setSubmitting(true);
    const files = attachments.pending.map((p) => p.file);
    const upload = async () => (await Promise.all(files.map((file) => api.uploadPendingAttachment(file)))).map((a) => a.name);
    const attach = (names: string[]) => (names.length ? { attachments: names } : {});
    try {
      const parts = await context.resolve();
      const cite = parts.length ? { parts } : {};
      const specs = comparing ? compareSpecs(fields, prompt, cwd, presets, waitable) : [];
      // Cada tarefa fica com os próprios arquivos (o daemon os move para a pasta dela): as da comparação
      // levam cópias, guardadas antes do primeiro envio.
      const names = attachmentsUsed.current ? await upload() : attachments.ready.map((a) => a.name);
      const copies = await Promise.all(specs.map(upload));
      attachmentsUsed.current = true;
      const task = await submitTask.mutateAsync({
        ...currentSpec(),
        ...cite,
        ...(planned && { work_id: planned.id }),
        ...attach(names),
      });
      prefill?.onSubmitted?.(task.id);
      setPrefill(null);
      // A principal já existe: a recusa de outro agent não pode segurar o formulário, ou reenviar criaria outra.
      const sent = await Promise.allSettled(
        specs.map((spec, i) => submitTask.mutateAsync({ ...withTools(spec), ...cite, ...attach(copies[i]) })),
      );
      const others = sent.flatMap((result) => (result.status === "fulfilled" ? [result.value] : []));
      const refused = sent.flatMap((result, i) =>
        result.status === "rejected" ? [{ agent: AGENT_LABEL[specs[i]!.agent], reason: (result.reason as Error).message }] : []);
      clearAttachments();
      context.clear();
      dispatch({ type: "patch", patch: SUBMITTED_PATCH });
      setTools({ connections: null, skills: null });
      setLastProject(project!.id);
      if (!planned) {
        setDraftPrompt("");
        setDraftItem(null);
      }
      setPlanned(null);
      setOpen(false);
      toast.success(t("delegate.submitted"), { description: task.role ?? taskRequest(task).slice(0, 80) });
      if (refused.length > 0) {
        toast.error(t("delegate.compareRefused", { agents: refused.map((r) => r.agent).join(", ") }), {
          description: refused.map((r) => `${r.agent}: ${r.reason}`).join("\n"),
        });
      }
      if (others.length > 0) void navigate({ to: "/compare", search: { ids: [task, ...others].map((x) => x.id).join(",") } });
      else void navigate({ to: "/tasks/$taskId", params: { taskId: task.id }, search: (s) => s });
    } catch (e) {
      setError(e instanceof Error ? e.message : "");
    } finally {
      setSubmitting(false);
    }
  };

  const onOpenChange = (next: boolean, targetId?: string) => {
    setPrefill(null);
    // Os anexos acompanham o rascunho; os de um item planejado saem com ele.
    if (planned) clearAttachments();
    cancelSourceCheck();
    setPlanned(null);
    setError(null);
    if (next) {
      // O rascunho e os anexos ficam, mas o aviso de um arquivo recusado era da abertura anterior.
      attachments.dismissError();
      setIsolate(defaults.delegateIsolated);
      // As conexões e as skills eram do pedido anterior, mesmo que ele não tenha sido enviado.
      setTools({ connections: null, skills: null });
      // O rascunho ainda tem o texto do item: o vínculo e o projeto dele voltam junto.
      const restored = draftItem && draftPrompt.includes(draftItem.block) ? draftItem : null;
      const initialProject = targetId ?? (
        restored?.projectId && projects.some((p) => p.id === restored.projectId)
          ? restored.projectId
          : defaultProject(projects, params.taskId ? current?.origin_dir ?? current?.cwd ?? null : null, lastProject));
      const initial = projects.find((p) => p.id === initialProject);
      const base = { ...fields, ...openFields(defaults, initialProject) };
      const startMode = isDelegateMode(defaults.delegateMode) && !projectOverridesMode(initial) ? defaults.delegateMode : null;
      const start = startMode && modePatch(startMode, base, roles, presets, defaults, initial);
      const own = projectDefaultsPatch(initial, presets, defaults.defaultModels);
      setOptionsOpen(defaults.delegateOptionsOpen || restored !== null);
      dispatch({
        type: "patch",
        patch: {
          ...base,
          ...start,
          ...own,
          // O projeto que só troca o agent fica com o modelo e o esforço do modo se a CLI for a mesma.
          ...(start?.role && own.agent && (own.agent === start.agent ? { model: start.model, effort: start.effort } : { effort: null })),
          ...(restored && restored.projectId === initialProject && { source: restored.source }),
        },
      });
    }
    setOpen(next);
  };
  // "Pedir ao agent" no editor: só o prompt e o projeto; o resto fica nos padrões.
  const applyPrefill = (payload: DelegatePrefill) => {
    setPrefill(payload);
    const { prompt: given, role: givenRole, autonomy } = payload;
    if (givenRole) changeRole(givenRole);
    if (autonomy) dispatch({ type: "patch", patch: { autonomy } });
    // Sem texto (ex.: "Delegar neste projeto"), só escolhe o projeto e mantém o rascunho.
    const text = given || draftPrompt;
    if (given) {
      setDraftPrompt(given);
      setCarried(addParts(NO_PARTS, returnable(payload.parts)));
      clearAttachments();
      // O item era do rascunho trocado: a tarefa nova não sai vinculada a ele.
      setDraftItem(null);
      dispatch({ type: "patch", patch: { source: null, related: [] } });
    }
    setHistoryIndex(-1);
    // O pedido vai no fim, depois do trecho: o cursor espera ali.
    requestAnimationFrame(() => {
      const field = promptRef.current;
      if (!field) return;
      field.focus();
      field.setSelectionRange(text.length, text.length);
      field.scrollTop = field.scrollHeight;
    });
  };
  // Editar e reenviar: o formulário começa com a tarefa de origem.
  const applyTask = (task: Task) => {
    setOptionsOpen(true);
    dispatch({ type: "patch", patch: { ...taskPatch(task, presets, projects), reviewWith: task.review_with ?? null } });
    setDraftPrompt(task.prompt);
    setCarried(addParts(NO_PARTS, returnable(task.parts)));
    clearAttachments();
    setDraftItem(null);
  };

  const applyPlanned = (target: DelegatePlannedWork) => {
    setPlanned(target);
    setCarried(NO_PARTS);
    clearAttachments();
    setPlannedPrompt(target.prompt);
    setHistoryIndex(-1);
    dispatch({
      type: "patch",
      patch: {
        ...openFields(defaults, target.projectId),
        ...projectDefaultsPatch(projects.find((p) => p.id === target.projectId), presets, defaults.defaultModels),
      },
    });
    const chosen = presets.find((p) => p.id === target.preset);
    if (chosen) dispatch({ type: "role", value: chosen.name, presets });
  };

  // Trocar o projeto ou o preset muda as camadas: a escolha avulsa recomeça delas.
  useEffect(() => setTools({ connections: null, skills: null }), [fields.projectId, preset?.id]);

  return {
    open,
    run,
    planned,
    setOpen,
    optionsOpen,
    setOptionsOpen,
    mode,
    modes,
    roles,
    changeMode,
    conflict,
    tools,
    setTools,
    onOpenChange,
    fields,
    set,
    agents,
    projects,
    presets,
    preset,
    selected,
    project,
    cwd,
    prompt,
    setPrompt,
    promptRef,
    history,
    historyIndex,
    setHistoryIndex,
    error,
    waitable,
    duplicate,
    canIsolate,
    hasRepo,
    branch: git?.branch ?? null,
    comparing,
    isolated,
    scheduleInvalid,
    canSubmit,
    submitting,
    checkingSource,
    attachments,
    chips: context.chips,
    clearDraft,
    estimateQuery,
    currentSpec,
    submit,
    changeRole,
    changeProject,
    changeIsolate,
    changeAgent,
    pickWorkItem,
    cited: citedItems(prompt, [...(fields.source ? [fields.source] : []), ...fields.related], draftItem?.block ?? null),
    linkCited,
    linking,
    removeRelated,
    applyPrefill,
    applyTask,
    applyWorkItem,
    applyPlanned,
  };
}

export type DelegateForm = ReturnType<typeof useDelegateForm>;
