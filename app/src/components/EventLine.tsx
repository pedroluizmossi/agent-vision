import { useState } from "react";
import { STATUS_LABEL, type TaskEvent } from "../api";
import { cost, timeOfDay, toolSummary } from "../format";

const PREVIEW_LINES = 6;

export function EventLine({ event }: { event: TaskEvent }) {
  const time = <time className="ev-time">{timeOfDay(event.ts)}</time>;

  switch (event.type) {
    case "status":
      return (
        <div className={`ev ev-status ev-status-${event.status}`}>
          {time}
          <span>● {STATUS_LABEL[event.status]}</span>
        </div>
      );
    case "session_started":
      return (
        <div className="ev ev-muted">
          {time}
          <span>
            sessão <code>{event.session_id}</code>
            {event.model && <> · {event.model}</>}
          </span>
        </div>
      );
    case "message":
      return (
        <div className="ev ev-message">
          {time}
          <div className="ev-text">{event.text}</div>
        </div>
      );
    case "thinking":
      return (
        <div className="ev ev-thinking">
          {time}
          <Collapsible text={event.text} label="raciocínio" />
        </div>
      );
    case "tool_call":
      return (
        <div className="ev ev-tool">
          {time}
          <div>
            <span className="tool-name">{event.name}</span>
            <code className="tool-input">{toolSummary(event.input)}</code>
          </div>
        </div>
      );
    case "tool_result":
      return (
        <div className={`ev ev-result-out ${event.is_error ? "is-error" : ""}`}>
          {time}
          <Collapsible text={event.output} mono />
        </div>
      );
    case "result":
      return (
        <div className={`ev ev-final ${event.is_error ? "is-error" : ""}`}>
          {time}
          <div>
            <strong>{event.is_error ? "✘ Falhou" : "✔ Resultado"}</strong>
            {event.cost_usd != null && <span className="ev-cost">{cost(event.cost_usd)}</span>}
          </div>
        </div>
      );
    case "stderr":
      return (
        <div className="ev ev-stderr">
          {time}
          <code>{event.line}</code>
        </div>
      );
    case "raw":
      return (
        <div className="ev ev-muted">
          {time}
          <code>{event.line}</code>
        </div>
      );
    case "error":
      return (
        <div className="ev ev-error">
          {time}
          <span>{event.message}</span>
        </div>
      );
  }
}

function Collapsible({ text, label, mono }: { text: string; label?: string; mono?: boolean }) {
  const lines = text.split("\n");
  const long = lines.length > PREVIEW_LINES;
  const [open, setOpen] = useState(false);
  if (!text) return <span className="ev-muted">(sem saída)</span>;
  const shown = open || !long ? text : lines.slice(0, PREVIEW_LINES).join("\n");
  const Tag = mono ? "pre" : "div";
  return (
    <div className="collapsible">
      {label && <span className="ev-label">{label}</span>}
      <Tag className={mono ? "ev-pre" : "ev-text"}>{shown}</Tag>
      {long && (
        <button className="link" onClick={() => setOpen(!open)}>
          {open ? "recolher" : `mostrar mais ${lines.length - PREVIEW_LINES} linhas`}
        </button>
      )}
    </div>
  );
}
