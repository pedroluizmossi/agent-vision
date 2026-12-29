import { useContext, useEffect, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Maximize2Icon, Minimize2Icon, PanelRightOpenIcon, RefreshCwIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { api } from "@/api";
import { useAppearance } from "@/components/json-render/use-appearance";
import { ComposeContext } from "@/components/PluginCompose";
import { cx } from "@/lib/cx";
import { externalHttpsUrl, openExternal } from "@/lib/links";
import {
  consumePendingSidePanelPayload,
  getActiveCompose,
  openMcpAppInSidePanel,
  resultItem,
  subscribeMcpAppUpdates,
} from "@/lib/mcp-apps";

const TOKENS = [
  "background",
  "foreground",
  "muted",
  "muted-foreground",
  "border",
  "primary",
  "primary-foreground",
  "destructive",
  "radius",
];

const DEFAULT_HEIGHT = 480;
const MIN_HEIGHT = 48;
const MAX_HEIGHT = 1200;

function readTheme(appearance: string) {
  const style = getComputedStyle(document.documentElement);
  const tokens = Object.fromEntries(
    TOKENS.map((name) => [`--ui-${name}`, style.getPropertyValue(`--ui-${name}`).trim()]),
  );
  return {
    tokens,
    scheme: appearance.startsWith("dark") ? ("dark" as const) : ("light" as const),
    font: style.fontFamily,
  };
}

export interface McpAppHostProps {
  kind: "plugin" | "connection";
  sourceId: string;
  uri: string;
  title?: string;
  height?: number;
  fullBleed?: boolean;
  projectId?: string;
  toolInput?: Record<string, unknown>;
  toolResult?: Record<string, unknown>;
}

/**
 * Hospedeiro isolado de MCP Apps (`ui://`).
 *
 * O HTML roda em `/api/mcp-app-frame` (`sandbox="allow-scripts"`, origem opaca, sem rede e sem
 * acesso a `window.__TAURI__` ou ao token mestre). Toda chamada `tools/call` passa pelo host e vai
 * estritamente para a mesma fonte (`plugin` ou `connection`) que serviu o recurso.
 */
export function McpAppHost({
  kind,
  sourceId,
  uri,
  title,
  height,
  fullBleed = false,
  projectId,
  toolInput,
  toolResult,
}: McpAppHostProps) {
  const { t, i18n } = useTranslation();
  const appearance = useAppearance();
  const localCompose = useContext(ComposeContext);
  const frameRef = useRef<HTMLIFrameElement>(null);
  const [frameReady, setFrameReady] = useState(false);
  const [mounted, setMounted] = useState(false);
  const [initialized, setInitialized] = useState(false);
  const [frameError, setFrameError] = useState<string | null>(null);
  const [dynamicHeight, setDynamicHeight] = useState<number | null>(null);
  const [fullscreen, setFullscreen] = useState(false);
  const [pendingMessage, setPendingMessage] = useState<string | null>(null);
  const [pendingLink, setPendingLink] = useState<string | null>(null);
  const [reloadNonce, setReloadNonce] = useState(0);

  const resource = useQuery({
    queryKey: ["mcp-app-resource", kind, sourceId, uri, reloadNonce],
    queryFn: () => api.mcpAppResource(kind, sourceId, uri),
    staleTime: 60_000,
    retry: false,
  });

  // Outro recurso é outro iframe: nada do anterior vale para ele.
  const frameKey = `${kind}:${sourceId}:${uri}:${reloadNonce}`;
  useEffect(() => {
    setFrameReady(false);
    setMounted(false);
    setInitialized(false);
    setFrameError(null);
    setDynamicHeight(null);
    setPendingMessage(null);
    setPendingLink(null);
  }, [frameKey]);

  // Entrega o HTML e o tema quando a casca sinaliza `ready`
  useEffect(() => {
    if (!frameReady || !resource.data?.html) return;
    frameRef.current?.contentWindow?.postMessage(
      { __av_mcp_boot: { html: resource.data.html, theme: readTheme(appearance) } },
      "*",
    );
  }, [frameReady, resource.data?.html, appearance]);

  // Atualiza tema dinamicamente quando a aparência muda
  useEffect(() => {
    if (!mounted) return;
    const theme = readTheme(appearance);
    frameRef.current?.contentWindow?.postMessage({ __av_mcp_boot: { theme } }, "*");
    if (initialized) {
      frameRef.current?.contentWindow?.postMessage(
        {
          jsonrpc: "2.0",
          method: "ui/notifications/host-context-changed",
          params: {
            theme: theme.scheme,
            styles: { variables: theme.tokens },
            locale: i18n.language,
            projectId: projectId ?? null,
            displayMode: fullscreen ? "fullscreen" : fullBleed ? "panel" : "inline",
          },
        },
        "*",
      );
    }
  }, [appearance, mounted, initialized, fullscreen, fullBleed, i18n.language, projectId]);

  // Repassa tool-input / tool-result após o app concluir `ui/notifications/initialized`. Pelo conteúdo, e não pela identidade: a
  // conversa se redesenha a cada pedaço de texto, e entregar de novo apagaria o que o usuário está editando no app.
  const inputKey = toolInput && JSON.stringify(toolInput);
  const resultKey = toolResult && JSON.stringify(toolResult);
  useEffect(() => {
    if (!initialized) return;
    const win = frameRef.current?.contentWindow;
    if (!win) return;
    if (inputKey) {
      win.postMessage(
        { jsonrpc: "2.0", method: "ui/notifications/tool-input", params: { arguments: JSON.parse(inputKey) } },
        "*",
      );
    }
    const effectiveResult = (resultKey ? JSON.parse(resultKey) as Record<string, unknown> : undefined) ?? (fullBleed && kind === "plugin" ? consumePendingSidePanelPayload(sourceId) : undefined);
    if (effectiveResult) {
      win.postMessage(
        { jsonrpc: "2.0", method: "ui/notifications/tool-result", params: effectiveResult },
        "*",
      );
    }
  }, [initialized, inputKey, resultKey, fullBleed, kind, sourceId]);

  // Um agent terminou uma chamada desta fonte: o painel mostra o item dela, e um cartão da conversa só se atualiza com o seu.
  const item = resultItem(toolResult);
  useEffect(() => {
    if (!initialized) return;
    return subscribeMcpAppUpdates(kind, sourceId, {
      panel: fullBleed,
      item,
      deliver: (payload) => frameRef.current?.contentWindow?.postMessage(
        { jsonrpc: "2.0", method: "ui/notifications/tool-result", params: payload },
        "*",
      ),
    });
  }, [initialized, kind, sourceId, fullBleed, item]);

  // Ponte JSON-RPC MCP Apps (iframe ↔ host)
  useEffect(() => {
    const onMessage = (event: MessageEvent) => {
      const win = frameRef.current?.contentWindow;
      if (!win || event.source !== win) return;
      const data = event.data as Record<string, unknown> | null;
      if (!data || typeof data !== "object") return;

      // Mensagens de ciclo de vida da casca isolada
      const frame = data.__av_mcp_frame as { ready?: boolean; mounted?: boolean; error?: string } | undefined;
      if (frame) {
        if (frame.ready) setFrameReady(true);
        if (frame.mounted) setMounted(true);
        if (typeof frame.error === "string") setFrameError(frame.error.slice(0, 300));
        return;
      }

      if (data.jsonrpc !== "2.0" || typeof data.method !== "string") return;
      const id = data.id;
      const method = data.method;
      const params = (data.params && typeof data.params === "object" ? data.params : {}) as Record<string, unknown>;

      const reply = (result: unknown) => {
        if (id !== undefined) win.postMessage({ jsonrpc: "2.0", id, result }, "*");
      };
      const fail = (code: number, message: string) => {
        if (id !== undefined) win.postMessage({ jsonrpc: "2.0", id, error: { code, message } }, "*");
      };

      if (method === "ui/initialize") {
        const theme = readTheme(appearance);
        reply({
          protocolVersion: "2025-11-21",
          hostInfo: { name: "agent-vision", version: "1.0.0" },
          hostCapabilities: { serverTools: {}, openLinks: {} },
          hostContext: {
            theme: theme.scheme,
            locale: i18n.language,
            projectId: projectId ?? null,
            displayMode: fullscreen ? "fullscreen" : fullBleed ? "panel" : "inline",
            availableDisplayModes: ["inline", "panel", "fullscreen"],
            styles: { variables: theme.tokens },
          },
        });
        return;
      }

      if (method === "ui/notifications/initialized") {
        setInitialized(true);
        return;
      }

      if (method === "ui/notifications/size-changed" || method === "ui/size-change") {
        const h = Number(params.height);
        if (Number.isFinite(h) && h > 0) {
          setDynamicHeight(Math.min(MAX_HEIGHT, Math.max(MIN_HEIGHT, Math.ceil(h))));
        }
        return;
      }

      if (method === "ui/request-display-mode") {
        const mode = params.mode;
        if (mode === "fullscreen") setFullscreen(true);
        else if (mode === "inline" || mode === "panel") setFullscreen(false);
        reply({ mode: mode === "fullscreen" ? "fullscreen" : fullBleed ? "panel" : "inline" });
        return;
      }

      if (method === "tools/call") {
        const toolName = typeof params.name === "string" ? params.name : "";
        const args = (params.arguments && typeof params.arguments === "object"
          ? params.arguments
          : {}) as Record<string, unknown>;
        if (!toolName) {
          fail(-32602, "nome de ferramenta ausente");
          return;
        }
        api
          .mcpAppCall(kind, sourceId, toolName, args, projectId)
          .then((res) => reply(res))
          .catch((err: unknown) => {
            fail(-32000, err instanceof Error ? err.message : String(err));
          });
        return;
      }

      if (method === "ui/message") {
        // Nunca envia mensagem automaticamente sem clique do usuário.
        const text =
          typeof params.text === "string"
            ? params.text
            : Array.isArray(params.content)
              ? params.content
                  .map((c: unknown) => (c && typeof c === "object" && "text" in c ? String((c as { text: unknown }).text) : ""))
                  .join("\n")
              : "";
        if (text.trim()) setPendingMessage(text.trim().slice(0, 4000));
        reply({ accepted: true });
        return;
      }

      if (method === "ui/open-link") {
        const url = typeof params.url === "string" ? params.url : "";
        if (url.length <= 2048 && externalHttpsUrl(url)) {
          // O app não tem rede: aberto sem o clique do usuário, o endereço levaria dados para fora.
          setPendingLink(url);
          reply({ accepted: true });
        } else {
          fail(-32602, "apenas links https:// são permitidos");
        }
        return;
      }

      if (id !== undefined) {
        fail(-32601, `método não suportado: ${method}`);
      }
    };

    window.addEventListener("message", onMessage);
    return () => window.removeEventListener("message", onMessage);
  }, [appearance, fullBleed, fullscreen, i18n.language, kind, projectId, sourceId]);

  if (resource.isPending) {
    return <p className="p-4 text-sm text-muted-fg">{t("router.loadingScreen")}</p>;
  }
  if (resource.isError) {
    return (
      <div className="flex items-center justify-between gap-3 rounded-md border border-line p-3 text-sm">
        <p className="text-failed wrap-anywhere">{resource.error.message}</p>
        <Button aria-label={t("plugins.mcpApp.reload")} onClick={() => setReloadNonce((n) => n + 1)}>
          <RefreshCwIcon aria-hidden className="size-4" />
        </Button>
      </div>
    );
  }

  const label = title || uri;
  const computedHeight = fullBleed || fullscreen ? undefined : (dynamicHeight ?? height ?? DEFAULT_HEIGHT);

  const shell = (
    <div
      className={cx(
        "flex min-h-0 min-w-0 flex-col bg-bg",
        fullscreen && "fixed inset-0 z-50",
        !fullscreen && fullBleed && "h-full flex-1",
        !fullscreen && !fullBleed && "overflow-hidden rounded-md border border-line",
      )}
    >
      {(!fullBleed || fullscreen) && (
        <div className="flex items-center justify-between gap-2 border-b border-line bg-muted/40 px-3 py-1.5 text-xs">
          <span className="truncate font-medium text-muted-fg">{label}</span>
          <div className="flex items-center gap-1">
            {kind === "plugin" && !fullBleed && !fullscreen && (
              <Button
                aria-label={t("plugins.mcpApp.openInSidePanel")}
                title={t("plugins.mcpApp.openInSidePanel")}
                onClick={() => openMcpAppInSidePanel(sourceId, toolResult)}
              >
                <PanelRightOpenIcon aria-hidden className="size-3.5" />
              </Button>
            )}
            <Button
              aria-label={t("plugins.mcpApp.reload")}
              onClick={() => setReloadNonce((n) => n + 1)}
            >
              <RefreshCwIcon aria-hidden className="size-3.5" />
            </Button>
            <Button
              aria-label={fullscreen ? t("plugins.mcpApp.exitFullscreen") : t("plugins.mcpApp.fullscreen")}
              onClick={() => setFullscreen((v) => !v)}
            >
              {fullscreen ? <Minimize2Icon aria-hidden className="size-3.5" /> : <Maximize2Icon aria-hidden className="size-3.5" />}
            </Button>
          </div>
        </div>
      )}
      <iframe
        key={frameKey}
        ref={frameRef}
        title={label}
        sandbox="allow-scripts"
        src={api.mcpAppFrame()}
        referrerPolicy="no-referrer"
        className={cx("block w-full border-0", (fullBleed || fullscreen) && "min-h-0 flex-1")}
        style={computedHeight ? { height: computedHeight } : undefined}
      />
      {pendingMessage && (
        <div className="flex items-center justify-between gap-2 border-t border-line bg-muted/60 px-3 py-2 text-xs">
          <span className="min-w-0 flex-1 truncate">{pendingMessage}</span>
          <div className="flex shrink-0 items-center gap-1">
            {(localCompose ?? getActiveCompose()) && (
              <Button
                className="bg-primary text-primary-fg"
                onClick={() => {
                  (localCompose ?? getActiveCompose())?.insert(pendingMessage);
                  setPendingMessage(null);
                }}
              >
                {t("plugins.insertDraft")}
              </Button>
            )}
            <Button
              onClick={() => {
                void navigator.clipboard?.writeText(pendingMessage);
                setPendingMessage(null);
              }}
            >
              {t("plugins.mcpApp.copy")}
            </Button>
            <Button onClick={() => setPendingMessage(null)}>{t("plugins.mcpApp.dismiss")}</Button>
          </div>
        </div>
      )}
      {pendingLink && (
        <div className="flex items-center justify-between gap-2 border-t border-line bg-muted/60 px-3 py-2 text-xs">
          <span className="min-w-0 flex-1 wrap-anywhere">{t("plugins.mcpApp.linkAsk", { url: pendingLink })}</span>
          <div className="flex shrink-0 items-center gap-1">
            <Button onClick={() => { void openExternal(pendingLink); setPendingLink(null); }}>{t("plugins.mcpApp.openLink")}</Button>
            <Button onClick={() => setPendingLink(null)}>{t("plugins.mcpApp.dismiss")}</Button>
          </div>
        </div>
      )}
      {frameError && (
        <p role="alert" className="border-t border-line px-3 py-1.5 text-xs text-failed wrap-anywhere">
          {frameError}
        </p>
      )}
    </div>
  );

  return shell;
}

export default McpAppHost;
