import { useEffect, useMemo, useRef, useState } from "react";
import { useMovedWork } from "@/components/SubagentScope";
import { useTaskTools } from "@/lib/connections";
import { inlineMcpAppOf, type InlineMcpApp, type McpAppControlRef, toolSource } from "@/lib/mcp-apps";
import { usePlugins } from "@/lib/plugins";
import { useUserSettings } from "@/lib/settings-context";
import { metadataOf, type TranscriptMessage } from "@/lib/transcript";

interface Call {
  id: string;
  name: string;
  input: unknown;
  content: unknown;
  message: string;
  /** O trecho da mensagem em que ela está: entre dois textos, dentro do mesmo subagente. */
  spot: string;
}
/** O que uma chamada com interface mostra na conversa. */
export interface InlineCard {
  app: InlineMcpApp;
  /** Os argumentos da chamada de `app.toolResult`. */
  input: unknown;
  /**
   * `shown`: a interface. `below` e `above`: uma linha que diz para que lado ela está. `merged`: nada, porque o cartão do mesmo
   * trecho já mostra o resultado dela. `line`: a linha que leva ao painel do plugin, no lugar da interface.
   */
  state: "shown" | "below" | "above" | "merged" | "line";
  /** Quantas chamadas a linha resume. */
  count: number;
  control: McpAppControlRef;
}
export type InlineApps = ReadonlyMap<string, InlineCard>;

const NONE: InlineApps = new Map();
/** De quanto em quanto tempo a conversa olha se o usuário já saiu do cartão que precisa mudar de lugar. */
const IN_USE_CHECK_MS = 1000;
// Só a última mensagem muda de identidade enquanto o agent escreve: as outras não são relidas a cada pedaço de texto.
const known = new WeakMap<TranscriptMessage, Call[]>();

/** As chamadas concluídas de uma mensagem que são de um plugin ou de uma conexão. */
function callsOf(message: TranscriptMessage): Call[] {
  const before = known.get(message);
  if (before) return before;
  const calls: Call[] = [];
  if (message.role === "assistant") {
    const parents = metadataOf(message)?.parents ?? {};
    const done = new Map<string, unknown>();
    for (const p of message.parts) if (p.type === "tool-result" && p.state === "complete") done.set(p.toolCallId, p.content);
    let texts = 0;
    for (const p of message.parts) {
      if (p.type === "text") texts += 1;
      if (p.type === "tool-call" && done.has(p.id) && toolSource(p.name, p.input)) {
        calls.push({ id: p.id, name: p.name, input: p.input, content: done.get(p.id), message: message.id, spot: `${message.id}:${texts}:${parents[p.id] ?? ""}` });
      }
    }
  }
  known.set(message, calls);
  return calls;
}

/**
 * As interfaces (`ui://`) da conversa. O mapa só muda quando as chamadas mudam: ele vai por contexto a todas as mensagens, e um
 * novo a cada pedaço de texto redesenharia a conversa inteira. O catálogo da tarefa, que abre as fontes dela, só é pedido se
 * houver uma chamada dessas. O que um subagente com a própria tela fez fica de fora: a conversa não mostra as chamadas dele.
 *
 * **Um iframe que muda de lugar recomeça do zero.** Por isso as chamadas do mesmo item no mesmo trecho dividem um cartão, que fica
 * na primeira delas, e o cartão só vai para um trecho novo depois de o usuário sair dele e de o app ser avisado.
 */
export function useInlineMcpApps(messages: readonly TranscriptMessage[], taskId: string | undefined): InlineApps {
  const { mcpApps } = useUserSettings();
  const movedWork = useMovedWork();
  const calls = mcpApps !== "off"
    ? messages.flatMap((message) => callsOf(message).filter((call) => !movedWork(call.id, metadataOf(message)?.parents ?? {})))
    : [];
  const plugins = usePlugins(mcpApps === "line" && calls.length > 0).data;
  const tools = useTaskTools(taskId ?? "", !!taskId && calls.length > 0).data?.tools;
  const ids = calls.map((call) => call.id).join("\n");
  // Pelo `dedupeKey`: a chamada em que o cartão está agora e o contato com ele, se está montado.
  const placed = useRef(new Map<string, string>());
  const controls = useRef(new Map<string, McpAppControlRef>());
  // Os cartões que já podem sair de onde estavam.
  const [released, setReleased] = useState<ReadonlySet<string>>(new Set());

  const apps = useMemo(() => {
    if (!calls.length) return NONE;
    const out = new Map<string, InlineCard>();
    const cards = new Map<string, InlineCard>();
    const places = new Map<string, string[]>();
    const lines = new Map<string, string>();
    // Sem janela própria, a linha não teria aonde levar.
    const hasPanel = (id: string) => plugins?.find((p) => p.id === id)?.actions?.some((a) => a.location === "screen" && a.window) ?? !plugins;
    for (const call of calls) {
      const app = inlineMcpAppOf(call.name, call.input, call.content, tools, call.id);
      if (!app) continue;
      const key = app.dedupeKey;
      if (mcpApps === "line" && app.kind === "plugin" && hasPanel(app.sourceId)) {
        // Uma linha por item e por resposta, na chamada mais recente.
        const before = lines.get(`${key}\n${call.message}`);
        const old = before ? out.get(before)! : undefined;
        if (old) old.state = "merged";
        out.set(call.id, { app: { ...app, title: app.title ?? old?.app.title }, input: call.input, state: "line", count: (old?.count ?? 0) + 1, control: { current: null } });
        lines.set(`${key}\n${call.message}`, call.id);
        continue;
      }
      const control = controls.current.get(key) ?? { current: null };
      controls.current.set(key, control);
      const same = cards.get(`${key}\n${call.spot}`);
      const card: InlineCard = { app, input: call.input, state: same ? "merged" : "shown", count: 1, control };
      out.set(call.id, card);
      if (same) Object.assign(same, { app, input: call.input });
      else {
        cards.set(`${key}\n${call.spot}`, card);
        places.set(key, [...places.get(key) ?? [], call.id]);
      }
    }
    for (const [key, at] of places) {
      const before = placed.current.get(key);
      const stays = !!before && at.includes(before) && !released.has(before) && !!controls.current.get(key)?.current;
      const shown = stays ? at.indexOf(before) : at.length - 1;
      at.forEach((id, i) => { out.get(id)!.state = i < shown ? "below" : i > shown ? "above" : "shown"; });
    }
    return out;
    // Uma chamada concluída não muda mais: os ids dizem se há outra.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [ids, tools, released, mcpApps, plugins]);

  useEffect(() => {
    let waiting = new Map<string, InlineCard>();
    const newest = new Map([...apps].flatMap(([id, card]) => (card.state === "merged" ? [] : [[card.app.dedupeKey, id]])));
    for (const [id, card] of apps) {
      if (card.state !== "shown") continue;
      placed.current.set(card.app.dedupeKey, id);
      if (newest.get(card.app.dedupeKey) !== id) waiting.set(id, card);
    }
    if (!waiting.size) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let stopped = false;
    const check = () => {
      const busy = new Map<string, InlineCard>();
      for (const [id, card] of waiting) {
        if (card.control.current?.inUse()) busy.set(id, card);
        else void Promise.resolve(card.control.current?.teardown()).then(() => { if (!stopped) setReleased((old) => new Set(old).add(id)); });
      }
      waiting = busy;
      if (busy.size) timer = setTimeout(check, IN_USE_CHECK_MS);
    };
    check();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [apps]);
  return apps;
}
