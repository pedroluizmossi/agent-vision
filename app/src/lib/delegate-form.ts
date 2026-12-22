// Regras puras do formulário do Delegar: os campos, o que cada escolha preenche e o pedido que
// vai para o daemon. O estado mora em `useDelegateForm` (`components/delegate/use-delegate-form.ts`).
import { isSettled, type AgentKind, type Autonomy, type Preset, type Project, type Task, type TaskSpecInput, type TaskTemplate, type TemplateInput, type WorkItemRef } from "@/api";
import { projectOf } from "@/lib/projects";
import { DEFAULT_COORDINATOR, type UserSettings } from "@/lib/user-settings";

/** Agendar: horário local (`datetime-local`) e se repete todo dia. */
export type Schedule = { at: string; daily: boolean };

/** Padrões das preferências que o formulário usa. */
export type DelegateDefaults = Pick<UserSettings, "agent" | "autonomy" | "taskTimeout" | "defaultModels" | "claudeAccount">;

/** Os campos do formulário que não ficam guardados no navegador (o rascunho fica). */
export interface DelegateFields {
  agent: AgentKind;
  projectId: string | null;
  autonomy: Autonomy;
  /** Nome de um preset ou uma função livre; é o nome que diz se há preset. */
  role: string;
  /** Com preset, a worktree segue o que ele pede sem mexer na preferência guardada. */
  presetIsolate: boolean | null;
  /** `null` = padrão do agent. O Combobox guarda o id e mostra o nome amigável. */
  model: string | null;
  effort: string | null;
  /** Conta do Claude Code; `null` = a do daemon. Começa pela preferência `claudeAccount` e fica entre envios. */
  account: string | null;
  /** Issue ou work item de onde a tarefa sai; vale só para o projeto em que foi escolhido. */
  source: WorkItemRef | null;
  /** Itens de referência, além do de origem. */
  related: WorkItemRef[];
  /** Tarefa ativa do mesmo projeto que precisa terminar antes; `null` começa agora. */
  after: string | null;
  /** Comparar agents: o mesmo pedido também vai para estas CLIs, cada uma na sua worktree. */
  alsoTo: AgentKind[];
  /** Reenvios automáticos se falhar (0 = não). */
  autoRetry: number;
  /** Tempo máximo em minutos (0 = sem limite). */
  timeout: number;
  /** Preset que revisa o diff ao concluir (só com worktree). */
  reviewWith: string | null;
  /** Critérios de aceite, um por linha. */
  criteria: string;
  schedule: Schedule | null;
}

export type DelegateAction =
  | { type: "patch"; patch: Partial<DelegateFields> }
  /** Trocar a função; um preset com esse nome preenche agent, modelo, esforço e autonomia. */
  | { type: "role"; value: string; presets: Preset[] }
  /** Trocar o agent volta o modelo ao padrão dele e limpa o esforço. */
  | { type: "agent"; agent: AgentKind; defaultModels: DelegateDefaults["defaultModels"] }
  /** Marca ou desmarca um agent para comparar. */
  | { type: "compare"; agent: AgentKind; on: boolean };

export function delegateReducer(state: DelegateFields, action: DelegateAction): DelegateFields {
  switch (action.type) {
    case "patch":
      return { ...state, ...action.patch };
    case "role": {
      const current = findPreset(action.presets, state.role);
      const next = findPreset(action.presets, action.value);
      if (next?.id === current?.id) return { ...state, role: action.value };
      return { ...state, role: action.value, ...presetPatch(next) };
    }
    case "agent":
      if (action.agent === state.agent) return state;
      return { ...state, agent: action.agent, model: action.defaultModels[action.agent] ?? null, effort: null };
    case "compare":
      return {
        ...state,
        alsoTo: action.on ? [...state.alsoTo, action.agent] : state.alsoTo.filter((k) => k !== action.agent),
      };
  }
}

/** Antes de abrir o diálogo pela primeira vez. */
export function initialFields(defaults: DelegateDefaults): DelegateFields {
  return {
    agent: defaults.agent,
    projectId: null,
    autonomy: defaults.autonomy,
    role: "",
    presetIsolate: null,
    model: null,
    effort: null,
    account: defaults.claudeAccount || null,
    source: null,
    related: [],
    after: null,
    alsoTo: [],
    autoRetry: 0,
    timeout: Number(defaults.taskTimeout),
    reviewWith: null,
    criteria: "",
    schedule: null,
  };
}

/** Ao abrir: tudo volta aos padrões, menos a conta. Os padrões do projeto vêm por cima (`projectDefaultsPatch`). */
export function openFields(defaults: DelegateDefaults, projectId: string | null): Omit<DelegateFields, "account"> {
  return {
    agent: defaults.agent,
    projectId,
    autonomy: defaults.autonomy,
    timeout: Number(defaults.taskTimeout),
    model: defaults.defaultModels[defaults.agent] ?? null,
    effort: null,
    source: null,
    related: [],
    role: "",
    presetIsolate: null,
    after: null,
    schedule: null,
    alsoTo: [],
    autoRetry: 0,
    reviewWith: null,
    criteria: "",
  };
}

