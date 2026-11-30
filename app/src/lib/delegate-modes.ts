// Modos do Delegar: um atalho que preenche campos. O modo mostrado sai sempre dos
// campos (`deriveMode`); nada dele vai para a API.
import { isTerminal, type Preset, type Project, type Task } from "@/api";
import { compareTargets, coordinatorPreset, findPreset, type DelegateDefaults, type DelegateFields } from "@/lib/delegate-form";
import { DEFAULT_COORDINATOR } from "@/lib/user-settings";

export const DELEGATE_MODES = ["direct", "review", "coordinated"] as const;
export type DelegateMode = (typeof DELEGATE_MODES)[number];

export const isDelegateMode = (value: unknown): value is DelegateMode => DELEGATE_MODES.some((mode) => mode === value);

export interface ModePresets {
  reviewer: Preset | undefined;
  coordinator: Preset | undefined;
}

export const modePresets = (presets: Preset[], coordinatorChoice: string): ModePresets => ({
  reviewer: presets.find((p) => p.builtin === "reviewer"),
  // Com a preferência em "Escolher no diálogo", o modo usa o coordenador padrão.
  coordinator: coordinatorPreset(presets, coordinatorChoice || DEFAULT_COORDINATOR),
});

/** Por que um modo não pode ser escolhido (sufixo da chave de texto); `null` = pode. */
export function modeUnavailable(mode: DelegateMode, { reviewer, coordinator }: ModePresets, canIsolate: boolean): string | null {
  if (mode === "review") return !canIsolate ? "noRepo" : reviewer ? null : "noReviewer";
  if (mode === "coordinated") return coordinator ? null : "noCoordinator";
  return null;
}

/** Os modos que cabem no pedido: um item planejado só oferece os que combinam com ele. */
export function offeredModes(planned: { coordinates?: boolean; integrates?: boolean } | null): readonly DelegateMode[] {
  if (!planned) return DELEGATE_MODES;
  if (planned.coordinates) return ["coordinated"];
  // Sem worktree não há o que integrar.
  return planned.integrates ? ["review"] : ["direct", "review"];
}

/** O que o modo preenche. Fora de um preset, o agent, o modelo e a autonomia escolhidos ficam. */
export function modePatch(
  mode: DelegateMode,
  fields: DelegateFields,
  { reviewer, coordinator }: ModePresets,
  presets: Preset[],
  defaults: DelegateDefaults,
  project: Project | undefined,
): Partial<DelegateFields> {
  if (mode === "coordinated") {
    if (!coordinator) return {};
    return {
      role: coordinator.name,
      agent: coordinator.agent,
      model: coordinator.model,
      effort: coordinator.effort,
      autonomy: coordinator.autonomy === "full" ? "edit" : coordinator.autonomy,
      presetIsolate: coordinator.isolated,
      reviewWith: null,
      alsoTo: [],
    };
  }
  if (mode === "review" && !reviewer) return {};
  const own = project?.defaults;
  const agent = own?.agent ?? defaults.agent;
  const autonomy = own?.autonomy ?? defaults.autonomy;
  return {
    ...(findPreset(presets, fields.role) && {
      agent,
      model: defaults.defaultModels[agent] ?? null,
      effort: null,
      // Autonomia total só por escolha de quem envia, nunca por trocar de modo.
      autonomy: autonomy === "full" ? "edit" : autonomy,
    }),
    role: "",
    presetIsolate: mode === "review",
    reviewWith: mode === "review" ? reviewer!.id : null,
    // Revisar combina com comparar: cada cópia roda na própria worktree e é revisada.
    ...(mode === "direct" && { alsoTo: [] }),
  };
}

/** O modo padrão só vale onde o projeto não define preset nem worktree. */
export const projectOverridesMode = (project: Project | undefined): boolean =>
  project?.defaults?.preset_id != null || project?.defaults?.isolated != null;

/** O modo que os campos descrevem; `null` = personalizado. */
export function deriveMode(
  fields: DelegateFields,
  { reviewer, coordinator }: ModePresets,
  { isolated, canIsolate, preset }: { isolated: boolean; canIsolate: boolean; preset: Preset | undefined },
): DelegateMode | null {
  // Sem worktree a revisão não vai no pedido.
  const reviewWith = isolated ? fields.reviewWith : null;
  if (preset) {
    // As cópias da comparação não levam o preset, então não há coordenação nelas.
    if (compareTargets(fields).length > 0) return null;
    return preset.id === coordinator?.id && !reviewWith && isolated === (preset.isolated && canIsolate) ? "coordinated" : null;
  }
  if (fields.role.trim()) return null;
  if (!isolated) return "direct";
  return reviewer && reviewWith === reviewer.id ? "review" : null;
}

const folder = (path: string) => `${path.replace(/\/+$/, "")}/`;

/** A mesma pasta, ou uma dentro da outra (como no `av run`). */
const overlaps = (a: string, b: string) => folder(a).startsWith(folder(b)) || folder(b).startsWith(folder(a));

/** A tarefa ativa que escreve direto na pasta (ou numa dentro da outra) em que a nova vai escrever. */
export function folderConflict(
  tasks: Task[],
  { cwd, fields, isolated }: { cwd: string; fields: DelegateFields; isolated: boolean },
  now = Date.now(),
): Task | null {
  if (!cwd || isolated || fields.autonomy === "read_only" || fields.schedule) return null;
  return tasks.find((task) =>
    !isTerminal(task.status) && task.autonomy !== "read_only" && !task.isolated && !task.worktree &&
    task.id !== fields.after && overlaps(task.cwd, cwd) &&
    (task.started_at != null || !task.start_at || Date.parse(task.start_at) <= now)) ?? null;
}
