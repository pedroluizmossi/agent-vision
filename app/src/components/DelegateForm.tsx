import { useEffect, useRef, useState, type FormEvent } from "react";
import { api, type AgentInfo, type AgentKind, type Autonomy, type Task } from "../api";
import { usePersistentState } from "../hooks";

const ROLE_SUGGESTIONS = [
  "implementador",
  "revisor",
  "testador",
  "documentador",
  "pesquisador",
  "arquiteto",
];

const AUTONOMY: { id: Autonomy; label: string; hint: string }[] = [
  { id: "read_only", label: "Somente leitura", hint: "Analisa e planeja, sem alterar arquivos." },
  { id: "edit", label: "Pode editar", hint: "Edita arquivos dentro do diretório de trabalho." },
  { id: "full", label: "Total", hint: "Sem sandbox nem aprovações. Use com cuidado." },
];

interface Props {
  agents: AgentInfo[];
  onClose: () => void;
  onCreated: (t: Task) => void;
}

export function DelegateForm({ agents, onClose, onCreated }: Props) {
  const [agent, setAgent] = usePersistentState<AgentKind>("av.agent", "claude_code");
  const [cwd, setCwd] = usePersistentState("av.cwd", "~");
  const [autonomy, setAutonomy] = usePersistentState<Autonomy>("av.autonomy", "edit");
  const [role, setRole] = useState("");
  const [model, setModel] = useState("");
  const [prompt, setPrompt] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [sending, setSending] = useState(false);
  const promptRef = useRef<HTMLTextAreaElement>(null);

  useEffect(() => promptRef.current?.focus(), []);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const submit = async (e?: FormEvent) => {
    e?.preventDefault();
    if (!prompt.trim() || sending) return;
    setSending(true);
    setError(null);
    try {
      const task = await api.submit({
        agent,
        prompt,
        cwd,
        role: role.trim() || null,
        model: model.trim() || null,
        autonomy,
      });
      onCreated(task);
    } catch (err) {
      setError((err as Error).message);
      setSending(false);
    }
  };

  return (
    <div className="overlay" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <form className="dialog" onSubmit={submit} aria-label="Delegar tarefa">
        <header>
          <h2>Delegar tarefa</h2>
          <button type="button" className="icon-btn" onClick={onClose} aria-label="Fechar">
            ✕
          </button>
        </header>

        <fieldset>
          <legend>Agent</legend>
          <div className="agent-options">
            {agents.map((a) => (
              <label
                key={a.kind}
                className={`agent-option ${agent === a.kind ? "checked" : ""} ${a.available ? "" : "disabled"}`}
              >
                <input
                  type="radio"
                  name="agent"
                  value={a.kind}
                  checked={agent === a.kind}
                  disabled={!a.available}
                  onChange={() => setAgent(a.kind)}
                />
                <strong>{a.label}</strong>
                <small>{a.available ? a.binary : "não instalado"}</small>
              </label>
            ))}
          </div>
        </fieldset>

        <div className="row">
          <label className="field">
            <span>Função</span>
            <input
              list="roles"
              value={role}
              onChange={(e) => setRole(e.target.value)}
              placeholder="ex.: revisor"
            />
            <datalist id="roles">
              {ROLE_SUGGESTIONS.map((r) => (
                <option key={r} value={r} />
              ))}
            </datalist>
          </label>
          <label className="field">
            <span>Modelo (opcional)</span>
            <input
              value={model}
              onChange={(e) => setModel(e.target.value)}
              placeholder={agent === "claude_code" ? "ex.: sonnet, opus" : "ex.: gpt-5"}
            />
          </label>
        </div>

        <label className="field">
          <span>Diretório de trabalho</span>
          <input value={cwd} onChange={(e) => setCwd(e.target.value)} spellCheck={false} />
        </label>

        <fieldset>
          <legend>Autonomia</legend>
          <div className="segmented">
            {AUTONOMY.map((a) => (
              <label key={a.id} className={autonomy === a.id ? "checked" : ""}>
                <input
                  type="radio"
                  name="autonomy"
                  checked={autonomy === a.id}
                  onChange={() => setAutonomy(a.id)}
                />
                {a.label}
              </label>
            ))}
          </div>
          <small className={`hint ${autonomy === "full" ? "warn" : ""}`}>
            {AUTONOMY.find((a) => a.id === autonomy)?.hint}
          </small>
        </fieldset>

        <label className="field">
          <span>Instruções</span>
          <textarea
            ref={promptRef}
            rows={6}
            value={prompt}
            onChange={(e) => setPrompt(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) void submit();
            }}
            placeholder="O que esse agent deve fazer?"
          />
        </label>

        {error && <div className="alert">{error}</div>}

        <footer>
          <small className="hint">Ctrl+Enter para enviar</small>
          <button type="button" className="btn" onClick={onClose}>
            Cancelar
          </button>
          <button type="submit" className="btn primary" disabled={!prompt.trim() || sending}>
            {sending ? "Delegando…" : "Delegar"}
          </button>
        </footer>
      </form>
    </div>
  );
}
