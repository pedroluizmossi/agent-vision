// O que a visão geral e a janela Atividade mostram dos bots (ADR 0034): os próximos agendamentos e as execuções
// de bot que já estão no cache das tarefas. Só escolhe e ordena; quem calcula a próxima data é o daemon.
import { isSettled, type Schedule, type Task } from "@/api";
import { botIdOf } from "@/lib/bot-origin";
import { nextRunOf } from "@/lib/schedules";

/** Quantos agendamentos os dois lugares mostram. */
export const UPCOMING_SCHEDULES = 3;
/** Quantas execuções terminadas a visão geral mostra abaixo das que rodam. */
export const FINISHED_BOT_RUNS = 3;
/** Quantas execuções rodando a visão geral mostra (o total vem do resumo dos bots). */
export const RUNNING_BOT_RUNS = 5;

/** Os agendamentos ligados com próxima data, do mais próximo ao mais distante. */
export function upcomingSchedules(schedules: readonly Schedule[], limit = UPCOMING_SCHEDULES): Schedule[] {
  return schedules
    .filter((schedule) => nextRunOf(schedule))
    .sort((a, b) => Date.parse(nextRunOf(a)!) - Date.parse(nextRunOf(b)!) || a.name.localeCompare(b.name))
    .slice(0, limit);
}

const finishedAt = (task: Task) => Date.parse(task.finished_at ?? task.started_at ?? task.created_at);
const startedAt = (task: Task) => Date.parse(task.started_at ?? task.created_at);

/**
 * As execuções de bot (tarefas com `bot.id` na `meta`) entre as tarefas carregadas: as que não acabaram, das mais
 * recentes, e as últimas que terminaram.
 */
export function botRuns(
  tasks: readonly Task[],
  { running = RUNNING_BOT_RUNS, finished = FINISHED_BOT_RUNS } = {},
): { running: Task[]; finished: Task[] } {
  const runs = tasks.filter((task) => botIdOf(task));
  return {
    running: runs.filter((task) => !isSettled(task.status)).sort((a, b) => startedAt(b) - startedAt(a)).slice(0, running),
    finished: runs.filter((task) => isSettled(task.status)).sort((a, b) => finishedAt(b) - finishedAt(a)).slice(0, finished),
  };
}
