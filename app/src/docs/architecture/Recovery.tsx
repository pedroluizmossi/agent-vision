import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Database, Monitor, Radio, RotateCcw } from "lucide-react";
import { count } from "@/lib/format";
import { CodeReference } from "./Inspector";
import "./architecture.css";

// Uma conversa fictícia. Nenhuma chamada sai deste exemplo.
const sequence = [41, 42, 43, 44, 45, 46, 47, 48];

export default function Recovery() {
  const { t } = useTranslation();
  const [cursor, setCursor] = useState(43);
  const [phase, setPhase] = useState<"gap" | "delta" | "full">("gap");
  const recovered = phase !== "gap";
  const last = sequence[sequence.length - 1];
  const request = "GET /api/tasks/demo/events";
  return (
    <section className="av-architecture arch-recovery" aria-label={t("arch.recovery")}>
      <div className="arch-bar">
        <strong>{t("arch.recovery")}</strong>
        <button className="arch-link" onClick={() => { setPhase("gap"); setCursor(43); }}>
          <RotateCcw size={14} aria-hidden />{t("arch.reset")}
        </button>
      </div>
      <div className="arch-lab-body">
        <label>{t("arch.cursor")} <b>{count(cursor)}</b>
          <input type="range" min={41} max={47} value={cursor}
            onChange={(e) => { setCursor(Number(e.target.value)); setPhase("gap"); }} />
        </label>
        {([[Database, "SQLite"], [Monitor, "Query"]] as const).map(([Icon, label], row) =>
          <div className="arch-strip" key={row}>
            <strong><Icon aria-hidden size={16} />{label}</strong>
            {sequence.map((seq) => {
              const missing = row === 1 && seq > cursor;
              return <span key={seq} data-state={missing ? recovered ? "added" : "missing" : "stored"}>
                {missing && !recovered ? "–" : count(seq)}
              </span>;
            })}
          </div>)}
        <div className="arch-packet"><Radio size={15} aria-hidden />
          <code>watching · seq {last}</code> → <code>{request}?after={cursor}</code>
          {phase === "full" && <><span>→</span><code>{request}</code></>}
        </div>
        <div className="arch-options">
          {(["delta", "full"] as const).map((action) => <button key={action}
            aria-pressed={phase === action} onClick={() => setPhase(action)}>{t("arch." + action)}</button>)}
        </div>
        <p aria-live="polite">{t("arch.sync." + phase, { first: cursor + 1, last })}</p>
        <CodeReference source="app/src/lib/daemon/realtime.ts" />
      </div>
    </section>
  );
}
