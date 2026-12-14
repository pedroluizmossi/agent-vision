import { Children, isValidElement, useEffect, useState, type ReactElement, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { ArrowLeft, ArrowRight, Database, MessagesSquare, Network, Pause, Play, Radio, RotateCcw, Server, Terminal } from "lucide-react";
import { count } from "@/lib/format";
import "./message-flow.css";

export const stations = {
  Chat: { icon: MessagesSquare, color: "text-running", source: "app/src/components/ChatScreen.tsx", link: "HTTP" },
  Daemon: { icon: Server, color: "text-preparing", source: "POST /api/tasks", link: "submit" },
  Manager: { icon: Network, color: "text-waiting", source: "crates/core/src/manager/mod.rs", link: "start_turn" },
  Runner: { icon: Terminal, color: "text-preparing", source: "crates/core/src/manager/runner.rs", link: "Store" },
  SQLite: { icon: Database, color: "text-completed", source: "crates/core/src/store.rs", link: "EventKind" },
  WebSocket: { icon: Radio, color: "text-running", source: "GET /api/ws", link: "cache" },
} as const;

const control = "inline-flex items-center justify-center gap-2 rounded-lg border border-line bg-surface p-2 hover:bg-muted disabled:opacity-40";

type StepProps = { name: keyof typeof stations; label: string; title: string; children: ReactNode };

export function Step({ children }: StepProps) {
  return <div className="text-muted-fg my-2 text-sm leading-relaxed">{children}</div>;
}

export function MessageFlow({ title, children }: { title: string; children: ReactNode }) {
  const steps = Children.toArray(children).filter((node): node is ReactElement<StepProps> =>
    isValidElement(node) && node.type === Step
  );
  const { t } = useTranslation();
  const [index, setIndex] = useState(0);
  const [playing, setPlaying] = useState(false);
  const last = index === steps.length - 1;
  const current = steps[index];

  function select(i: number) {
    setPlaying(false);
    setIndex(i);
  }
  useEffect(() => {
    if (!playing) return;
    const timer = window.setTimeout(() => {
      if (index + 1 === steps.length - 1) setPlaying(false);
      setIndex(index + 1);
    }, 5500);
    return () => window.clearTimeout(timer);
  }, [index, playing]);

  return (
    <div className="border-line bg-surface my-4 overflow-hidden rounded-lg border shadow-sm">
      <div className="av-journey bg-bg">
        <div className="flex flex-wrap items-center justify-between gap-2 px-5 pt-4">
          <h3 className="text-sm font-medium">{title}</h3>
          <span className="text-muted-fg bg-muted rounded-pill px-2.5 py-1 text-xs">{t("inside.simulation")}</span>
        </div>
        <div className="av-circuit">
          {steps.map(({ props: { name, label } }, i) => {
            const { icon: Icon, color, link } = stations[name];
            return (
              <div key={name} className="av-station" data-current={i === index} data-playing={playing}>
                <button type="button" aria-pressed={i === index} onClick={() => select(i)}
                  className="bg-surface border-line flex w-full flex-col items-center justify-center gap-1 rounded-xl border py-3 shadow-sm hover:border-running">
                  <span className={color}><Icon aria-hidden className="mb-1 size-5" /></span>
                  <strong className="text-sm font-semibold">{name}</strong>
                  <span className="text-muted-fg text-xs">{label}</span>
                </button>
                <span aria-hidden className="av-wire"><span>{link}</span></span>
              </div>
            );
          })}
        </div>
      </div>
      <section className="border-line grid gap-4 border-t p-4 sm:grid-cols-[1fr_auto]">
        <div aria-live="polite" aria-atomic="true" className="min-w-0">
          <h3 className="font-semibold">
            <span className="text-running me-3 font-mono text-sm">{count(index + 1)}/{count(steps.length)}</span>
            {current.props.title}
          </h3>
          {current}
          <code className="text-muted-fg break-all text-xs">{stations[current.props.name].source}</code>
        </div>
        <div className="flex flex-col items-center gap-2">
          <div className="flex gap-2">
            <button className={control} disabled={!index} aria-label={t("inside.prev")} onClick={() => select(index - 1)}>
              <ArrowLeft aria-hidden className="size-4" />
            </button>
            <button className="bg-primary text-primary-fg inline-flex min-w-28 items-center justify-center gap-2 rounded-lg px-3 py-2 text-sm font-medium"
              onClick={() => { if (last) setIndex(0); setPlaying(!playing); }}>
              {playing ? <Pause aria-hidden size={15} /> : last ? <RotateCcw aria-hidden size={15} /> : <Play aria-hidden size={15} />}
              {t(playing ? "inside.pause" : last ? "inside.replay" : "inside.play")}
            </button>
            <button className={control} disabled={last} aria-label={t("inside.next")} onClick={() => select(index + 1)}>
              <ArrowRight aria-hidden className="size-4" />
            </button>
          </div>
          <p className="text-muted-fg text-xs">{t("inside.hint")}</p>
        </div>
      </section>
    </div>
  );
}
