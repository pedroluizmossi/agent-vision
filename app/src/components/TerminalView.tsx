import { useEffect, useEffectEvent, useRef, useState, useSyncExternalStore } from "react";
import { useTranslation } from "react-i18next";
import { RotateCcwIcon, SquareTerminalIcon, XIcon } from "lucide-react";
import { Terminal, type ILink, type ITheme } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { WebglAddon } from "@xterm/addon-webgl";
import "@xterm/xterm/css/xterm.css";
import { TerminalMenu, terminalActions } from "./menus/TerminalMenu";
import { Button } from "@ui-sdk/react/button";
import { toast } from "@ui-sdk/react/toast";
import { useNavigate } from "@tanstack/react-router";
import { useQuery, useQueryClient, type QueryKey } from "@tanstack/react-query";
import { api, AGENT_LABEL, type TerminalInfo } from "@/api";
import { AgentChip } from "@/components/StatusBadge";
import { colorResolver, currentAppearance, subscribeAppearance } from "@/lib/appearance";
import { ansiVar, TERMINAL_COLORS } from "@/lib/package-themes";
import { useSurroundingZoom } from "@/lib/pane-zoom";
import { useUserSettings } from "@/lib/settings-context";
import { cx } from "@/lib/cx";
import { handleTerminalKey } from "@/lib/terminal-keys";
import { registerTerminal, TERMINAL_SCOPE } from "@/lib/terminal-target";
import { TerminalSearch } from "./TerminalSearch";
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
  const [exitCode, setExitCode] = useState(terminal.exit_code);
  const [term, setTerm] = useState<Terminal>();
  const restart = () =>
    api
      .closeTerminal(terminal.id)
      .then(() =>
        // O terminal de uma tarefa volta como terminal dela (turno com o MCP da tarefa), não como sessão solta.
        reopen.mutateAsync({ agent: terminal.agent, cwd: terminal.cwd, session_id: terminal.session_id, task_id: terminal.task_id }),
      )
      .catch((e: Error) => toast.error(t("terminal.reopenError"), { description: e.message }));
  const end = () => void close.mutateAsync(terminal.id)
    .then(() => navigate({ to: "/", search: (s) => s }))
    .catch((e: Error) => toast.error(t("terminal.closeError"), { description: e.message }));
  const label = terminal.agent ? t("terminal.title", { agent: AGENT_LABEL[terminal.agent] }) : t("terminal.shellTitle");

  const controls = terminalActions(restart, reopen.isPending, end, close.isPending,
    exitCode == null ? t("terminal.closeConfirm") : undefined);
  return (
    <section
      aria-labelledby="terminal-title"
      className="grid min-h-0 min-w-0 grid-rows-[max-content_minmax(0,1fr)]"
    >
      <TerminalMenu term={term} cwd={terminal.cwd} exited={exitCode != null} end={end}
        closing={close.isPending} restart={restart} reopening={reopen.isPending}>
        <header aria-label={label} className="border-line flex flex-wrap items-center gap-x-4 gap-y-2 border-b px-4 py-3 md:px-8">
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
                {...controls.reopen.button}
              >
                <RotateCcwIcon aria-hidden /> {t("terminal.reopen")}
              </Button>
            )}
            <Button
              className={exitCode == null ? "text-failed" : undefined}
              {...controls.close.button}
            >
              <XIcon aria-hidden /> {t("terminal.close")}
            </Button>
          </div>
        </header>
        <TerminalScreen onTerminal={setTerm} id={terminal.id} agent={terminal.agent != null} label={label} onExit={setExitCode} />
      </TerminalMenu>
    </section>
  );
}

/** `TerminalScreen` que se refaz quando a aparência muda: o `transform` do log lê as cores só ao abrir. */
export function ThemedTerminalScreen({ runKey, ...props }: Parameters<typeof TerminalScreen>[0] & { runKey: string }) {
  const appearance = useSyncExternalStore(subscribeAppearance, currentAppearance);
  return <TerminalScreen key={`${runKey}:${appearance}`} {...props} />;
}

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
 * `searchable` (liga a API do xterm que a busca usa para marcar as ocorrências; os terminais sempre a têm),
 * `links` (trechos clicáveis de cada linha, como stack traces), `onTerminal` (o xterm aberto, para a
 * busca) e `transform` (cria, ao montar, quem transforma a saída antes do xterm). Sem `transform`, os bytes vão direto.
 *
 * Um terminal (sem `url`) tem as próprias teclas: a busca e o limpar do catálogo (`terminal.*`) e, com `agent` (a TUI
 * de um agent), Shift+Enter para quebrar a linha.
 */
