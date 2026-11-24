import { useEffect, useMemo, useState } from "react";
import { DAEMON_ADDR, type Task } from "./api";
import { DelegateForm } from "./components/DelegateForm";
import { TaskDetail } from "./components/TaskDetail";
import { applyFilter, TaskList, type Filter } from "./components/TaskList";
import { useOrchestrator, usePersistentState, useTaskEvents } from "./hooks";

export function App() {
  const orch = useOrchestrator();
  const [filter, setFilter] = usePersistentState<Filter>("av.filter", "all");
  const [selected, setSelected] = useState<string | null>(null);
  const [delegating, setDelegating] = useState(false);
  const events = useTaskEvents(selected, orch.subscribe);

  const counts = useMemo(
    () => ({
      active: applyFilter(orch.tasks, "active").length,
      all: orch.tasks.length,
      failed: applyFilter(orch.tasks, "failed").length,
    }),
    [orch.tasks],
  );
  const running = orch.tasks.filter((t) => t.status === "running").length;
  const visible = applyFilter(orch.tasks, filter);
  const task = selected ? orch.byId.get(selected) : undefined;

  // Seleciona a tarefa mais recente ao abrir.
  useEffect(() => {
    if (!selected && orch.tasks.length) setSelected(orch.tasks[0].id);
  }, [selected, orch.tasks]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const typing = (e.target as HTMLElement).closest("input, textarea");
      if (e.key === "n" && !typing && !delegating) {
        e.preventDefault();
        setDelegating(true);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [delegating]);

  const focus = (t: Task) => {
    orch.upsert(t);
    setSelected(t.id);
  };

  return (
    <div className="app">
      <header className="topbar">
        <div className="brand">
          <span className="logo" aria-hidden>
            ◉
          </span>
          agent-vision
        </div>
        <div className="stats">
          <Stat label="rodando" value={running} tone="running" />
          <Stat label="concluídas" value={orch.tasks.filter((t) => t.status === "completed").length} tone="completed" />
          <Stat label="falhas" value={counts.failed} tone="failed" />
        </div>
        <span className="spacer" />
        <span className={`conn conn-${orch.connection}`} title={`daemon em ${DAEMON_ADDR}`}>
          {orch.connection === "online"
            ? "conectado"
            : orch.connection === "connecting"
              ? "conectando…"
              : "daemon offline"}
        </span>
        <button
          className="btn primary"
          onClick={() => setDelegating(true)}
          disabled={orch.connection !== "online"}
          title="Atalho: N"
        >
          + Delegar tarefa
        </button>
      </header>

      {orch.connection === "offline" && (
        <div className="banner">
          Não foi possível conectar ao daemon em <code>{DAEMON_ADDR}</code>. Rode{" "}
          <code>av daemon</code> ou abra pelo app desktop. Tentando novamente…
        </div>
      )}

      <main className="layout">
        <TaskList
          tasks={visible}
          filter={filter}
          onFilter={setFilter}
          selected={selected}
          onSelect={setSelected}
          counts={counts}
        />
        {task ? (
          <TaskDetail task={task} events={events} onRetried={focus} onSelect={setSelected} />
        ) : (
          <section className="detail empty-state">
            <h2>Nenhuma tarefa selecionada</h2>
            <p>Delegue uma tarefa para um agent e acompanhe tudo por aqui.</p>
            <button
              className="btn primary"
              onClick={() => setDelegating(true)}
              disabled={orch.connection !== "online"}
            >
              + Delegar tarefa
            </button>
          </section>
        )}
      </main>

      {delegating && (
        <DelegateForm
          agents={orch.agents}
          onClose={() => setDelegating(false)}
          onCreated={(t) => {
            setDelegating(false);
            focus(t);
          }}
        />
      )}
    </div>
  );
}

function Stat({ label, value, tone }: { label: string; value: number; tone: string }) {
  return (
    <span className={`stat stat-${tone}`}>
      <strong>{value}</strong> {label}
    </span>
  );
}
