import { useEffect, useEffectEvent, useMemo, useRef, useState, useSyncExternalStore } from "react";
import { useTranslation } from "react-i18next";
import { RotateCcwIcon, SquareTerminalIcon, XIcon } from "lucide-react";
import { Terminal, type ILink, type ITheme } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { WebglAddon } from "@xterm/addon-webgl";
import "@xterm/xterm/css/xterm.css";
import { Menu, MenuContent, MenuContextTrigger, MenuItem } from "@ui-sdk/react/menu";
import { copyText } from "./menus/ActionMenu";
import { Button } from "@ui-sdk/react/button";
import { toast } from "@ui-sdk/react/toast";
import { useNavigate } from "@tanstack/react-router";
import { useQuery, useQueryClient, type QueryKey } from "@tanstack/react-query";
import { api, AGENT_LABEL, type TerminalInfo } from "@/api";
import { AgentChip } from "@/components/StatusBadge";
import { colorResolver, currentAppearance, subscribeAppearance } from "@/lib/appearance";
import { useUserSettings } from "@/lib/settings-context";
import { cx } from "@/lib/cx";
import {
  SHADER_PRESETS,
  attachShader,
  effectSources,
  shaderAnimates,
  type ShaderControl,
  type TerminalStatus,
} from "@/lib/terminal-shader";
import { terminalsQuery, useCloseTerminal, useOpenTerminal } from "@/lib/terminals";

// Ícones das TUIs (Nerd Fonts) ficam na área de uso privado do Unicode, que a Geist Mono não tem.
// O WebKitGTK acha uma fonte do sistema que tenha o caractere; o Firefox não faz isso nessa área e
// mostra caixinhas. Listar as Nerd Fonts comuns no fim da pilha resolve nos dois.
const NERD_FONTS = [
  '"Symbols Nerd Font Mono"',
  '"JetBrainsMono Nerd Font Mono"',
  '"Hack Nerd Font Mono"',
  '"FiraCode Nerd Font Mono"',
  '"MesloLGS NF"',
].join(", ");

export function TerminalPage({ terminalId }: { terminalId: string }) {
  const { t } = useTranslation();
  // A lista em cache pode ser anterior ao terminal: só conclui "não encontrado" depois de buscar de novo.
  const terminal = useQuery({
    ...terminalsQuery,
    refetchOnMount: "always",
    select: (list) => list.find((t) => t.id === terminalId),
  });
  if (terminal.isPending || (!terminal.data && terminal.isFetching)) return null;
  if (!terminal.data) {
    return (
      <p role="status" className="text-muted-fg p-8 text-sm">
        {t("terminal.notFound")}
      </p>
    );
  }
  return <TerminalView terminal={terminal.data} />;
}

