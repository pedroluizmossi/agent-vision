import { QueryClient } from "@tanstack/react-query";
import { isIdle, type Project, type SearchResult, type Task, type TaskFilter, type TaskSummary } from "@/api";
import { refreshSoon } from "@/lib/task-invalidations";
import { refreshComms } from "@/lib/comms";
import { itemRefs } from "@/lib/work-items";
import { columnOf, matchesBoard } from "@/lib/board";
import { isProjectConversation } from "@/lib/project-conversation";
import { isChatSubtask, isListed, isUserChat } from "@/lib/chats";
import { keys, type TaskPages } from "./cache";
import { cachedTask } from "./tasks";

export function upsertTask(qc: QueryClient, task: Task) {
  // As duas superfícies compartilham a consulta da coordenadora.
  refreshSoon(qc, ["planned-work", "plan", task.id]);
  if (task.parent_id) refreshSoon(qc, ["planned-work", "plan", task.parent_id]);
  const before = qc.getQueryData<Task | null>(keys.task(task.id)) ?? cachedTask(qc, task.id);
  const changed = !before || before.status !== task.status || !!before.chat !== !!task.chat;
  const finished = isIdle(task.status) && (changed || before?.finished_at !== task.finished_at || before?.turns !== task.turns);
  // O daemon decide em qual espaço entra uma tarefa nova. Para uma tarefa já listada,
  // aproveite o evento em todas as páginas sem refazer a paginação inteira.
  if (!before || !!before.chat !== !!task.chat) {
    refreshSoon(qc, ["scoped", "tasks"]);
    refreshSoon(qc, ["scoped", "chats"]);
  }
  if (changed || finished || before?.title !== task.title) {
    refreshSoon(qc, ["scoped", "search"]);
    // A busca global (sem projeto) não tem o prefixo `scoped`.
    refreshSoon(qc, ["search"]);
  }
  qc.setQueriesData<TaskPages>({ queryKey: ["scoped", "tasks"] }, data => {
    if (!data?.pages.some(page => page.tasks.some(t => t.id === task.id))) return data;
    if (task.chat) return withoutTask(data, task.id);
    return { ...data, pages: data.pages.map(page => ({
      ...page, tasks: page.tasks.map(t => t.id === task.id ? task : t),
    })) };
  });
  syncAllTasks(qc, task, !before || !!before.chat !== !!task.chat);
  if (task.chat || before?.chat) {
    qc.setQueriesData<Task[]>({ queryKey: ["scoped", "chats"] }, data =>
      isUserChat(task) ? data?.map(t => t.id === task.id ? task : t) : data?.filter(t => t.id !== task.id));
  }
  const worktreeChanged = before?.worktree?.state !== task.worktree?.state;
  // Só o daemon sabe quais conclusões e reenvios entram no recorte.
  if (changed || finished || !!before?.asking !== !!task.asking || before?.waiting !== task.waiting) {
    void qc.invalidateQueries({ queryKey: keys.dashboard });
  } else {
    qc.setQueryData<TaskSummary[]>(keys.dashboard, (rows) =>
      rows?.some((row) => row.id === task.id) ? rows.map((row) => row.id === task.id ? task : row) : rows);
  }
  // Os chats têm listas próprias; só os do usuário vão às de conversas.
  if (task.chat || before?.chat) {
    const mine = isUserChat(task);
    qc.setQueryData<Task[]>(keys.chats, (old) =>
      old && (mine ? [task, ...old.filter((t) => t.id !== task.id)] : old.filter((t) => t.id !== task.id)),
    );
    syncProjectChats(qc, task, mine, before);
    qc.setQueryData<Task[]>(keys.chatSubtasks, (old) => {
      if (!old) return old;
      if (!isChatSubtask(task)) return old.filter((t) => t.id !== task.id);
      return old.some((t) => t.id === task.id) ? old.map((t) => (t.id === task.id ? task : t)) : [task, ...old];
    });
  }
  qc.setQueryData<TaskPages>(keys.tasks, (old) => {
    if (!old) return old;
    if (task.chat) return withoutTask(old, task.id);
    let found = false;
    const pages = old.pages.map((page) => {
      const i = page.tasks.findIndex((t) => t.id === task.id);
      if (i === -1) return page;
      found = true;
      const tasks = page.tasks.slice();
      tasks[i] = task;
      return { ...page, tasks };
    });
    if (!found && pages[0]) pages[0] = { ...pages[0], tasks: [task, ...pages[0].tasks] };
    return { ...old, pages };
  });
  qc.setQueryData(keys.task(task.id), task);
  // Entregas: mudam com quem as espera e com a subtarefa que as produz.
  void qc.invalidateQueries({ queryKey: keys.deliveries(task.id) });
  // Um turno que abre ou acaba leva avisos, e cancelar a conversa retira as esperas dela.
  if (before?.status !== task.status) void qc.invalidateQueries({ queryKey: keys.watches(task.id) });
  if (task.parent_id) void qc.invalidateQueries({ queryKey: keys.deliveries(task.parent_id) });
  // Subtarefa nova ou que mudou: quem mostra a árvore relê.
  if (task.root_id) {
    void qc.invalidateQueries({ queryKey: keys.tree(task.root_id) });
  }
  // A comunicação vem da árvore de delegação e muda com ela; na raiz, a cada turno que abre ou acaba.
  if (task.root_id || before?.status !== task.status || before?.turns !== task.turns) {
    void refreshComms(qc, [task.id, task.parent_id, task.root_id]);
  }
  // Etiquetas mudaram: a contagem das colunas filtradas por etiqueta e a lista de etiquetas mudam junto.
  const relabeled = !!before && (before.labels ?? []).join("\n") !== (task.labels ?? []).join("\n");
  if (relabeled) void qc.invalidateQueries({ queryKey: keys.labels });
  syncBoard(qc, task, changed || relabeled || before?.finished_at !== task.finished_at);
  if (task.parent_id) {
    for (const [key] of qc.getQueriesData<Task[]>({ queryKey: keys.boardSubtasks })) {
      const fits = inList(task, key.at(-1) === true);
      qc.setQueryData<Task[]>(key, (old) => old && [...(fits ? [task] : []), ...old.filter((t) => t.id !== task.id)]);
    }
  }
  syncSourceTasks(qc, task);
  syncConversations(qc, task);
  if (changed) refreshSoon(qc, keys.counts);
  // O estado da execução muda o que o item planejado aceita (`blocked`).
  if ((before && before.status !== task.status) || worktreeChanged) void qc.invalidateQueries({ queryKey: ["planned-work"] });
  // Um turno que terminou provavelmente mexeu nos arquivos.
  if (finished || worktreeChanged) {
    refreshSoon(qc, ["git"]);
    refreshSoon(qc, keys.worktreeChecks);
  }
  if (finished) rereadComposition(qc, task.id);
  if (finished || worktreeChanged || (isIdle(task.status) && costChanged(before, task))) {
    refreshSoon(qc, ["usage"]);
    refreshSoon(qc, ["usage-history"]);
    refreshSoon(qc, ["costliest-tasks"]);
    refreshSoon(qc, ["usage-context"]);
  } else if (costChanged(before, task)) {
    // O daemon grava o uso a cada turno (`Runner::save_usage`) e publica a tarefa com o custo novo: só
    // então o uso das tarefas (o custo de hoje, a tela Uso) relê, não a cada evento da conversa.
    void qc.invalidateQueries({ queryKey: ["usage"], predicate: (q) => q.queryKey[2] === "tasks" });
  }
}