/** O que volta ao padrão depois de enviar (o rascunho também some, mas fica fora daqui). */
export const SUBMITTED_PATCH: Partial<DelegateFields> = {
  alsoTo: [],
  source: null,
  related: [],
  role: "",
  presetIsolate: null,
  model: null,
  effort: null,
  after: null,
  schedule: null,
};

export function findPreset(presets: Preset[], role: string): Preset | undefined {
  return presets.find((p) => p.name.toLowerCase() === role.trim().toLowerCase());
}

/** O preset de "Executar feature": um id ou `DEFAULT_COORDINATOR` (o padrão marcado como `tech_lead`). */
export function coordinatorPreset(presets: Preset[], choice: string): Preset | undefined {
  return presets.find((p) => (choice === DEFAULT_COORDINATOR ? p.builtin === "tech_lead" : p.id === choice));
}

/** Escolher um preset preenche o formulário; ainda dá para ajustar antes de enviar. */
export function presetPatch(preset: Preset | undefined): Partial<DelegateFields> {
  return preset
    ? { agent: preset.agent, model: preset.model, effort: preset.effort, autonomy: preset.autonomy, presetIsolate: preset.isolated }
    : { presetIsolate: null };
}

/** Padrões do projeto (agent, preset, autonomia, worktree) por cima das preferências. */
export function projectDefaultsPatch(
  project: Project | undefined,
  presets: Preset[],
  defaultModels: DelegateDefaults["defaultModels"],
): Partial<DelegateFields> {
  const own = project?.defaults;
  if (!own) return {};
  const patch: Partial<DelegateFields> = {};
  const ownPreset = presets.find((p) => p.id === own.preset_id);
  if (ownPreset) {
    patch.role = ownPreset.name;
    patch.agent = ownPreset.agent;
    patch.model = ownPreset.model;
    patch.effort = ownPreset.effort;
    patch.autonomy = ownPreset.autonomy;
    patch.presetIsolate = ownPreset.isolated;
  }
  if (own.agent) {
    patch.agent = own.agent;
    if (!ownPreset) patch.model = defaultModels[own.agent] ?? null;
    // O modelo e o esforço do preset são de outra CLI.
    else if (ownPreset.agent !== own.agent) Object.assign(patch, { model: defaultModels[own.agent] ?? null, effort: null });
  }
  if (own.autonomy) patch.autonomy = own.autonomy;
  if (own.isolated != null) patch.presetIsolate = own.isolated;
  return patch;
}

/** Desfaz os valores automáticos da pasta anterior sem limpar o que o usuário personalizou. */
export function switchProjectPatch(
  fields: DelegateFields, previous: Project | undefined, next: Project | undefined, presets: Preset[], defaults: DelegateDefaults,
): Partial<DelegateFields> {
  const old = projectDefaultsPatch(previous, presets, defaults.defaultModels);
  const reset: Partial<DelegateFields> = {};
  const base = openFields(defaults, next?.id ?? null);
  // Uma função livre só altera o texto. Um preset escolhido explicitamente traz seus próprios padrões.
  const selectedPreset = fields.role !== old.role && findPreset(presets, fields.role);
  if (!selectedPreset) {
    if (old.role && fields.role === old.role) reset.role = base.role;
    if (old.agent === fields.agent && old.model === fields.model && (old.effort ?? null) === fields.effort) {
      reset.agent = base.agent;
      reset.model = base.model;
      reset.effort = base.effort;
    }
    if (old.autonomy === fields.autonomy) reset.autonomy = base.autonomy;
    if (old.presetIsolate === fields.presetIsolate) reset.presetIsolate = null;
  }
  return { ...reset, ...projectDefaultsPatch(next, presets, defaults.defaultModels) };
}

/** Usar um modelo: o prompt vai à parte (é o rascunho guardado). */
export function templatePatch(template: TaskTemplate, presets: Preset[], projects: Project[]): Partial<DelegateFields> {
  const templatePreset = presets.find((p) => p.id === template.preset_id);
  return {
    role: templatePreset?.name ?? template.role ?? "",
    agent: template.agent,
    model: template.model,
    effort: template.effort,
    autonomy: template.autonomy,
    presetIsolate: template.isolated,
    ...(template.project_id && projects.some((p) => p.id === template.project_id) ? { projectId: template.project_id } : {}),
  };
}

/** Editar e reenviar: o formulário começa com a tarefa de origem (o prompt vai à parte). */
export function taskPatch(task: Task, presets: Preset[], projects: Project[]): Partial<DelegateFields> {
  const taskPreset = presets.find((p) => p.id === task.preset_id);
  const origin = projectOf(task.origin_dir ?? task.cwd, projects);
  return {
    role: taskPreset?.name ?? task.role ?? "",
    agent: task.agent,
    model: task.model ?? null,
    effort: task.effort ?? null,
    account: task.account ?? null,
    autonomy: task.autonomy,
    presetIsolate: task.isolated ?? false,
    source: task.source ?? null,
    related: task.related ?? [],
    ...(origin ? { projectId: origin.id } : {}),
  };
}

