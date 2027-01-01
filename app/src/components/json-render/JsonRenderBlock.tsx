// Painel que o agent monta na resposta: um bloco `spec` com o layout em JSON, desenhado só com os componentes do
// catálogo. O conteúdo é texto de um agent: nada de URL, script ou comando, HTML só isolado (`Preview`), e toda mensagem
// exige um clique.
import { Component, createContext, useContext, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { defineRegistry, JSONUIProvider, Renderer, useBoundProp } from "@json-render/react";
import type { CustomRendererProps } from "streamdown";
import { CheckIcon, CopyIcon, SparklesIcon, WrenchIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { Input } from "@ui-sdk/react/input";
import { Progress, ProgressIndicator, ProgressTrack } from "@ui-sdk/react/progress";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { Slider, SliderControl, SliderIndicator, SliderThumb, SliderTrack } from "@ui-sdk/react/slider";
import { Tabs, TabsList, TabsTab } from "@ui-sdk/react/tabs";
import { Textarea } from "@ui-sdk/react/textarea";
import { toast } from "@ui-sdk/react/toast";
import { AgentImageTask, TaskImage } from "@/components/AgentImage";
import { StatusBadge } from "@/components/StatusBadge";
import { useSendMessage, useTask } from "@/lib/daemon";
import { isInside, PanelPlace, RefusedPanels } from "@/lib/agent-panel";
import { conversationRoute } from "@/lib/chats";
import { cx } from "@/lib/cx";
import { copyText } from "@/components/menus/ActionMenu";
import { count, shortId } from "@/lib/format";
import { catalog } from "./catalog";
import { ChartHover, LineChart } from "./LineChart";
import { Preview } from "./Preview";
import { dropDraft, PanelLocked, panelId, readable, restore, usePanelStore } from "./answer";
import { bordersItself, check, compile, withRoles, type buttonRole } from "./spec";
import { PlainButton } from "@/components/PlainButton";
import { Disclosure } from "@/components/Disclosure";

const tones = {
  neutral: "text-muted-fg", info: "text-running", success: "text-completed", warning: "text-cancelled", danger: "text-failed",
};
/** O painel ainda está chegando: dá para preencher, mas não para enviar. */
const Arriving = createContext(false);
const columns = { 1: "", 2: "@md:grid-cols-2", 3: "@md:grid-cols-3", 4: "@md:grid-cols-2 @2xl:grid-cols-4" } as Record<number, string>;

function LiveTask({ id }: { id: string }) {
  const { t } = useTranslation();
  const { data, isPending } = useTask(id);
  if (!data && isPending) return <div role="status" aria-label={t("agentPanel.taskLoading", { id: shortId(id) })} className="av-shimmer bg-muted h-10 rounded-md" />;
  if (!data) return <p className="text-muted-fg text-sm">{t("agentPanel.taskMissing", { id: shortId(id) })}</p>;
  return (
    <a href={`#${conversationRoute(data).replace("$taskId", data.id)}`} className="border-line hover:bg-muted flex items-center gap-3 rounded-md border px-3 py-2 text-sm">
      <span className="min-w-0 flex-1 truncate">{data.title || data.prompt}</span>
      <StatusBadge status={data.status} />
    </a>
  );
}

/** Copia a tabela com tabulações, que uma planilha cola já separada em células. */
function CopyTable({ columns, rows }: { columns: string[]; rows: (string | number)[][] }) {
  const { t } = useTranslation();
  const cell = (value: string | number) => String(value).replace(/\s+/g, " ").trim();
  return (
    <Button aria-label={t("agentPanel.copyTable")} title={t("agentPanel.copyTable")}
      className="bg-surface absolute top-1 right-1 z-10 h-6 px-1.5 opacity-0 group-hover/table:opacity-100 focus-visible:opacity-100"
      onClick={() => void copyText([columns, ...rows].map((row) => row.map(cell).join("\t")).join("\n"))}>
      <CopyIcon aria-hidden className="size-3" />
    </Button>
  );
}

function Picture({ path, alt, caption }: { path: string; alt: string; caption?: string | null }) {
  const task = useContext(AgentImageTask);
  const place = useContext(PanelPlace);
  if (!task || !isInside(path)) return <p className="text-muted-fg text-xs">{alt}</p>;
  return (
    <figure className="min-w-0">
      <TaskImage taskId={task} source={path} version={place} local alt={alt} />
      {caption && <figcaption className="text-muted-fg text-xs">{caption}</figcaption>}
    </figure>
  );
}

const { registry } = defineRegistry(catalog, {
  components: {
    Stack: ({ props, children }) => (
      <div className={cx("flex min-w-0 gap-3", props.direction === "horizontal" ? "flex-wrap items-center" : "flex-col")}>{children}</div>
    ),
    Grid: ({ props, children }) => <div className={cx("grid gap-3", columns[props.columns])}>{children}</div>,
    Card: ({ props, children }) => (
      <section className="border-line bg-surface min-w-0 space-y-3 rounded-lg border p-3">
        {(props.title || props.description) && (
          <header>
            {props.title && <h4 className={cx("text-sm font-semibold", props.tone && props.tone !== "neutral" && tones[props.tone])}>{props.title}</h4>}
            {props.description && <p className="text-muted-fg text-xs">{props.description}</p>}
          </header>
        )}
        {children}
      </section>
    ),
    Text: ({ props }) => <p className={cx("text-sm whitespace-pre-wrap", props.muted && "text-muted-fg")}>{props.text}</p>,
    Badge: ({ props }) => (
      <span className={cx("inline-flex w-fit items-center gap-1.5 rounded-pill bg-current/10 px-2 py-0.5 text-xs font-medium", tones[props.tone ?? "neutral"])}>
        <span aria-hidden className="size-1.5 rounded-pill bg-current" />{props.label}
      </span>
    ),
    Metric: ({ props }) => (
      <div className="min-w-0">
        <p className="text-muted-fg text-xs">{props.label}</p>
        <p className={cx("text-xl font-semibold tabular-nums", props.tone && props.tone !== "neutral" && tones[props.tone])}>
          {typeof props.value === "number" ? count(props.value) : props.value}
        </p>
        {props.detail && <p className="text-muted-fg text-xs">{props.detail}</p>}
      </div>
    ),
    Table: ({ props }) => (
      <div className="group/table border-line relative rounded-md border">
        <CopyTable columns={props.columns ?? []} rows={props.rows ?? []} />
        <div className="overflow-x-auto rounded-[inherit]"><table className="w-full text-left text-sm">
          <thead className="bg-muted"><tr>{(props.columns ?? []).map((c, i) => <th key={i} scope="col" className="px-3 py-1.5 font-medium">{c}</th>)}</tr></thead>
          <tbody>{(props.rows ?? []).map((row, i) => (
            <tr key={i} className="border-line border-t">{row.map((cell, j) => <td key={j} className="px-3 py-1.5 tabular-nums">{cell}</td>)}</tr>
          ))}</tbody>
        </table></div>
      </div>
    ),
    BarChart: ({ props }) => {
      const points = props.points ?? [];
      const max = Math.max(...points.map((p) => p.value), 0) || 1;
      return (
        <figure className="space-y-2">
          <figcaption className="text-sm font-medium">{props.label}</figcaption>
          {points.map((p, i) => (
            <div key={i} className="grid grid-cols-[30%_1fr_auto] items-center gap-3 text-sm">
              <span className="truncate">{p.label}</span>
              <div aria-hidden className="bg-muted h-2 overflow-hidden rounded-pill"><div className="bg-primary h-full rounded-pill" style={{ width: `${(p.value / max) * 100}%` }} /></div>
              <span className="tabular-nums">{count(p.value)}</span>
            </div>
          ))}
        </figure>
      );
    },
    Progress: ({ props }) => (
      <div className="grid gap-1.5">
        <div className="text-muted-fg flex justify-between text-xs"><span>{props.label}</span><span className="tabular-nums">{Math.round((props.value * 100) / props.max)}%</span></div>
        <Progress aria-label={props.label} value={props.value} max={props.max}>
          <ProgressTrack className="bg-muted h-2 overflow-hidden rounded-pill"><ProgressIndicator className="bg-completed h-full rounded-pill" /></ProgressTrack>
        </Progress>
      </div>
    ),
    TaskCard: ({ props }) => <LiveTask id={props.id} />,
    Input: ({ props, bindings }) => {
      const [value, set] = useBoundProp<string>(props.value ?? "", bindings?.value);
      const shared = { disabled: useContext(PanelLocked), value: value ?? "", placeholder: props.placeholder ?? "", "aria-label": props.label, onChange: (e: { target: { value: string } }) => set(e.target.value) };
      return <div className="grid gap-1 text-sm"><span>{props.label}</span>{props.multiline ? <Textarea rows={3} {...shared} /> : <Input {...shared} />}</div>;
    },
    Select: ({ props, bindings }) => {
      const { t } = useTranslation();
      const [value, set] = useBoundProp<string>(props.value ?? "", bindings?.value);
      const options = props.options ?? [];
      return (
        <div className="grid gap-1 text-sm"><span>{props.label}</span>
          <Select disabled={useContext(PanelLocked)} value={value || null} onValueChange={(v) => set(String(v ?? ""))} items={options}>
            <SelectTrigger aria-label={props.label} className="justify-between"><SelectValue placeholder={t("agentPanel.choose")} /></SelectTrigger>
            <SelectContent>{options.map((o) => <SelectItem key={o.value} value={o.value}>{o.label}</SelectItem>)}</SelectContent>
          </Select>
        </div>
      );
    },
    Checkbox: ({ props, bindings }) => {
      const [checked, set] = useBoundProp<boolean>(props.checked ?? false, bindings?.checked);
      return (
        <label className="flex items-center gap-2 text-sm">
          <Checkbox disabled={useContext(PanelLocked)} aria-label={props.label} checked={!!checked} onCheckedChange={(v) => set(v === true)}><CheckboxIndicator><CheckIcon aria-hidden /></CheckboxIndicator></Checkbox>
          {props.label}
        </label>
      );
    },
    LineChart: ({ props }) => <LineChart {...props} />,
    Preview: ({ props }) => <Preview {...props} />,
    Image: ({ props }) => <Picture {...props} />,
    Slider: ({ props, bindings }) => {
      const [value, set] = useBoundProp<number>(props.value ?? props.min, bindings?.value);
      return (
        <div className="grid gap-1 text-sm">
          <span className="flex justify-between gap-2">{props.label}<span className="text-muted-fg tabular-nums">{value}{props.unit && ` ${props.unit}`}</span></span>
          <Slider disabled={useContext(PanelLocked)} className="min-w-0" thumbAlignment="edge" min={props.min} max={props.max} step={props.step ?? 1} value={value ?? props.min} onValueChange={set}>
            <SliderControl><SliderTrack><SliderIndicator /><SliderThumb aria-label={props.label} /></SliderTrack></SliderControl>
          </Slider>
        </div>
      );
    },
    Tabs: ({ props, bindings }) => {
      const options = props.options ?? [];
      const [value, set] = useBoundProp<string>(props.value ?? options[0]?.value ?? "", bindings?.value);
      return (
        <Tabs value={value || null} onValueChange={(v) => v && set(String(v))}>
          <TabsList aria-label={props.label} className="flex-wrap">{options.map((o) => <TabsTab key={o.value} value={o.value}>{o.label}</TabsTab>)}</TabsList>
        </Tabs>
      );
    },
    // Sem tarefa (sessão local, prévia) não há a quem responder. Respondido, só a navegação do painel continua.
    Button: ({ props, emit }) => {
      const { sends, views } = (props as { role?: ReturnType<typeof buttonRole> }).role ?? { sends: true, views: false };
      const [task, arriving, locked] = [useContext(AgentImageTask), useContext(Arriving), useContext(PanelLocked)];
      return <Button disabled={(sends && (!task || arriving)) || (locked && !views)} className={cx("w-fit", props.primary && "bg-primary text-primary-fg")} onClick={() => emit("press")}>{props.label}</Button>;
    },
  },
  // Os de verdade vão no JSONUIProvider, com a tarefa da conversa.
  actions: { reply: async () => {} },
});

/** Um componente com erro não pode derrubar a conversa. Chegou mais um trecho: tenta de novo, sem refazer o que já está na tela. */
class Guard extends Component<{ code: string; fallback: ReactNode; children: ReactNode }, { failed: boolean }> {
  /** O painel vem do agent: um defeito nele não é do app, e o erro cita o conteúdo (`lib/ui-log.ts`). */
  static expectsErrors = true;
  override state = { failed: false };
  static getDerivedStateFromError() { return { failed: true }; }
  override componentDidUpdate(before: { code: string }) {
    if (this.state.failed && before.code !== this.props.code) this.setState({ failed: false });
  }
  override render() { return this.state.failed ? this.props.fallback : this.props.children; }
}

/** O painel que voltou ao agent com erro fica numa linha só: o corrigido vem abaixo. Fechado, nada dele é montado. */
function RefusedPanel({ problems, attempt, max, children }: { problems: string[]; attempt: number; max: number; children: ReactNode }) {
  const { t } = useTranslation();
  return (
    <Disclosure className="text-muted-fg my-3 text-xs" triggerClassName="text-muted-fg p-0 text-xs font-normal"
      summary={<><WrenchIcon aria-hidden className="size-3.5 shrink-0" />{t("agentPanel.fix", { attempt, max })}</>}>
      <ul className="mt-1 list-disc space-y-0.5 pl-9 wrap-anywhere">{problems.map((problem) => <li key={problem}>{problem}</li>)}</ul>
      <div className="text-fg">{children}</div>
    </Disclosure>
  );
}

export default function JsonRenderBlock(props: CustomRendererProps) {
  const refused = useContext(RefusedPanels);
  const collapsed = !!refused && !props.isIncomplete && refused.panels.includes(panelId(props.code));
  return collapsed ? <RefusedPanel {...refused}><Panel {...props} /></RefusedPanel> : <Panel {...props} />;
}

function Panel({ code, isIncomplete }: CustomRendererProps) {
  const { t } = useTranslation();
  const task = useContext(AgentImageTask);
  const send = useSendMessage();
  const raw = useMemo(() => compile(code), [code]);
  const { spec: checked, error } = useMemo(() => {
    if (!raw) return { spec: null, error: isIncomplete ? null : "" };
    return isIncomplete ? { spec: raw, error: null } : check(raw);
  }, [raw, isIncomplete]);
  const spec = useMemo(() => checked && withRoles(checked), [checked]);
  const place = useContext(PanelPlace);
  const id = useMemo(() => [panelId(code), place].filter(Boolean).join("-"), [code, place]);
  const answers = useTask(task ?? "").data?.panel_answers;
  const answer = answers?.find((a) => a.id === id);
  // Reabrir vale até a próxima resposta, que troca a hora.
  const [reopened, setReopened] = useState<string | null>(null);
  const locked = !!answer && reopened !== answer.at;
  const saved = answer?.values && typeof answer.values === "object" ? (answer.values as Record<string, unknown>) : null;
  const store = usePanelStore(spec?.state, saved, isIncomplete || locked ? null : `${task}/${id}`);
  const sending = useRef(false);
  const reply = (params: Record<string, unknown>) => {
    const data = params.data === undefined ? "" : readable(params.data, t("agentPanel.yes"), t("agentPanel.no"));
    const text = [String(params.text ?? "").trim(), data].filter(Boolean).join("\n\n");
    if (!task || !text || sending.current) return;
    sending.current = true;
    const before = store.getSnapshot();
    // As ações depois desta na lista (mostrar um "obrigado") mudam o estado antes de ele ser guardado.
    setTimeout(async () => {
      try {
        await send.mutateAsync({ id: task, text, queue: true, panel: { id, values: store.getSnapshot() } });
        dropDraft(`${task}/${id}`);
      } catch (e) {
        restore(store, before);
        toast.error(e instanceof Error ? e.message : String(e));
      } finally {
        sending.current = false;
      }
    });
  };
  // A biblioteca guarda os primeiros `handlers` que recebe: com o painel chegando, eles ainda têm a marca do começo do texto.
  const latest = useRef(reply);
  useLayoutEffect(() => { latest.current = reply; });
  const [handlers] = useState(() => ({ reply: (params: Record<string, unknown>) => latest.current(params) }));

  const plain = (
    <div className="border-line my-3 rounded-lg border p-3 text-xs">
      <p className="text-failed mb-2 wrap-anywhere">{t("agentPanel.refused", { reason: error || t(raw ? "agentPanel.invalid" : "agentPanel.unreadable") })}</p>
      <pre className="max-h-40 overflow-auto whitespace-pre-wrap">{code}</pre>
    </div>
  );
  if (error !== null) return plain;
  // Só as classes mudam com a moldura: trocar os elementos remontaria o painel e perderia o foco de quem está preenchendo.
  const framed = !spec || !bordersItself(spec);
  return (
    <section aria-label={t("agentPanel.label")} className={cx("@container my-3", framed && "border-line overflow-hidden rounded-lg border")}>
      {(isIncomplete || locked) && (
        <p className={cx("text-muted-fg flex items-center gap-1.5 text-xs", framed ? "border-line bg-muted border-b px-3 py-1" : "mb-1.5")}>
          {isIncomplete ? <SparklesIcon aria-hidden className="size-3" /> : <CheckIcon aria-hidden className="size-3" />}
          {t(isIncomplete ? "agentPanel.arriving" : "agentPanel.answered")}
          {locked && (
            <PlainButton className="hover:text-fg ml-auto underline underline-offset-2" onClick={() => setReopened(answer.at)}>
              {t("agentPanel.reopen")}
            </PlainButton>
          )}
        </p>
      )}
      <div className={cx(framed && "p-3")}>
        {spec && (
          <Guard code={code} fallback={isIncomplete ? null : plain}>
            <Arriving value={!!isIncomplete}><PanelLocked value={locked || send.isPending}><ChartHover><JSONUIProvider registry={registry} store={store} handlers={handlers}>
              <Renderer spec={spec} registry={registry} loading={isIncomplete} />
            </JSONUIProvider></ChartHover></PanelLocked></Arriving>
          </Guard>
        )}
      </div>
    </section>
  );
}