export function TerminalScreen({
  id,
  agent = false,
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
  agent?: boolean;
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
  const box = useRef<HTMLDivElement>(null);
  const qc = useQueryClient();
  const [error, setError] = useState<string>();
  const termRef = useRef<Terminal>(null);
  const refit = useRef<() => void>(null);
  const root = useRef<HTMLDivElement>(null);
  const [opened, setOpened] = useState<Terminal>();
  const [searching, setSearching] = useState(false);
  const search = useRef<HTMLInputElement>(null);
  const interactive = !url;
  const settings = useUserSettings();
  const fullBleed = settings.terminalFullBleed;
  const gpu = settings.terminalGpu;
  const inputLabel = t("terminal.input");
  const revalidate = useEffectEvent(() => void qc.invalidateQueries({ queryKey }));
  const shouldFocus = useEffectEvent(() => autoFocus);
  const linkFinder = useEffectEvent(() => links);
  const findLinks = useEffectEvent((line: string) => links?.(line) ?? []);
  const announce = useEffectEvent((term: Terminal | undefined) => {
    setOpened(term);
    onTerminal?.(term);
  });
  const proposedApi = useEffectEvent(() => searchable || interactive);
  const isAgent = useEffectEvent(() => agent);
  const canClear = useEffectEvent(() => !agent && termRef.current?.buffer.active.type === "normal");
  const copy = useEffectEvent(async (text: string) => {
    try {
      await navigator.clipboard.writeText(text);
      return true;
    } catch (e) {
      toast.error(t("terminal.copyError"), { description: String(e) });
      return false;
    }
  });
  const makeTransform = useEffectEvent((write: (text: string) => void) => transform?.(write));
  const updateLabels = useEffectEvent(() => {
    termRef.current?.element?.setAttribute("aria-label", label);
    termRef.current?.textarea?.setAttribute("aria-label", inputLabel);
  });

  useEffect(() => updateLabels(), [label, inputLabel]);

  // Trocar o tema ou a fonte repinta a tela aberta, sem refazer a conexão nem receber o scrollback de novo.
  const appearance = useSyncExternalStore(subscribeAppearance, currentAppearance);
  // O terminal sai do zoom do CSS, que erraria a seleção com o mouse: nele, muda o tamanho da letra.
  const zoom = useSurroundingZoom();
  const look = `${appearance}|${zoom}`;
  const drawn = useRef(look);
  useEffect(() => {
    if (drawn.current === look) return;
    drawn.current = look;
    const el = host.current;
    // Ainda abrindo: o xterm nasce já com a aparência nova.
    if (!el || !termRef.current) return;
    const theme = themeFrom(el);
    termRef.current.options.theme = theme;
    box.current!.style.backgroundColor = theme.background ?? "";
    const { fontFamily, fontSize } = fontOf(el);
    let stale = false;
    void document.fonts.load(`${fontSize}px ${fontFamily}`).catch(() => {}).then(() => {
      const term = termRef.current;
      if (stale || !term) return;
      term.options.fontFamily = fontFamily;
      term.options.fontSize = fontSize;
      refit.current?.();
    });
    return () => void (stale = true);
  }, [look]);

  useEffect(() => {
    if (!interactive || !root.current) return;
    return registerTerminal(root.current, {
      find: () => {
        setSearching(true);
        requestAnimationFrame(() => {
          search.current?.focus();
          search.current?.select();
        });
      },
      // Uma TUI (a do agent ou um editor) redesenha por cima do que ela acha que está na tela: apagar por baixo a
      // deixaria quebrada até o próximo redimensionamento.
      clear: () => {
        if (canClear()) termRef.current?.clear();
      },
      canClear: () => canClear(),
    });
  }, [interactive]);

  useEffect(() => {
    const el = host.current!;
    let disposed = false;
    let exited = false;
    let socket: WebSocket | undefined;
    let retry: number | undefined;
    let term: Terminal | undefined;
    let output: OutputTransform | undefined;
    let stopGpu: (() => void) | undefined;
    const fit = new FitAddon();
    // Com a aba escondida (`display: none`) o FitAddon mediria uma tela mínima e encolheria o PTY: espera ela aparecer.
    const fitVisible = () => {
      if (el.getClientRects().length) fit.fit();
    };
    let fitTimer: number | undefined;
    const resize = new ResizeObserver(() => {
      clearTimeout(fitTimer);
      fitTimer = window.setTimeout(() => {
        if (!disposed) fitVisible();
      }, 80);
    });
    const encoder = new TextEncoder();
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
        term?.reset();
        output?.reset();
        sendSize();
      };
      ws.onmessage = (event: MessageEvent<ArrayBuffer | string>) => {
        if (typeof event.data !== "string") {
          if (output) output.write(new Uint8Array(event.data));
          else term?.write(new Uint8Array(event.data));
          return;
        }
        const message = JSON.parse(event.data) as { type: string; code?: number };
        if (message.type === "exit") {
          exited = true;
          output?.flush();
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

    const { fontFamily, fontSize } = fontOf(el);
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
        if (gpu) stopGpu = enableWebgl(term);
        termRef.current = term;
        const opened = term;
        output = makeTransform((text) => opened.write(text));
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
        opened.attachCustomKeyEventHandler((event) => handleTerminalKey(event, opened, {
          copy,
          // ESC + Enter (o Alt+Enter dos terminais) quebra a linha nas TUIs dos agents.
          newline: !url && isAgent() ? () => opened.input("\x1b\r") : undefined,
          // Logs de serviço usam `url` e são só leitura: não colam no fluxo.
          paste: url ? undefined : () => {
            void navigator.clipboard?.readText().then(
              (text) => { if (text) opened.paste(text); },
              (e) => toast.error(t("terminal.pasteError"), { description: String(e) }),
            );
          },
        }));
        refit.current = fitVisible;
        fitVisible();
        resize.observe(el);
        term.onData((data) => send(encoder.encode(data)));
        // Relatórios de mouse fora do UTF-8 chegam como string de bytes.
        term.onBinary((data) => send(Uint8Array.from(data, (c) => c.charCodeAt(0))));
        term.onResize(sendSize);
        if (shouldFocus()) term.focus();
        connect();
      })
      .catch((e: Error) => setError(e.message));

    return () => {
      disposed = true;
      resize.disconnect();
      clearTimeout(fitTimer);
      clearTimeout(retry);
      socket?.close();
      output?.dispose();
      termRef.current = null;
      refit.current = null;
      stopGpu?.();
      if (term) announce(undefined);
      term?.dispose();
    };
  }, [id, url, onExit, gpu]);

  if (error) {
    return (
      <p role="alert" className="text-failed p-8 text-sm">
        {t("terminal.initError", { error })}
      </p>
    );
  }
  // O FitAddon mede o pai da tela, por isso o espaçamento fica acima dele.
  return (
    <div
      ref={root}
      data-scope={interactive ? TERMINAL_SCOPE : undefined}
      data-terminal={interactive ? id : undefined}
      className={cx("av-own-zoom flex min-h-0 min-w-0 flex-col overflow-hidden", !fullBleed && "px-3 py-2")}
    >
      {interactive && searching && (
        <div className={cx("shrink-0", fullBleed ? "px-2 py-1" : "pb-2")}>
          <TerminalSearch
            label={t("terminal.find")}
            term={opened}
            inputRef={search}
            onClose={() => {
              setSearching(false);
              termRef.current?.focus();
            }}
          />
        </div>
      )}
      <div
        ref={box}
        className={cx("min-h-0 w-full flex-1 overflow-hidden p-2", !fullBleed && "rounded-lg")}
      >
        <div ref={host} aria-label={label} className="size-full" />
      </div>
    </div>
  );
}