/** O que a CLI costuma levar para dizer o que ocupa o contexto, com folga para a gravação. */
const COMPOSITION_MS = 700;

/**
 * A composição entra no histórico depois do fim do turno, sem aviso: os turnos da tarefa relêem mais uma vez, se estão abertos. O
 * contexto da própria conversa só relê aqui: uma vez por turno dela, e nunca pelo turno de outra.
 */
function rereadComposition(qc: QueryClient, task: string) {
  setTimeout(() => {
    void qc.invalidateQueries({ queryKey: ["usage-context", "turns", task] });
    void qc.invalidateQueries({ queryKey: keys.conversationContext(task) });
  }, COMPOSITION_MS);
}

/** Se a tarefa entra numa lista que pediu os chats (`WITH_CHATS`) ou só as tarefas comuns. */
const inList = (task: Task, withChats: boolean) => (withChats ? isListed(task) : !task.chat);

/** Cada tabela do cache tem o próprio filtro: quem deixou de caber sai, e só relê a que ganhou uma linha (`entered`). */
function syncAllTasks(qc: QueryClient, task: Task, entered: boolean) {
  for (const [key, data] of qc.getQueriesData<TaskPages>({ queryKey: keys.allTasks })) {
    if (!data) continue;
    const fits = inList(task, (key.at(-1) as TaskFilter).chat === "all");
    if (!data.pages.some((page) => page.tasks.some((t) => t.id === task.id))) {
      if (fits && entered) refreshSoon(qc, key);
    } else {
      qc.setQueryData<TaskPages>(key, fits
        ? { ...data, pages: data.pages.map((page) => ({ ...page, tasks: page.tasks.map((t) => (t.id === task.id ? task : t)) })) }
        : withoutTask(data, task.id));
    }
  }
}

