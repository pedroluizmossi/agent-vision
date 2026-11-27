import { useEffect, useEffectEvent, useRef, useState, useSyncExternalStore } from "react";
import { useTranslation } from "react-i18next";
import { RotateCcwIcon, SquareTerminalIcon, XIcon } from "lucide-react";
import { Terminal, type ITheme } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { WebglAddon } from "@xterm/addon-webgl";
import "@xterm/xterm/css/xterm.css";
import { Button } from "@ui-sdk/react/button";
import { toast } from "@ui-sdk/react/toast";
import { useNavigate } from "@tanstack/react-router";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api, AGENT_LABEL, type TerminalInfo } from "@/api";
import { AgentChip } from "@/components/StatusBadge";
import { colorResolver, currentAppearance, subscribeAppearance } from "@/lib/appearance";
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
  const label = terminal.agent ? t("terminal.title", { agent: AGENT_LABEL[terminal.agent] }) : t("terminal.shellTitle");

  return (
    <section
      aria-labelledby="terminal-title"
      className="grid min-h-0 min-w-0 grid-rows-[max-content_minmax(0,1fr)]"
    >
      <header className="border-line flex flex-wrap items-center gap-x-4 gap-y-2 border-b px-4 py-3 md:px-8">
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
                    reopen.mutateAsync({ agent: terminal.agent, cwd: terminal.cwd, session_id: terminal.session_id }),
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
            onClick={() =>
              close
                .mutateAsync(terminal.id)
                .then(() => navigate({ to: "/", search: (s) => s }))
                .catch((e: Error) => toast.error(t("terminal.closeError"), { description: e.message }))
            }
          >
            <XIcon /> {t("terminal.close")}
          </Button>
        </div>
      </header>
      <TerminalScreen key={appearance} id={terminal.id} label={label} onExit={setExitCode} />
    </section>
  );
}

export function TerminalScreen({
  id,
  label,
  onExit,
}: {
  id: string;
  label: string;
  onExit: (code: number) => void;
}) {
  const { t } = useTranslation();
  const host = useRef<HTMLDivElement>(null);
  const qc = useQueryClient();
  const [error, setError] = useState<string>();
  const termRef = useRef<Terminal>(null);
  const inputLabel = t("terminal.input");
  const updateLabels = useEffectEvent(() => {
    termRef.current?.element?.setAttribute("aria-label", label);
    termRef.current?.textarea?.setAttribute("aria-label", inputLabel);
  });

  useEffect(() => updateLabels(), [label, inputLabel]);

  useEffect(() => {
    const el = host.current!;
    let disposed = false;
    let exited = false;
    let socket: WebSocket | undefined;
    let retry: number | undefined;
    let term: Terminal | undefined;
    const fit = new FitAddon();
    const resize = new ResizeObserver(() => fit.fit());
    const encoder = new TextEncoder();

    const send = (data: string | Uint8Array<ArrayBuffer>) => {
      if (socket?.readyState === WebSocket.OPEN) socket.send(data);
    };
    const sendSize = () =>
      term && send(JSON.stringify({ type: "resize", cols: term.cols, rows: term.rows }));

    const connect = () => {
      const ws = new WebSocket(api.terminalWsUrl(id));
      ws.binaryType = "arraybuffer";
      socket = ws;
      ws.onopen = () => {
        // O daemon reenvia o scrollback inteiro a cada conexão.
        term?.reset();
        sendSize();
      };
      ws.onmessage = (event: MessageEvent<ArrayBuffer | string>) => {
        if (typeof event.data !== "string") {
          term?.write(new Uint8Array(event.data));
          return;
        }
        const message = JSON.parse(event.data) as { type: string; code?: number };
        if (message.type === "exit") {
          exited = true;
          onExit(message.code ?? -1);
          void qc.invalidateQueries({ queryKey: terminalsQuery.queryKey });
        }
      };
      ws.onclose = () => {
        if (disposed || exited) return;
        // Se o terminal sumiu do daemon, a página sai desta tela ao revalidar a lista.
        void qc.invalidateQueries({ queryKey: terminalsQuery.queryKey });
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
        term = new Terminal({
          fontFamily,
          fontSize,
          cursorBlink: true,
          scrollback: 10_000,
          theme: themeFrom(el),
        });
        term.loadAddon(fit);
        term.open(el);
        enableWebgl(term);
        termRef.current = term;
        updateLabels();
        fit.fit();
        resize.observe(el);
        term.onData((data) => send(encoder.encode(data)));
        // Relatórios de mouse fora do UTF-8 chegam como string de bytes.
        term.onBinary((data) => send(Uint8Array.from(data, (c) => c.charCodeAt(0))));
        term.onResize(sendSize);
        term.focus();
        connect();
      })
      .catch((e: Error) => setError(e.message));

    return () => {
      disposed = true;
      resize.disconnect();
      clearTimeout(retry);
      socket?.close();
      termRef.current = null;
      term?.dispose();
    };
  }, [id, onExit, qc]);

  if (error) {
    return (
      <p role="alert" className="text-failed p-8 text-sm">
        {t("terminal.initError", { error })}
      </p>
    );
  }
  // O FitAddon mede o pai da tela; o espaçamento fica um nível acima para não entrar na conta.
  return (
    <div className="min-h-0 min-w-0 overflow-hidden px-3 py-2">
      <div ref={host} aria-label={label} className="size-full" />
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
