import { Children, isValidElement, type ReactElement, type ReactNode } from "react";
import { Tabs, TabsList, TabsPanel, TabsTab } from "@ui-sdk/react/tabs";
import { CircleCheck, Info, Lightbulb, OctagonAlert, TriangleAlert } from "lucide-react";
import { useTranslation } from "react-i18next";
import { CopyButton } from "@/components/CopyButton";
import { Disclosure } from "@/components/Disclosure";
import { useHighlightedCode } from "@/hooks/use-highlighted-code";

const tones = {
  tip: [Lightbulb, "text-preparing"],
  info: [Info, "text-running"],
  warning: [TriangleAlert, "text-waiting"],
  danger: [OctagonAlert, "text-failed"],
  success: [CircleCheck, "text-completed"],
} as const;

type Content = { children: ReactNode };
type Labelled = Content & { label: string };

export function Callout({ tone, label, children }: Labelled & { tone: keyof typeof tones }) {
  const [Icon, color] = tones[tone];
  return (
    <aside aria-label={label} className={`my-4 rounded-lg border-s-3 bg-current/5 px-4 py-3 text-sm ${color}`}>
      <strong className="mb-1 flex items-center gap-2"><Icon aria-hidden className="size-4" />{label}</strong>
      <div className="text-fg leading-relaxed">{children}</div>
    </aside>
  );
}

export function Steps({ children }: Content) {
  return <ol className="av-steps my-4 space-y-3 text-sm leading-relaxed">{children}</ol>;
}

export function Step({ children }: Content) {
  return <li className="relative min-h-6 ps-9">{children}</li>;
}

export function Example({ children }: Labelled) {
  return <>{children}</>;
}

export function Examples({ label, children }: Labelled) {
  const items = Children.toArray(children).filter((item): item is ReactElement<Labelled> =>
    isValidElement(item) && item.type === Example);
  return (
    <Tabs defaultValue={items[0]?.props.label} className="my-4 min-w-0">
      <TabsList aria-label={label} className="max-w-full overflow-x-auto">
        {items.map(({ props }) => <TabsTab key={props.label} value={props.label}>{props.label}</TabsTab>)}
      </TabsList>
      {items.map((item) => <TabsPanel key={item.props.label} value={item.props.label} className="pt-3 text-sm">
        {item}
      </TabsPanel>)}
    </Tabs>
  );
}

export function Snippet({ label, language = "text", value }: { label: string; language?: string; value: string }) {
  const { t } = useTranslation();
  const lines = useHighlightedCode(value, language);
  return (
    <figure className="border-line overflow-hidden rounded-lg border">
      <figcaption className="bg-muted text-muted-fg flex items-center justify-between gap-2 py-1.5 ps-4 pe-2 text-xs">
        {label}
        <CopyButton text={value} label={t("content.copyLabel", { label })} />
      </figcaption>
      <pre className="overflow-auto p-4 font-mono text-sm leading-relaxed whitespace-pre-wrap wrap-anywhere">
        <code>{lines.map((line, i) => <span key={i} className="block min-h-lh">{line}</span>)}</code>
      </pre>
    </figure>
  );
}

export function Expand({ label, children }: Labelled) {
  return (
    <Disclosure className="border-line my-4 rounded-lg border px-3 py-2 text-sm" summary={label}>
      <div className="text-muted-fg pt-2 leading-relaxed">{children}</div>
    </Disclosure>
  );
}