/** O custo da tarefa mudou em relação ao cache; sem a anterior no cache, vale ter algum custo. */
function costChanged(before: Task | null | undefined, task: Task): boolean {
  if (!before) return task.cost_usd != null || task.api_equivalent_usd != null;
  return before.cost_usd !== task.cost_usd || before.api_equivalent_usd !== task.api_equivalent_usd;
}

/**
 * Troca a tarefa nas listas por item (de origem ou citado) e a tira das de cujos itens ela saiu (desvinculada ou levada
 * a outro); se ela é nova num item listado, a lista relê.
 */
function syncSourceTasks(qc: QueryClient, task: Task) {
  for (const [key, tasks] of qc.getQueriesData<Task[]>({ queryKey: ["source-tasks"] })) {
    const [, , provider, ids] = key as ReturnType<typeof keys.sourceTasks>;
    const fits = itemRefs(task).some((ref) => ref.provider === provider && ids.includes(ref.id));
    if (tasks?.some((t) => t.id === task.id)) {
      qc.setQueryData<Task[]>(key, fits ? tasks.map((t) => (t.id === task.id ? task : t)) : tasks.filter((t) => t.id !== task.id));
    } else if (fits) {
      void qc.invalidateQueries({ queryKey: key, exact: true });
    }
  }
}

/**
 * Troca a conversa nas listas dos projetos, ou a tira de lá se perdeu a marca; uma conversa que a lista não tem
 * (nova, ou de outro projeto) faz a lista reler.
 */
function syncConversations(qc: QueryClient, task: Task) {
  const marked = isProjectConversation(task);
  for (const [key, tasks] of qc.getQueriesData<Task[]>({ queryKey: ["project-conversations"] })) {
    if (tasks?.some((t) => t.id === task.id)) {
      qc.setQueryData<Task[]>(key, marked ? tasks.map((t) => (t.id === task.id ? task : t)) : tasks.filter((t) => t.id !== task.id));
    } else if (marked) void qc.invalidateQueries({ queryKey: key, exact: true });
  }
}

/**
 * As conversas de cada projeto: a que já está numa lista é trocada ou sai dela; uma conversa nova faz a lista
 * ser relida, porque só o daemon sabe de qual projeto ela é (projetos aninhados ficam de fora do de cima).
 * Uma conversa já conhecida, na mesma pasta, que não está na lista é de outro projeto: reler a cada evento dela não
 * mudaria nada.
 */
function syncProjectChats(qc: QueryClient, task: Task, mine: boolean, before: Task | null | undefined) {
  const placed = !!before && isUserChat(before) && before.cwd === task.cwd && before.origin_dir === task.origin_dir;
  for (const [key, tasks] of qc.getQueriesData<Task[]>({ queryKey: ["project-chats"] })) {
    if (tasks?.some((t) => t.id === task.id)) {
      qc.setQueryData<Task[]>(key, mine ? tasks.map((t) => (t.id === task.id ? task : t)) : tasks.filter((t) => t.id !== task.id));
    } else if (mine && !placed) void qc.invalidateQueries({ queryKey: key, exact: true });
  }
}

