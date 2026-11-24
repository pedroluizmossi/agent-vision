import { AGENT_LABEL, isTerminal, type Task } from "../api";
import { basename, duration, relative } from "../format";
import { useNow } from "../hooks";
import { StatusBadge } from "./StatusBadge";

export type Filter = "active" | "all" | "failed";

const FILTERS: { id: Filter; label: string }[] = [
  { id: "active", label: "Ativas" },
  { id: "all", label: "Todas" },
  { id: "failed", label: "Falhas" },
];

export function applyFilter(tasks: Task[], filter: Filter): Task[] {
  switch (filter) {
    case "active":
      return tasks.filter((t) => !isTerminal(t.status));
    case "failed":
      return tasks.filter((t) => t.status === "failed");
    default:
      return tasks;
  }
}

interface Props {
  tasks: Task[];
  filter: Filter;
  onFilter: (f: Filter) => void;
  selected: string | null;
  onSelect: (id: string) => void;
  counts: Record<Filter, number>;
}

export function TaskList({ tasks, filter, onFilter, selected, onSelect, counts }: Props) {
  const now = useNow();
  return (
    <aside className="sidebar">
      <div className="tabs" role="tablist">
        {FILTERS.map((f) => (
          <button
            key={f.id}
            role="tab"
            aria-selected={filter === f.id}
            className={filter === f.id ? "tab active" : "tab"}
            onClick={() => onFilter(f.id)}
          >
            {f.label}
            <span className="count">{counts[f.id]}</span>
          </button>
        ))}
      </div>
      <ul className="task-list">
        {tasks.length === 0 && (
          <li className="empty">
            {filter === "active" ? "Nenhum agent trabalhando agora." : "Nenhuma tarefa."}
          </li>
        )}
        {tasks.map((t) => (
          <li key={t.id}>
            <button
              className={`task-card status-${t.status} ${selected === t.id ? "selected" : ""}`}
              onClick={() => onSelect(t.id)}
            >
              <div className="task-card-head">
                <span className={t.role ? "role" : "role no-role"}>{t.role || "Sem função"}</span>
                <StatusBadge status={t.status} />
              </div>
              <p className="prompt-preview">{t.prompt}</p>
              <div className="task-card-meta">
                <span className={`agent-chip agent-${t.agent}`}>{AGENT_LABEL[t.agent]}</span>
                <span title={t.cwd}>{basename(t.cwd)}</span>
                <span className="spacer" />
                <span>{isTerminal(t.status) ? relative(t.created_at, now) : duration(t, now)}</span>
              </div>
            </button>
          </li>
        ))}
      </ul>
    </aside>
  );
}
