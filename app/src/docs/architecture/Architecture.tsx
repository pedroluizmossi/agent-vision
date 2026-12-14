import { useState } from "react";
import { useTranslation } from "react-i18next";
import { ChevronRight, Compass, Play, Radio } from "lucide-react";
import { useBusReceipts, useHealth } from "@/lib/daemon";
import { bytes, count, elapsed, timeOfDay } from "@/lib/format";
import { FlowCanvas } from "./FlowCanvas";
import { Inspector } from "./Inspector";
import { FlowPlayer } from "./FlowPlayer";
import { flows, graph, vertices, views } from "./model";
import { LiveMetrics } from "../LiveMetrics";

type Mode = "explore" | "simulate" | "live";
const modes = { explore: Compass, simulate: Play, live: Radio };
const start: Record<string, string> = { system: "manager", app: "telas", daemon: "rest", core: "manager" };

function Traffic({ health }: { health: ReturnType<typeof useHealth> }) {
  const { t } = useTranslation();
  const events = useBusReceipts() ?? [];
  const data = health.isError ? undefined : health.data;
  return (
    <div className="arch-live">
      <LiveMetrics health={health} />
      {data?.ok && <div className="arch-stats">
        {[
          ["uptime", data.uptime_secs === undefined ? "—" : elapsed(data.uptime_secs * 1000)],
          ["queued", data.tasks ? count(data.tasks.queued) : "—"],
          ["processes", data.tasks ? count(data.tasks.processes) : "—"],
          ["terminals", data.terminals == null ? "—" : count(data.terminals)],
          ["services", data.services == null ? "—" : count(data.services)],
        ].map(([id, value]) => <div key={id}>{t(`arch.${id}`)}<strong>{value}</strong></div>)}
      </div>}
      <h4>{t("arch.traffic")}</h4>
      {!events.length && <p>{t("arch.empty")}</p>}
      {events.map((event, i) => <div className="arch-receipt" key={i}>
        <time dateTime={event.at}>{timeOfDay(event.at)}</time><code>{event.kind}</code>
      </div>)}
    </div>
  );
}

export default function Architecture() {
  const { t, i18n } = useTranslation();
  const lang = i18n.resolvedLanguage?.startsWith("pt") ? "pt" : "en";
  const [mode, setMode] = useState<Mode>("explore");
  const [trail, setTrail] = useState(["system"]);
  const [selected, setSelected] = useState("manager");
  const [expanded, setExpanded] = useState(false);
  const [scenario, setScenario] = useState(0);
  const [index, setIndex] = useState(0);
  const [playing, setPlaying] = useState(false);
  const live = mode === "live";
  const sim = mode === "simulate";
  const { steps } = flows[scenario];
  const view = sim ? "system" : trail[trail.length - 1];
  const { positions, edges } = graph(view);
  const selection = sim ? steps[index].edge : selected;
  const health = useHealth(live);
  const data = live && !health.isError ? health.data : undefined;
  const metrics: Record<string, string> = {};
  if (data?.ok) {
    metrics.rest = metrics.daemon = `v${data.version}`;
    if (data.tasks) {
      metrics.manager = `${count(data.tasks.queued)} · ${t("arch.queued")}`;
      metrics.runner = `${count(data.tasks.running)} · ${t("arch.live")}`;
      metrics.agents = `${count(data.tasks.processes)} · ${t("arch.processes")}`;
    }
    if (data.db_bytes != null) metrics.sqlite = bytes(data.db_bytes);
    if (data.subscribers != null) metrics.barramento = `${count(data.subscribers)} · ${t("inside.subscribers")}`;
    if (data.terminals != null) metrics.pty = `${count(data.terminals)} · ${t("arch.terminals")}`;
  }

  function enter(next: string) {
    const current = trail.indexOf(next);
    setTrail(current === -1 ? [...trail, next] : trail.slice(0, current + 1));
    setSelected(start[next]);
  }
  function pick(id: string) {
    if (sim) {
      setPlaying(false);
      setMode("explore");
      setTrail(["system"]);
    }
    setSelected(id);
  }
  return (
    <section className="av-architecture" aria-label={t("arch.map")} data-expanded={expanded}
      onKeyDownCapture={(e) => {
        if (expanded && e.key === "Escape") {
          e.preventDefault();
          e.stopPropagation();
          setExpanded(false);
        }
      }}>
      <div className="arch-bar">
        <div className="arch-modes">
          {(Object.keys(modes) as Mode[]).map((m) => {
            const Icon = modes[m];
            return <button key={m} aria-pressed={mode === m} onClick={() => { setMode(m); setPlaying(false); }}>
              <Icon aria-hidden size={15} />{t(`arch.${m}`)}
            </button>;
          })}
        </div>
        {sim ? <select aria-label={t("arch.scenario")} value={scenario} onChange={(e) => {
          setScenario(Number(e.target.value));
          setPlaying(false);
          setIndex(0);
        }}>
          {flows.map((flow, i) => <option key={i} value={i}>{flow[lang]}</option>)}
        </select> : <select aria-label={t("arch.inspect")} value={selected} onChange={(e) => pick(e.target.value)}>
          <option value="">{t("arch.inspect")}</option>
          <optgroup label={t("arch.map")}>
            {Array.from(positions.keys(), (id) => <option key={id} value={id}>{vertices[id].label}</option>)}
          </optgroup>
          <optgroup label={t("arch.connection")}>
            {edges.map((e) => <option key={e.id} value={e.id}>{vertices[e.from].label} → {vertices[e.to].label}</option>)}
          </optgroup>
        </select>}
      </div>
      {!sim && <div className="arch-nav">
        <nav aria-label={t("arch.view")}>
          {trail.map((id, i) => <button key={id} aria-current={i === trail.length - 1 ? "page" : undefined}
            onClick={() => enter(id)}>{i > 0 && <ChevronRight aria-hidden size={13} />}{views[id][lang]}</button>)}
        </nav>
        <div className="arch-key">
          {["client", "daemon", "core", "execution", "data"].map((key) =>
            <span data-layer={key} key={key}>{t(`arch.${key}`)}</span>)}
        </div>
      </div>}
      {sim && <p className="arch-note">{t("arch.sample")}</p>}
      {live && <p className="arch-note">{t("arch.scope")}</p>}
      <FlowCanvas key={view} {...{ view, selection, pick, sim, playing, expanded, metrics }} toggle={() => setExpanded(!expanded)} />
      {sim ? <FlowPlayer {...{ steps, index, lang, playing, setPlaying, setIndex }} /> : <>
        {live && <Traffic health={health} />}
        <Inspector id={selected} {...{ lang, edges, pick, enter, view }} />
      </>}
    </section>
  );
}