export function removeTask(qc: QueryClient, id: string) {
  qc.setQueriesData<TaskPages>({ queryKey: ["scoped", "tasks"] }, data => data && withoutTask(data, id));
  qc.setQueriesData<TaskPages>({ queryKey: keys.allTasks }, (data) => data && withoutTask(data, id));
  qc.setQueriesData<Task[]>({ queryKey: ["scoped", "chats"] }, data => data?.filter(t => t.id !== id));
  qc.setQueriesData<SearchResult[]>({ queryKey: ["scoped", "search"] }, data => data?.filter(hit => hit.task.id !== id));
  qc.setQueriesData<SearchResult[]>({ queryKey: ["search"] }, data => data?.filter(hit => hit.task.id !== id));
  void qc.invalidateQueries({ queryKey: keys.dashboard });
  qc.setQueryData<TaskPages>(keys.tasks, (old) =>
    old && {
      ...old,
      pages: old.pages.map((page) => ({ ...page, tasks: page.tasks.filter((t) => t.id !== id) })),
    },
  );
  qc.setQueryData(keys.task(id), null);
  qc.setQueryData<Task[]>(keys.chats, (old) => old?.filter((t) => t.id !== id));
  qc.setQueriesData<Task[]>({ queryKey: keys.boardSubtasks }, (old) => old?.filter((t) => t.id !== id));
  qc.setQueryData<Task[]>(keys.chatSubtasks, (old) => old?.filter((t) => t.id !== id));
  for (const [key, data] of qc.getQueriesData<Task[]>({ queryKey: ["source-tasks"] })) {
    if (data?.some((t) => t.id === id)) qc.setQueryData(key, data.filter((t) => t.id !== id));
  }
  for (const [key, data] of qc.getQueriesData<Task[]>({ queryKey: ["project-conversations"] })) {
    if (data?.some((t) => t.id === id)) qc.setQueryData(key, data.filter((t) => t.id !== id));
  }
  for (const [key, data] of qc.getQueriesData<Task[]>({ queryKey: ["project-chats"] })) {
    if (data?.some((t) => t.id === id)) qc.setQueryData(key, data.filter((t) => t.id !== id));
  }
  for (const [key, data] of qc.getQueriesData<TaskPages>({ queryKey: ["board"] })) {
    if (data) qc.setQueryData(key, withoutTask(data, id));
  }
  refreshSoon(qc, ["board-counts"]);
  qc.removeQueries({ queryKey: keys.activity(id) });
  qc.removeQueries({ queryKey: keys.events(id) });
  qc.removeQueries({ queryKey: keys.review(id) });
  void qc.invalidateQueries({ queryKey: ["tree"] });
  refreshSoon(qc, keys.counts);
}

function withoutTask(data: TaskPages, id: string): TaskPages {
  return { ...data, pages: data.pages.map((page) => ({ ...page, tasks: page.tasks.filter((t) => t.id !== id) })) };
}

/**
 * Leva a tarefa atualizada às colunas do quadro em cache: troca no lugar se ela continua na
 * mesma coluna, tira de onde não cabe mais e recarrega a coluna em que ela deve aparecer.
 */
function syncBoard(qc: QueryClient, task: Task, moved: boolean) {
  const projects = qc.getQueryData<Project[]>(keys.projects) ?? [];
  const target = columnOf(task);
  for (const query of qc.getQueryCache().findAll({ queryKey: ["board"] })) {
    const data = query.state.data as TaskPages | undefined;
    if (!data) continue;
    const [, filter, column] = query.queryKey as ReturnType<typeof keys.board>;
    if (filter.project?.startsWith("workspace:") || filter.project === "unassigned") {
      refreshSoon(qc, query.queryKey);
      continue;
    }
    const fits = column === target && matchesBoard(task, filter, projects);
    const has = data.pages.some((page) => page.tasks.some((t) => t.id === task.id));
    if (has && fits) {
      qc.setQueryData<TaskPages>(query.queryKey, {
        ...data,
        pages: data.pages.map((page) => ({ ...page, tasks: page.tasks.map((t) => (t.id === task.id ? task : t)) })),
      });
    } else if (has) {
      qc.setQueryData(query.queryKey, withoutTask(data, task.id));
    } else if (fits) {
      void qc.invalidateQueries({ queryKey: query.queryKey, exact: true });
    }
  }
  if (moved) refreshSoon(qc, ["board-counts"]);
}

// A resposta de criar uma tarefa pode chegar depois de o WebSocket já ter trazido estados mais novos dela.
export function addTask(qc: QueryClient, task: Task) {
  // Chats não ficam na lista paginada: o estado mais novo deles está em `keys.task` ou na lista de conversas.
  const known = qc.getQueryData<Task | null>(keys.task(task.id))
    ?? cachedTask(qc, task.id)
    ?? qc.getQueryData<Task[]>(keys.chats)?.find((t) => t.id === task.id);
  if (!known) upsertTask(qc, task);
}