function TerminalView({ terminal }: { terminal: TerminalInfo }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const close = useCloseTerminal();
  const reopen = useOpenTerminal();
  const appearance = useSyncExternalStore(subscribeAppearance, currentAppearance);
  const [exitCode, setExitCode] = useState(terminal.exit_code);
  const [term, setTerm] = useState<Terminal>();
  const end = () => void close.mutateAsync(terminal.id)
    .then(() => navigate({ to: "/", search: (s) => s }))
    .catch((e: Error) => toast.error(t("terminal.closeError"), { description: e.message }));
  const paste = async () => {
    try {
      const text = await navigator.clipboard.readText();
      term?.paste(text);
      term?.focus();
    } catch (e) {
      toast.error(t("terminal.pasteError"), { description: String(e) });
    }
  };
  const label = terminal.agent ? t("terminal.title", { agent: AGENT_LABEL[terminal.agent] }) : t("terminal.shellTitle");

  return (
    <section
      aria-labelledby="terminal-title"
      className="grid min-h-0 min-w-0 grid-rows-[max-content_minmax(0,1fr)]"
    >
      <Menu>
        <MenuContextTrigger render={<header />} aria-label={label} className="border-line flex flex-wrap items-center gap-x-4 gap-y-2 border-b px-4 py-3 md:px-8">
          <h1 id="terminal-title" className="sr-only">{label}</h1>
          {terminal.agent ? <AgentChip agent={terminal.agent} /> : <SquareTerminalIcon aria-hidden className="text-muted-fg size-4" />}
          <code className="text-muted-fg min-w-0 truncate font-mono text-xs" title={terminal.cwd}>
            {terminal.cwd}
          </code>
          <p role="status" className="text-muted-fg text-xs">
            {exitCode == null ? t("terminal.running") : t("terminal.exited", { code: exitCode })}
          </p>
          <div className="ml-auto flex items-center gap-2">
            {exitCode != null && (
              <Button
                disabled={reopen.isPending}
                onClick={() =>
                  api
                    .closeTerminal(terminal.id)
                    .then(() =>
                      // O terminal de uma tarefa volta como terminal dela (turno com o MCP da tarefa), não como sessão solta.
                      reopen.mutateAsync({ agent: terminal.agent, cwd: terminal.cwd, session_id: terminal.session_id, task_id: terminal.task_id }),
                    )
                    .catch((e: Error) => toast.error(t("terminal.reopenError"), { description: e.message }))
                }
              >
                <RotateCcwIcon /> {t("terminal.reopen")}
              </Button>
            )}
            <Button
              className={exitCode == null ? "text-failed" : undefined}
              data-agent-confirm={exitCode == null ? t("terminal.closeConfirm") : undefined}
              disabled={close.isPending}
              onClick={end}
            >
              <XIcon /> {t("terminal.close")}
            </Button>
          </div>
        </MenuContextTrigger>
        <MenuContent>
          <MenuItem onSelect={() => void copyText(terminal.cwd)}>{t("sidebar.copyPath")}</MenuItem>
          <MenuItem disabled={!term || exitCode != null} data-agent-confirm={t("terminal.paste")} onSelect={() => void paste()}>{t("terminal.paste")}</MenuItem>
          <MenuItem disabled={!term} onSelect={() => term?.clear()}>{t("terminal.clear")}</MenuItem>
          <MenuItem disabled={close.isPending} data-agent-confirm={exitCode == null ? t("terminal.closeConfirm") : undefined}
            onSelect={end} className="text-failed">{t("terminal.close")}</MenuItem>
        </MenuContent>
      </Menu>
      <TerminalScreen onTerminal={setTerm} key={appearance} id={terminal.id} label={label} onExit={setExitCode} />
    </section>
  );
}

/** `TerminalScreen` que se refaz quando a aparência muda (o xterm lê as cores do tema só ao abrir). */
export function ThemedTerminalScreen({ runKey, ...props }: Parameters<typeof TerminalScreen>[0] & { runKey: string }) {
  const appearance = useSyncExternalStore(subscribeAppearance, currentAppearance);
  return <TerminalScreen key={`${runKey}:${appearance}`} {...props} />;
}

// Cor do tema para cada estado do efeito de estado; "esperando você" usa o âmbar.
const STATUS_TOKEN: Record<TerminalStatus, string | null> = {
  none: null,
  working: "--running",
  waiting: "--cancelled",
  done: "--completed",
  failed: "--failed",
};
// Sem saída por este tempo, "trabalhando" vira "esperando você".
const QUIET_MS = 1500;
// Saída logo depois de uma tecla é eco do que se digitou, não trabalho do agent.
const ECHO_MS = 250;
// Ao (re)conectar, o daemon reenvia o scrollback inteiro: essa saída também não conta.
const REPLAY_MS = 1000;

/**
 * Transformação da saída antes do xterm (o log dos serviços colore e compacta as linhas): recebe os
 * bytes do fluxo e entrega texto por `write`, quando quiser (pode segurar uma linha incompleta).
 */
export interface OutputTransform {
  write: (bytes: Uint8Array) => void;
  /** Fim do fluxo: entrega o que estiver segurando. */
  flush: () => void;
  /** O fluxo recomeça (a cada conexão o daemon reenvia o scrollback). */
  reset: () => void;
  dispose: () => void;
}

