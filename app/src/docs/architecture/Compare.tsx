import { Sample, type SampleProps } from "../blocks";
import { Children, isValidElement, useState, type ReactElement, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { ArrowRight, Database, GitBranch, Monitor, Radio, Server, Terminal, Workflow } from "lucide-react";
import { CodeReference } from "./Inspector";
import { PlainButton } from "@/components/PlainButton";
import "./architecture.css";

const icons = { app: Monitor, daemon: Server, store: Database, bus: Radio, git: GitBranch, cli: Terminal, core: Workflow };
export default function Compare({ title, columns, symbols, children }: {
  title: string; columns: [string, string, string]; symbols: Array<keyof typeof icons>; children: ReactNode;
}) {
  const { t } = useTranslation();
  const [index, setIndex] = useState(0);
  const samples = Children.toArray(children).filter((node): node is ReactElement<SampleProps> =>
    isValidElement(node) && node.type === Sample);
  const current = samples[index];
  return (
    <section className="av-architecture arch-compare" aria-label={title}>
      <div className="arch-bar"><strong>{title}</strong><span>{t("arch.exampleLabel")}</span></div>
      <div className="arch-lab-body">
        <div className="arch-options">
          {samples.map(({ props }, i) => <PlainButton key={props.label} aria-pressed={index === i}
            onClick={() => setIndex(i)}>{props.label}</PlainButton>)}
        </div>
        <div aria-live="polite">
          <div className="arch-cells">
            {columns.map((column, i) => {
              const Icon = icons[symbols[i]];
              return <div key={column}>
                <span><Icon aria-hidden size={16} />{column}</span>
                <code>{current.props.values[i]}</code>
                {i < 2 && <ArrowRight size={16} aria-hidden />}
              </div>;
            })}
          </div>
          {current}
          <CodeReference source={current.props.source} />
        </div>
      </div>
    </section>
  );
}
