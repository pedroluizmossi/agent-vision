import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { AGENT_LABEL, api, isTerminal, type Task, type TaskEvent } from "../api";
import { cost, duration, shortId } from "../format";
import { useNow, usePersistentState } from "../hooks";
import { EventLine } from "./EventLine";
import { StatusBadge } from "./StatusBadge";

const AUTONOMY_LABEL = { read_only: "Somente leitura", edit: "Pode editar", full: "Total" };
const TECHNICAL: TaskEvent["type"][] = ["stderr", "raw", "session_started"];

interface Props {
  task: Task;
  events: TaskEvent[];
  onRetried: (t: Task) => void;
  onSelect: (id: string) => void;
}

export function TaskDetail({ task, events, onRetried, onSelect }: Props) {
  const now = useNow();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [technical, setTechnical] = usePersistentState("av.showTechnical", false);
  const timeline = useRef<HTMLDivElement>(null);
  const stickToBottom = useRef(true);

  useEffect(() => setError(null), [task.id]);

  const visible = technical ? events : events.filter((e) => !TECHNICAL.includes(e.type));

  // Acompanha o fim da timeline enquanto o usuário não rolar para cima.
  useLayoutEffect(() => {
    const el = timeline.current;
    if (el && stickToBottom.current) el.scrollTop = el.scrollHeight;
  }, [visible.length, task.id]);

  const act = async (fn: () => Promise<unknown>) => {
    setBusy(true);
    setError(null);
    try {
      await fn();
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="detail">
      <header className="detail-head">
        <div>
          <div className="detail-title">
            <h2 className={task.role ? "" : "no-role"}>{task.role || "Sem função"}</h2>
            <StatusBadge status={task.status} />
          </div>
          <div className="detail-sub">
            <span className={`agent-chip agent-${task.agent}`}>{AGENT_LABEL[task.agent]}</span>
            <code>{shortId(task.id)}</code>
            {task.retry_of && (
              <button className="link" onClick={() => onSelect(task.retry_of!)}>
                reenvio de {shortId(task.retry_of)}
              </button>
            )}
          </div>
        </div>
        <div className="actions">
          {!isTerminal(task.status) ? (
            <button
              className="btn danger"
              disabled={busy}
              onClick={() => act(() => api.cancel(task.id))}
            >
              Cancelar
            </button>
          ) : (
            <button
              className="btn"
              disabled={busy}
              onClick={() => act(async () => onRetried(await api.retry(task.id)))}
            >
              Reenviar
            </button>
          )}
        </div>
      </header>

      {error && <div className="alert">{error}</div>}

      <dl className="meta">
        <div>
          <dt>Diretório</dt>
          <dd title={task.cwd}>{task.cwd}</dd>
        </div>
        <div>
          <dt>Autonomia</dt>
          <dd>{AUTONOMY_LABEL[task.autonomy]}</dd>
        </div>
        <div>
          <dt>Modelo</dt>
          <dd>{task.model || "padrão"}</dd>
        </div>
        <div>
          <dt>Duração</dt>
          <dd>{duration(task, now)}</dd>
        </div>
        {task.cost_usd != null && (
          <div>
            <dt>Custo</dt>
            <dd>{cost(task.cost_usd)}</dd>
          </div>
        )}
      </dl>

      <details className="prompt-box" open={events.length < 3}>
        <summary>Instruções delegadas</summary>
        <p>{task.prompt}</p>
      </details>

      {isTerminal(task.status) && task.summary && (
        <div className={`summary status-${task.status}`}>
          <h3>{task.status === "completed" ? "Resultado" : "Motivo"}</h3>
          <p>{task.summary}</p>
        </div>
      )}

      <div className="timeline-head">
        <h3>Atividade</h3>
        <label className="toggle">
          <input
            type="checkbox"
            checked={technical}
            onChange={(e) => setTechnical(e.target.checked)}
          />
          detalhes técnicos
        </label>
      </div>
      <div
        className="timeline"
        ref={timeline}
        onScroll={(e) => {
          const el = e.currentTarget;
          stickToBottom.current = el.scrollHeight - el.scrollTop - el.clientHeight < 40;
        }}
      >
        {visible.map((e) => (
          <EventLine key={e.seq} event={e} />
        ))}
        {task.status === "running" && <div className="ev ev-typing">trabalhando…</div>}
      </div>
    </section>
  );
}