/** Trecho de uma linha do terminal que vira link (índices de caractere, `end` exclusivo). */
export interface TerminalLink {
  start: number;
  end: number;
  activate: () => void;
}

/**
 * A tela do xterm ligada a um WebSocket no protocolo dos terminais do daemon. Por padrão, o de um
 * terminal (`id`); `url` aponta para outro fluxo no mesmo protocolo (o log de um serviço), e
 * `queryKey` é a lista revalidada quando o fluxo acaba ou cai. Só o log dos serviços usa os extras:
 * `links` (trechos clicáveis de cada linha, como stack traces), `onTerminal` (o xterm aberto, para a
 * busca), `searchable` (liga a API do xterm que a busca usa para marcar as ocorrências) e `transform`
 * (cria, ao montar, quem transforma a saída antes do xterm). Sem `transform`, os bytes vão direto.
 */
export function TerminalScreen({
  id,
  label,
  onExit,
  url,
  queryKey = terminalsQuery.queryKey,
  autoFocus = true,
  links,
  onTerminal,
  searchable = false,
  transform,
}: {
  id: string;
  label: string;
  onExit: (code: number) => void;
  url?: string;
  queryKey?: QueryKey;
  autoFocus?: boolean;
  links?: (line: string) => TerminalLink[];
  onTerminal?: (term: Terminal | undefined) => void;
  searchable?: boolean;
  transform?: (write: (text: string) => void) => OutputTransform;
}) {
  const { t } = useTranslation();
  const host = useRef<HTMLDivElement>(null);
  // A caixa do terminal: fundo do terminal e cantos do tema. Com efeito, é ela que o shader cobre.
  const box = useRef<HTMLDivElement>(null);
  const qc = useQueryClient();
  const [error, setError] = useState<string>();
  const termRef = useRef<Terminal>(null);
  // O efeito precisa do terminal já aberto, que nasce depois de a fonte carregar.
  const [ready, setReady] = useState<Terminal>();
  const settings = useUserSettings();
  const sources = effectSources(settings.terminalEffects, settings.terminalShaderCode);
  // Mesma lista, mesma chave: o efeito só é refeito quando algum shader muda.
  const shaderKey = JSON.stringify(sources);
  const shaders = useMemo(() => JSON.parse(shaderKey) as string[], [shaderKey]);
  const reduceMotion =
    settings.reduceMotion === "always" ||
    (settings.reduceMotion === "system" && !!window.matchMedia?.("(prefers-reduced-motion: reduce)").matches);
  // O efeito de estado só pede quadros enquanto pulsa (ver `showStatus`); os outros, se usam iTime.
  const animate = !reduceMotion && shaders.some((source) => source !== SHADER_PRESETS.status && shaderAnimates(source));
  const fullBleed = settings.terminalFullBleed;
  const status = useRef<TerminalStatus>("none");
  const shader = useRef<ShaderControl | null>(null);
  const showStatus = useEffectEvent((next?: TerminalStatus) => {
    if (next) status.current = next;
    const control = shader.current;
    if (!control) return;
    const token = STATUS_TOKEN[status.current];
    let color: [number, number, number] = [0, 0, 0];
    if (token && box.current) {
      const colors = colorResolver(box.current);
      const resolved = colors.resolve(token);
      colors.done();
      color = [resolved.r / 255, resolved.g / 255, resolved.b / 255];
    }
    control.setStatus(status.current, color, status.current === "working" && !reduceMotion);
  });
  const inputLabel = t("terminal.input");
  const revalidate = useEffectEvent(() => void qc.invalidateQueries({ queryKey }));
  const shouldFocus = useEffectEvent(() => autoFocus);
  const linkFinder = useEffectEvent(() => links);
  const findLinks = useEffectEvent((line: string) => links?.(line) ?? []);
  const announce = useEffectEvent((term: Terminal | undefined) => onTerminal?.(term));
  const proposedApi = useEffectEvent(() => searchable);
  const makeTransform = useEffectEvent((write: (text: string) => void) => transform?.(write));
  const updateLabels = useEffectEvent(() => {
    termRef.current?.element?.setAttribute("aria-label", label);
    termRef.current?.textarea?.setAttribute("aria-label", inputLabel);
  });

  useEffect(() => updateLabels(), [label, inputLabel]);

  useEffect(() => {
    if (!ready || shaders.length === 0) return;
    const control = attachShader(ready, box.current!, shaders, animate);
    shader.current = control;
    showStatus();
    return () => {
      shader.current = null;
      control?.dispose();
    };
  }, [ready, shaders, animate]);

  useEffect(() => {
    const el = host.current!;
    let disposed = false;
    let exited = false;
    let socket: WebSocket | undefined;
    let retry: number | undefined;
    let term: Terminal | undefined;
    let output: OutputTransform | undefined;
    const fit = new FitAddon();
    const resize = new ResizeObserver(() => fit.fit());
    const encoder = new TextEncoder();
    // Estado para o efeito de estado: saída chegando é trabalho; parou, é a vez de quem usa.
    let lastInput = 0;
    let lastOutput = 0;
    let replayUntil = 0;
    const onOutput = () => {
      const now = performance.now();
      if (now < replayUntil || now - lastInput < ECHO_MS) return;
      lastOutput = now;
      if (status.current !== "working") showStatus("working");
    };
    const quiet = window.setInterval(() => {
      if (status.current === "working" && performance.now() - lastOutput > QUIET_MS) showStatus("waiting");
    }, 500);

    const send = (data: string | Uint8Array<ArrayBuffer>) => {
      if (socket?.readyState === WebSocket.OPEN) socket.send(data);
    };
    const sendSize = () =>
      term && send(JSON.stringify({ type: "resize", cols: term.cols, rows: term.rows }));

    const connect = () => {
      const ws = new WebSocket(url ?? api.terminalWsUrl(id), api.wsProtocols());
      ws.binaryType = "arraybuffer";
      socket = ws;
      ws.onopen = () => {
        // O daemon reenvia o scrollback inteiro a cada conexão.
        replayUntil = performance.now() + REPLAY_MS;
        term?.reset();
        output?.reset();
        sendSize();
      };
      ws.onmessage = (event: MessageEvent<ArrayBuffer | string>) => {
        if (typeof event.data !== "string") {
          if (output) output.write(new Uint8Array(event.data));
          else term?.write(new Uint8Array(event.data));
          onOutput();
          return;
        }
        const message = JSON.parse(event.data) as { type: string; code?: number };
        if (message.type === "exit") {
          exited = true;
          output?.flush();
          showStatus(message.code === 0 ? "done" : "failed");
          onExit(message.code ?? -1);
          revalidate();
        }
      };
      ws.onclose = () => {
        if (disposed || exited) return;
        // Se o terminal sumiu do daemon, a página sai desta tela ao revalidar a lista.
        revalidate();
        retry = window.setTimeout(connect, 1000);
      };
    };

    const style = getComputedStyle(el);
    const fontFamily = `${style.getPropertyValue("--ui-font-mono").trim() || "monospace"}, ${NERD_FONTS}`;
    const fontSize = parseFloat(style.getPropertyValue("--av-code-font-size")) || 13;
    document.fonts
      .load(`${fontSize}px ${fontFamily}`)
      .then(() => {
        if (disposed) return;
        const theme = themeFrom(el);
        term = new Terminal({
          fontFamily,
          fontSize,
          cursorBlink: true,
          scrollback: 10_000,
          theme,
          // As marcas da busca usam `registerDecoration`, ainda proposta no xterm.
          allowProposedApi: proposedApi(),
        });
        // O espaçamento em volta do texto leva a cor do terminal, para a caixa ser uma peça só.
        box.current!.style.backgroundColor = theme.background ?? "";
        term.loadAddon(fit);
        term.open(el);
        enableWebgl(term);
        termRef.current = term;
        const opened = term;
        output = makeTransform((text) => opened.write(text));
        setReady(term);
        updateLabels();
        if (linkFinder()) {
          opened.registerLinkProvider({
            provideLinks(y, callback) {
              const text = opened.buffer.active.getLine(y - 1)?.translateToString(true) ?? "";
              const found = findLinks(text).map((link): ILink => ({
                range: { start: { x: link.start + 1, y }, end: { x: link.end, y } },
                text: text.slice(link.start, link.end),
                activate: (event) => {
                  event.preventDefault();
                  link.activate();
                },
              }));
              callback(found.length ? found : undefined);
            },
          });
        }
        announce(term);
        fit.fit();
        resize.observe(el);
        term.onData((data) => {
          lastInput = performance.now();
          send(encoder.encode(data));
        });
        // Relatórios de mouse fora do UTF-8 chegam como string de bytes.
        term.onBinary((data) => send(Uint8Array.from(data, (c) => c.charCodeAt(0))));
        term.onResize(sendSize);
        if (shouldFocus()) term.focus();
        connect();
      })
      .catch((e: Error) => setError(e.message));

    return () => {
      disposed = true;
      clearInterval(quiet);
      resize.disconnect();
      clearTimeout(retry);
      socket?.close();
      output?.dispose();
      termRef.current = null;
      setReady(undefined);
      if (term) announce(undefined);
      term?.dispose();
    };
  }, [id, url, onExit]);

  if (error) {
    return (
      <p role="alert" className="text-failed p-8 text-sm">
        {t("terminal.initError", { error })}
      </p>
    );
  }
  // O FitAddon mede o pai da tela; os espaçamentos ficam acima dele para não entrar na conta. A caixa
  // arredonda com o tema (rounded-lg segue --ui-radius) e isola as camadas do xterm com a do shader. Com
  // `terminalFullBleed`, a caixa perde a margem e os cantos e ocupa a área inteira.
  return (
    <div className={cx("min-h-0 min-w-0 overflow-hidden", !fullBleed && "px-3 py-2")}>
      <div
        ref={box}
        data-av-terminal-box=""
        className={cx("relative isolate size-full overflow-hidden p-2", !fullBleed && "rounded-lg")}
      >
        <div ref={host} aria-label={label} className="size-full" />
      </div>
    </div>
  );
}

