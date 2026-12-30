import { useState } from "react";
import { useTranslation } from "react-i18next";
import { ChevronRight, Compass, Radio } from "lucide-react";
import { useBusReceipts, useHealth } from "@/lib/daemon";
import { bytes, count, elapsed, timeOfDay } from "@/lib/format";
import { FlowCanvas } from "./FlowCanvas";
import { Inspector } from "./Inspector";
import { graph, vertices, views } from "./model";
import { LiveMetrics } from "../LiveMetrics";
import { PlainButton } from "@/components/PlainButton";

type Mode = "explore" | "live";
const modes = { explore: Compass, live: Radio };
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
  const live = mode === "live";
  const view = trail[trail.length - 1];
  const { positions, edges } = graph(view);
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
            return <PlainButton key={m} aria-pressed={mode === m} onClick={() => setMode(m)}>
              <Icon aria-hidden size={15} />{t(`arch.${m}`)}
            </PlainButton>;
          })}
        </div>
        <select aria-label={t("arch.inspect")} value={selected} onChange={(e) => setSelected(e.target.value)}>
          <option value="">{t("arch.inspect")}</option>
          <optgroup label={t("arch.map")}>
            {Array.from(positions.keys(), (id) => <option key={id} value={id}>{vertices[id].label}</option>)}
          </optgroup>
          <optgroup label={t("arch.connection")}>
            {edges.map((e) => <option key={e.id} value={e.id}>{vertices[e.from].label} → {vertices[e.to].label}</option>)}
          </optgroup>
        </select>
      </div>
      <div className="arch-nav">
        <nav aria-label={t("arch.view")}>
          {trail.map((id, i) => <PlainButton key={id} aria-current={i === trail.length - 1 ? "page" : undefined}
            onClick={() => enter(id)}>{i > 0 && <ChevronRight aria-hidden size={13} />}{views[id][lang]}</PlainButton>)}
        </nav>
        <div className="arch-key">
          {["client", "daemon", "core", "execution", "data"].map((key) =>
            <span data-layer={key} key={key}>{t(`arch.${key}`)}</span>)}
        </div>
      </div>
      {live && <p className="arch-note">{t("arch.scope")}</p>}
      <FlowCanvas key={view} selection={selected} pick={setSelected} {...{ view, expanded, metrics }} toggle={() => setExpanded(!expanded)} />
      {live && <Traffic health={health} />}
      <Inspector id={selected} pick={setSelected} {...{ lang, edges, enter, view }} />
    </section>
  );
}
