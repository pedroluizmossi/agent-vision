import { useState } from "react";
import { useTranslation } from "react-i18next";
import { ArrowLeft, ArrowRight } from "lucide-react";
import { count } from "@/lib/format";
import { FlowPlayer } from "./FlowPlayer";
import { connections, scenarios } from "./model";
import "./architecture.css";

const lanes = [
  ["App", "clientes"],
  ["REST", "rest"],
  ["MCP", "mcp"],
  ["Manager", "manager"],
  ["SQLite", "sqlite"],
  ["Runner", "runner"],
  ["CLI", "agents"],
  ["Bus", "barramento"],
  ["WS", "ws"],
];

export default function Sequence({ scenario }: { scenario: "task" | "delegation" }) {
  const { t, i18n } = useTranslation();
  const lang = i18n.resolvedLanguage?.startsWith("pt") ? "pt" : "en";
  const [index, setIndex] = useState(0);
  const [playing, setPlaying] = useState(false);
  const flow = scenarios[scenario];
  const edges = flow.steps.map((step) => connections.find((e) => e.id === step.edge)!);
  const actors = lanes.filter((lane) => edges.some((e) => lane.includes(e.from) || lane.includes(e.to)));
  const name = (i: number) => actors[i][0];
  const center = (i: number) => (i + .5) * 100 / actors.length;
  return (
    <section className="av-architecture arch-sequence" aria-label={flow[lang]}>
      <div className="arch-bar"><strong>{flow[lang]}</strong><span>{t("arch.sample")}</span></div>
      <div className="arch-lanes">
        <div className="arch-actors">{actors.map(([key]) => <span key={key}>{key}</span>)}</div>
        {flow.steps.map((step, i) => {
          const edge = edges[i];
          const a = actors.findIndex((lane) => lane.includes(edge.from));
          const b = actors.findIndex((lane) => lane.includes(edge.to));
          const Arrow = a < b ? ArrowRight : ArrowLeft;
          const title = lang === "pt" ? step.title : step.title_en;
          return <button key={i} aria-current={index === i ? "step" : undefined}
            aria-label={title + " · " + name(a) + " → " + name(b)}
            onClick={() => { setPlaying(false); setIndex(i); }}>
            <span className="arch-caption"><b>{count(i + 1)}</b>{title}</span>
            <span className="arch-rails" aria-hidden>
              {actors.map(([key], j) => <i key={key} style={{ left: center(j) + "%" }} />)}
              <span className="arch-arrow" style={{ left: center(Math.min(a, b)) + "%", width: Math.abs(center(a) - center(b)) + "%" }}>
                <Arrow size={16} style={{ [a < b ? "right" : "left"]: -3 }} />
              </span>
            </span>
            <code>{name(a)} → {name(b)}</code>
          </button>;
        })}
      </div>
      <FlowPlayer steps={flow.steps} {...{ index, lang, playing, setPlaying, setIndex }} />
    </section>
  );
}