export const isTask = (value: unknown): value is Task =>
  typeof value === "object" && value !== null && "prompt" in value && "agent" in value && "cwd" in value;

/** Próxima hora cheia, no formato do `datetime-local`. */
export function defaultScheduleTime(now = Date.now()): string {
  const d = new Date(now + 60 * 60_000);
  d.setMinutes(0, 0, 0);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

export function scheduleDate(schedule: Schedule | null): Date | null {
  return schedule && schedule.at ? new Date(schedule.at) : null;
}

/** Sem horário, horário inválido ou mais de um minuto no passado. */
export function isScheduleInvalid(schedule: Schedule | null, now = Date.now()): boolean {
  const at = scheduleDate(schedule);
  return schedule != null && (!at || Number.isNaN(at.getTime()) || at.getTime() < now - 60_000);
}

export function parseCriteria(text: string): string[] {
  return text.split("\n").map((c) => c.trim()).filter(Boolean);
}

/** O projeto da tarefa aberta, senão o último usado, senão o primeiro. */
export function defaultProject(projects: Project[], taskCwd: string | null, last: string | null): string | null {
  return (
    projectOf(taskCwd, projects)?.id ??
    projects.find((p) => p.id === last)?.id ??
    projects[0]?.id ??
    null
  );
}

/** Tarefas principais ativas do projeto, que a nova pode esperar terminar. */
export function waitableTasks(tasks: Task[], project: Project | undefined, projects: Project[]): Task[] {
  return project
    ? tasks.filter((task) => !task.parent_id && !isSettled(task.status) && projectOf(task.origin_dir ?? task.cwd, projects)?.id === project.id)
    : [];
}

/** Os agents marcados para comparar, sem o principal. */
export const compareTargets = (fields: Pick<DelegateFields, "agent" | "alsoTo">): AgentKind[] =>
  fields.alsoTo.filter((kind) => kind !== fields.agent);

/** O que o pedido usa além dos campos. */
export interface SpecContext {
  prompt: string;
  cwd: string;
  preset: Preset | undefined;
  presets: Preset[];
  isolated: boolean;
  waitable: Task[];
}

/** O pedido como vai para o daemon; a prévia usa o mesmo. */
export function buildSpec(fields: DelegateFields, { prompt, cwd, preset, presets, isolated, waitable }: SpecContext): TaskSpecInput {
  const { agent, role, model, effort, autonomy, source, after, schedule, autoRetry, timeout, reviewWith, account } = fields;
  const scheduledAt = scheduleDate(schedule);
  const criteriaList = parseCriteria(fields.criteria);
  return {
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
    ...(fields.related.length > 0 ? { related: fields.related } : {}),
    // Só vai quando há espera: sem ela o pedido fica igual ao de antes.
    ...(after && waitable.some((w) => w.id === after) ? { after } : {}),
    ...(schedule && scheduledAt ? { start_at: scheduledAt.toISOString(), repeat_daily: schedule.daily } : {}),
    ...(autoRetry > 0 ? { auto_retry: autoRetry } : {}),
    ...(timeout > 0 ? { timeout_secs: timeout * 60 } : {}),
    ...(criteriaList.length > 0 ? { criteria: criteriaList } : {}),
    ...(isolated && reviewWith && presets.some((p) => p.id === reviewWith) ? { review_with: reviewWith } : {}),
    ...(agent === "claude_code" && account ? { account } : {}),
  };
}

/** Os outros agents recebem o mesmo pedido, sem o modelo e o esforço (são de outra CLI). */
export function compareSpecs(fields: DelegateFields, prompt: string, cwd: string, presets: Preset[] = []): TaskSpecInput[] {
  const reviewer = presets.find((p) => p.id === fields.reviewWith);
  return compareTargets(fields).map((kind) => ({
    agent: kind,
    prompt,
    cwd,
    role: fields.role.trim() || null,
    autonomy: fields.autonomy,
    isolated: true,
    source: fields.source,
    ...(fields.related.length > 0 ? { related: fields.related } : {}),
    ...(reviewer && { review_with: reviewer.id }),
  }));
}

/** Salvar como modelo: o formulário atual com o nome dado. */
export function templateInput(
  name: string,
  fields: DelegateFields,
  { prompt, projectId, preset, isolated }: { prompt: string; projectId: string | null; preset: Preset | undefined; isolated: boolean },
): TemplateInput {
  return {
    name: name.trim(),
    agent: fields.agent,
    prompt,
    project_id: projectId,
    preset_id: preset?.id ?? null,
    role: preset ? null : fields.role.trim() || null,
    model: fields.model?.trim() || null,
    effort: fields.effort,
    autonomy: fields.autonomy,
    isolated,
  };
}