function fontOf(el: HTMLElement) {
  const style = getComputedStyle(el);
  return {
    fontFamily: `${style.getPropertyValue("--ui-font-mono").trim() || "monospace"}, ${NERD_FONTS}`,
    fontSize: Math.round((parseFloat(style.getPropertyValue("--av-code-font-size")) || 13) * (parseFloat(style.getPropertyValue("--av-pane-zoom")) || 1)),
  };
}

// O renderizador padrão (DOM) é bem mais lento no WebKitGTK; sem WebGL2 ele continua valendo.
function enableWebgl(term: Terminal): () => void {
  let webgl: WebglAddon;
  try {
    webgl = new WebglAddon();
    webgl.onContextLoss(() => webgl.dispose());
    term.loadAddon(webgl);
  } catch {
    // Fica no renderizador padrão.
    return () => {};
  }
  // Os glifos ficam numa textura da GPU, desenhados uma vez. Uma fonte (ou um peso dela) que chega depois deixava
  // letras em branco nessa textura até o terminal ser refeito: a cada fonte carregada, ela é redesenhada.
  const redraw = () => webgl.clearTextureAtlas();
  document.fonts.addEventListener("loadingdone", redraw);
  return () => document.fonts.removeEventListener("loadingdone", redraw);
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
  const defined = getComputedStyle(document.documentElement);
  // `bright-red` no tema, `brightRed` no xterm.
  const own = TERMINAL_COLORS.flatMap((name) => defined.getPropertyValue(ansiVar(name)) ? [[name.replace(/-(\w)/, (_, letter: string) => letter.toUpperCase()), colors.resolve(ansiVar(name)).css]] : []);
  colors.done();
  return {
    ...(background.luminance < 128 ? DARK_ANSI : LIGHT_ANSI),
    ...Object.fromEntries(own),
    background: background.css,
    foreground,
    cursor: accent,
    cursorAccent: background.css,
    selectionBackground: accent,
    selectionForeground: background.css,
  };
}
