import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Pause, Play, RotateCcw, SkipBack, SkipForward } from "lucide-react";
import { count } from "@/lib/format";
import { CodeReference, Payload } from "./Inspector";
import { connections, vertices, type Language, type Step } from "./model";

export function FlowPlayer({ steps, index, lang, playing, setPlaying, setIndex }: {
  steps: Step[]; index: number; lang: Language; playing: boolean;
  setPlaying: (value: boolean) => void; setIndex: (index: number) => void;
}) {
  const { t } = useTranslation();
  const [speed, setSpeed] = useState(1);
  const step = steps[index];
  const edge = connections.find((e) => e.id === step.edge)!;
  const last = index === steps.length - 1;
  function go(i: number) {
    setPlaying(false);
    setIndex(i);
  }
  useEffect(() => {
    if (!playing || last) return;
    const timeout = window.setTimeout(() => {
      if (index + 2 === steps.length) setPlaying(false);
      setIndex(index + 1);
    }, 5500 / speed);
    return () => window.clearTimeout(timeout);
  }, [index, last, playing, speed, steps, setIndex, setPlaying]);
  return (
    <div className="arch-player">
      <div className="arch-row">
        <button aria-label={t("inside.prev")} disabled={!index} onClick={() => go(index - 1)}><SkipBack aria-hidden size={15} /></button>
        <button className="arch-play" aria-label={t(playing ? "inside.pause" : last ? "inside.replay" : "arch.play")}
          onClick={() => { if (last) setIndex(0); setPlaying(!playing); }}>
          {playing ? <Pause aria-hidden size={16} /> : last ? <RotateCcw aria-hidden size={16} /> : <Play aria-hidden size={16} />}
        </button>
        <button aria-label={t("inside.next")} disabled={last} onClick={() => go(index + 1)}><SkipForward aria-hidden size={15} /></button>
        <div className="arch-steps" role="group" aria-label={t("arch.timeline")}>
          {steps.map((s, i) => <button key={i} title={lang === "pt" ? s.title : s.title_en}
            aria-label={lang === "pt" ? s.title : s.title_en} aria-current={i === index ? "step" : undefined}
            data-done={i <= index} onClick={() => go(i)} />)}
        </div>
        <span>{count(index + 1)}/{count(steps.length)}</span>
        <select aria-label={t("arch.speed")} value={speed} onChange={(e) => setSpeed(Number(e.target.value))}>
          {[0.5, 1, 1.5, 2].map((value) => <option key={value} value={value}>{count(value)}×</option>)}
        </select>
      </div>
      <div aria-live="polite" key={index}>
        <h4>{lang === "pt" ? step.title : step.title_en}</h4>
        <p>{step[lang]}</p>
        <div className="flex flex-wrap items-center gap-x-3">
          <code>{step.contract ?? edge.label}</code>
          <CodeReference source={step.source ?? edge.source ?? vertices[edge.from].source} />
        </div>
        <Payload example={step} />
      </div>
    </div>
  );
}