// O renderizador padrão (DOM) é bem mais lento no WebKitGTK; sem WebGL2 ele continua valendo.
function enableWebgl(term: Terminal) {
  try {
    const webgl = new WebglAddon();
    webgl.onContextLoss(() => webgl.dispose());
    term.loadAddon(webgl);
  } catch {
    // Fica no renderizador padrão.
  }
}

const DARK_ANSI: ITheme = {
  black: "#1d1f21", red: "#cc6666", green: "#b5bd68", yellow: "#f0c674",
  blue: "#81a2be", magenta: "#b294bb", cyan: "#8abeb7", white: "#c5c8c6",
  brightBlack: "#666666", brightRed: "#d54e53", brightGreen: "#b9ca4a", brightYellow: "#e7c547",
  brightBlue: "#7aa6da", brightMagenta: "#c397d8", brightCyan: "#70c0b1", brightWhite: "#eaeaea",
};

const LIGHT_ANSI: ITheme = {
  black: "#24292f", red: "#cf222e", green: "#116329", yellow: "#4d2d00",
  blue: "#0969da", magenta: "#8250df", cyan: "#1b7c83", white: "#6e7781",
  brightBlack: "#57606a", brightRed: "#a40e26", brightGreen: "#1a7f37", brightYellow: "#633c01",
  brightBlue: "#218bff", brightMagenta: "#a475f9", brightCyan: "#3192aa", brightWhite: "#8c959f",
};

function themeFrom(el: HTMLElement): ITheme {
  const colors = colorResolver(el);
  const background = colors.resolve("--ui-background");
  const foreground = colors.resolve("--ui-foreground").css;
  const accent = colors.resolve("--ui-primary").css;
  colors.done();
  return {
    ...(background.luminance < 128 ? DARK_ANSI : LIGHT_ANSI),
    background: background.css,
    foreground,
    cursor: accent,
    cursorAccent: background.css,
    selectionBackground: accent,
    selectionForeground: background.css,
  };
}
