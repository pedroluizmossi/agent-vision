import { useCallback, useContext, useEffect, useImperativeHandle, useLayoutEffect, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Maximize2Icon, Minimize2Icon, PanelRightOpenIcon, RefreshCwIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { copyText } from "@/components/menus/ActionMenu";
import { api } from "@/api";
import type { PanelFolder } from "@/lib/panel-folder";
import { frameFontCss } from "@/lib/frame-fonts";
import { useAppearance } from "@/components/json-render/use-appearance";
import { ComposeContext } from "@/components/PluginCompose";
import { cx } from "@/lib/cx";
import { externalHttpsUrl, openExternal } from "@/lib/links";
import { requestedKit, UnknownKitError, withPluginKit } from "@/lib/plugin-kit";
import {
  consumePendingSidePanelPayload,
  getActiveCompose,
  McpAppConversation,
  type McpAppControlRef,
  openMcpAppInSidePanel,
  resultItem,
  subscribeMcpAppUpdates,
  usePluginPanel,
} from "@/lib/mcp-apps";

const TOKENS = [
  "background",
  "foreground",
  "muted",
  "muted-foreground",
  "border",
  "input",
  "primary",
  "primary-foreground",
  "destructive",
  "ring",
  "radius",
];

/**
 * As variáveis que o MCP Apps define para o tema, tiradas dos nossos tokens. O SDK oficial recusa a conexão inteira por um nome fora
 * da lista dele: os `--ui-*` chegam só pela casca (`__av_mcp_boot.theme`).
 */
const STANDARD_VARIABLES: Record<string, string> = {
  "--color-background-primary": "--ui-background",
  "--color-background-secondary": "--ui-muted",
  "--color-background-inverse": "--ui-foreground",
  "--color-text-primary": "--ui-foreground",
  "--color-text-secondary": "--ui-muted-foreground",
  "--color-text-inverse": "--ui-background",
  "--color-text-danger": "--ui-destructive",
  "--color-border-primary": "--ui-border",
  "--color-border-danger": "--ui-destructive",
  "--color-ring-primary": "--ui-primary",
  "--border-radius-md": "--ui-radius",
};

/** O id do `ui/resource-teardown`, o único pedido que o hospedeiro faz ao app. */
const TEARDOWN_ID = "av-teardown";
/** Quanto o app tem para guardar o que falta. Quem não responde ainda ganha este tempo para o próprio salvamento automático. */
const TEARDOWN_MS = 1000;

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
    // Um `rem` do plugin vale o mesmo que um do app, e segue o tamanho da fonte das preferências.
    fontSize: style.fontSize,
  };
}

/** O que está em volta do painel. Só uma dica para o app: as chamadas dele seguem `projectId`. */
interface PanelScreen {
  projectId?: string;
  workspace?: { id: string; name: string; projects: string[] };
  folder?: PanelFolder;
  revision?: number;
}

/** O contexto no formato do MCP Apps: só nomes e modos da especificação; o que é nosso vai em campos extras, que ela permite. */
function hostContext(theme: ReturnType<typeof readTheme>, locale: string, projectId: string | undefined, panel: boolean, fullscreen: boolean, screen: PanelScreen = {}) {
  const variables = Object.fromEntries(
    Object.entries(STANDARD_VARIABLES).flatMap(([name, token]) => (theme.tokens[token] ? [[name, theme.tokens[token]]] : [])),
  );
  if (theme.font) variables["--font-sans"] = theme.font;
  return {
    theme: theme.scheme,
    locale,
    projectId: projectId ?? null,
    // O painel ocupa a janela dele inteira: para o app, é a tela cheia.
    displayMode: displayModeOf(panel, fullscreen),
    availableDisplayModes: panel ? ["fullscreen"] : ["inline", "fullscreen"],
    "agent-vision/panel": panel,
    ...(panel && { "agent-vision/screen-project": screen.projectId ?? null, "agent-vision/workspace": screen.workspace ?? null }),
    ...(panel && screen.folder !== undefined && { "agent-vision/folder": screen.folder }),
    ...(panel && screen.revision !== undefined && { "agent-vision/projects-revision": screen.revision }),
    styles: { variables },
  };
}

const displayModeOf = (panel: boolean, fullscreen: boolean) => (panel || fullscreen ? "fullscreen" : "inline");

const ZOOM_KEYS: Readonly<Record<string, true>> = { "=": true, "+": true, "-": true, "0": true };
const finite = (value: unknown): value is number => typeof value === "number" && Number.isFinite(value);
const flag = (value: unknown): value is boolean => typeof value === "boolean";

/** A mensagem vem de código não confiável: só passa o gesto de zoom bem formado, e o evento sintético segue para o `ZoomPane`. */
function zoomWheelFrom(raw: unknown, frame: HTMLIFrameElement): WheelEvent | null {
  if (!raw || typeof raw !== "object") return null;
  const d = raw as Record<string, unknown>;
  if (!finite(d.deltaX) || !finite(d.deltaY) || !finite(d.deltaMode)) return null;
  if (!flag(d.ctrlKey) || !flag(d.metaKey) || !flag(d.shiftKey) || !flag(d.altKey)) return null;
  if (!d.ctrlKey && !d.metaKey) return null;
  const rect = frame.getBoundingClientRect();
  return new WheelEvent("wheel", {
    deltaX: d.deltaX, deltaY: d.deltaY, deltaMode: d.deltaMode,
    ctrlKey: d.ctrlKey, metaKey: d.metaKey, shiftKey: d.shiftKey, altKey: d.altKey,
    clientX: rect.left + rect.width / 2, clientY: rect.top + rect.height / 2,
    bubbles: true, cancelable: true,
  });
}

function zoomKeyFrom(raw: unknown): KeyboardEvent | null {
  if (!raw || typeof raw !== "object") return null;
  const d = raw as Record<string, unknown>;
  if (typeof d.key !== "string" || ZOOM_KEYS[d.key] !== true) return null;
  if (typeof d.code !== "string" || d.code.length > 32) return null;
  if (!flag(d.ctrlKey) || !flag(d.metaKey) || !flag(d.shiftKey)) return null;
  if (!d.ctrlKey && !d.metaKey) return null;
  return new KeyboardEvent("keydown", {
    key: d.key, code: d.code,
    ctrlKey: d.ctrlKey, metaKey: d.metaKey, shiftKey: d.shiftKey,
    bubbles: true, cancelable: true,
  });
}

/** O texto de um `ui/message`: `content` em lista, como na especificação, ou um bloco só. */
function messageText(params: Record<string, unknown>): string {
  if (typeof params.text === "string") return params.text.trim();
  const blocks: unknown[] = Array.isArray(params.content) ? params.content : [params.content];
  return blocks
    .map((block) => (block && typeof block === "object" && "text" in block && typeof block.text === "string" ? block.text : ""))
    .filter(Boolean)
    .join("\n")
    .trim();
}

/** O arquivo que o painel pede: aberto no app, no modo pedido, ou no editor externo do usuário. */
export interface OpenFileRequest {
  projectId: string;
  path: string;
  mode: "view" | "diff" | "external";
  line?: number;
}

function openFileRequest(params: unknown): OpenFileRequest | null {
  const { projectId, path, mode, line } = (params ?? {}) as Record<string, unknown>;
  if (typeof projectId !== "string" || typeof path !== "string" || path.length > 4096) return null;
  if (mode !== "view" && mode !== "diff" && mode !== "external") return null;
  // Sem caminho, o editor externo abre o projeto.
  if (path ? path.split("/").some((part) => !part || part === "." || part === "..") : mode !== "external") return null;
  return { projectId, path, mode, line: typeof line === "number" && line > 0 ? Math.floor(line) : undefined };
}

export interface McpAppHostProps {
  kind: "plugin" | "connection";
  sourceId: string;
  uri: string;
  title?: string;
  height?: number;
  fullBleed?: boolean;
  projectId?: string;
  /** O projeto da tela ao lado do painel. Só uma dica para o app: as chamadas dele seguem `projectId`. */
  screenProjectId?: string;
  /** O espaço de trabalho escolhido no topo e os projetos dele, também só como dica. Mantenha a identidade enquanto nada muda. */
  screenWorkspace?: PanelScreen["workspace"];
  /** A escolha em comum dos painéis de arquivos; sem ela, ninguém escolheu ainda. */
  screenFolder?: PanelFolder;
  /** Muda quando um projeto ou um espaço de trabalho muda: o painel relê os dele. */
  projectsRevision?: number;
  /** O painel mudou a escolha em comum (`ui/notifications/agent-vision/folder`). */
  onFolder?: (folder: unknown) => void;
  /** Abre um arquivo de um projeto a pedido do painel (`ui/notifications/agent-vision/open-file`). */
  onOpenFile?: (request: OpenFileRequest) => void;
  /** Pede ao usuário um projeto novo a pedido do painel (`ui/agent-vision/add-project`); `null` se ele desistir. */
  onAddProject?: () => Promise<string | null>;
  /** Abre o editor de um espaço de trabalho, ou de um novo sem o id (`ui/agent-vision/edit-workspace`); `null` se nada foi salvo. */
  onEditWorkspace?: (workspaceId?: string) => Promise<string | null>;
  toolInput?: Record<string, unknown>;
  toolResult?: Record<string, unknown>;
  /** Um cartão da conversa: a tarefa dela e por onde a conversa fala com ele antes de mudá-lo de lugar. */
  taskId?: string;
  control?: McpAppControlRef;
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
  screenProjectId,
  screenWorkspace,
  screenFolder,
  projectsRevision,
  onFolder,
  onOpenFile,
  onAddProject,
  onEditWorkspace,
  toolInput,
  toolResult,
  taskId,
  control,
}: McpAppHostProps) {
  const { t, i18n } = useTranslation();
  const appearance = useAppearance();
  const localCompose = useContext(ComposeContext);
  const conversation = useContext(McpAppConversation);
  // Um cartão só escreve no rascunho da própria conversa, mesmo com outra aberta ao lado.
  const compose = () => localCompose ?? (control ? conversation?.compose ?? null : getActiveCompose());
  const frameRef = useRef<HTMLIFrameElement>(null);
  // Quantas vezes a casca abriu: um app que se recarrega abre outra, vazia, e recebe tudo de novo.
  const [boot, setBoot] = useState(0);
  const [mounted, setMounted] = useState(false);
  const [initialized, setInitialized] = useState(false);
  const [frameError, setFrameError] = useState<string | null>(null);
  const [dynamicHeight, setDynamicHeight] = useState<number | null>(null);
  const [fullscreen, setFullscreen] = useState(false);
  const [pendingMessage, setPendingMessage] = useState<string | null>(null);
  const [pendingLink, setPendingLink] = useState<string | null>(null);
  const [pendingFullscreen, setPendingFullscreen] = useState(false);
  const [reloadNonce, setReloadNonce] = useState(0);
  // O item que o app do painel diz mostrar (`ui/notifications/agent-vision/item`), para a conversa saber se ele já está à vista.
  const [panelItem, setPanelItem] = useState<string>();
  usePluginPanel(fullBleed && kind === "plugin" ? sourceId : undefined, panelItem);

  const resource = useQuery({
    queryKey: ["mcp-app-resource", kind, sourceId, uri, reloadNonce],
    queryFn: () => api.mcpAppResource(kind, sourceId, uri),
    staleTime: 60_000,
    retry: false,
  });

  // Outro recurso é outro iframe: nada do anterior vale para ele.
  const frameKey = `${kind}:${sourceId}:${uri}:${reloadNonce}`;
  useEffect(() => {
    setBoot(0);
    setMounted(false);
    setInitialized(false);
    setFrameError(null);
    setDynamicHeight(null);
    setPendingMessage(null);
    setPendingLink(null);
    setPendingFullscreen(false);
  }, [frameKey]);

  // Entrega o HTML, com o kit se ele o pede, e o tema quando a casca sinaliza `ready`
  const html = resource.data?.html;
  // Lidos na hora da entrega: trocar o tema ou o idioma não manda a página inteira de novo.
  const latest = useRef({ appearance, t });
  useLayoutEffect(() => { latest.current = { appearance, t }; });
  useEffect(() => {
    if (!boot || !html) return;
    const deliver = (page: string) =>
      frameRef.current?.contentWindow?.postMessage({ __av_mcp_boot: { html: page, theme: readTheme(latest.current.appearance) } }, "*");
    const version = requestedKit(html);
    if (version === null) return deliver(html);
    let current = true;
    withPluginKit(html, version).then(
      (page) => { if (current) deliver(page); },
      (error: unknown) => {
        if (!current) return;
        setFrameError(error instanceof UnknownKitError ? latest.current.t("plugins.mcpApp.newerKit", { version: error.version }) : String(error));
      },
    );
    return () => { current = false; };
  }, [boot, html]);

  // Atualiza tema dinamicamente quando a aparência muda
  useEffect(() => {
    if (!mounted) return;
    const theme = readTheme(appearance);
    frameRef.current?.contentWindow?.postMessage({ __av_mcp_boot: { theme } }, "*");
    let current = true;
    void frameFontCss(theme.font).then((fontCss) => {
      if (current) frameRef.current?.contentWindow?.postMessage({ __av_mcp_boot: { theme: { fontCss } } }, "*");
    });
    if (initialized) {
      frameRef.current?.contentWindow?.postMessage(
        {
          jsonrpc: "2.0",
          method: "ui/notifications/host-context-changed",
          params: hostContext(theme, i18n.language, projectId, fullBleed, fullscreen, { projectId: screenProjectId, workspace: screenWorkspace, folder: screenFolder, revision: projectsRevision }),
        },
        "*",
      );
    }
    return () => {
      current = false;
    };
  }, [appearance, mounted, initialized, fullscreen, fullBleed, i18n.language, projectId, screenProjectId, screenWorkspace, screenFolder, projectsRevision]);

  // Repassa tool-input / tool-result após o app concluir `ui/notifications/initialized`. Pelo conteúdo, e não pela identidade: a
  // conversa se redesenha a cada pedaço de texto, e entregar de novo apagaria o que o usuário está editando no app.
  const inputKey = toolInput && JSON.stringify(toolInput);
  const resultKey = toolResult && JSON.stringify(toolResult);
  // O último resultado que chegou ao vivo: a conversa se redesenha com ele logo depois, e seria a segunda entrega.
  const live = useRef<string | undefined>(undefined);
  useEffect(() => {
    if (!initialized) return;
    const win = frameRef.current?.contentWindow;
    if (!win || (resultKey && live.current === resultKey)) return;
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
      taskId,
      uri,
      item,
      deliver: (payload) => {
        live.current = JSON.stringify(payload);
        frameRef.current?.contentWindow?.postMessage(
          { jsonrpc: "2.0", method: "ui/notifications/tool-result", params: payload },
          "*",
        );
      },
    });
  }, [initialized, kind, sourceId, fullBleed, taskId, uri, item]);

  // A despedida, uma por iframe: resolve com a resposta do app ou no fim do prazo.
  const leaving = useRef<{ promise: Promise<void>; done: () => void } | null>(null);
  const waitsUser = fullscreen || pendingMessage !== null || pendingLink !== null || pendingFullscreen;
  useImperativeHandle(control, () => ({
    inUse: () => waitsUser || (!!frameRef.current && document.activeElement === frameRef.current),
    teardown: () => {
      const win = frameRef.current?.contentWindow;
      if (!initialized || !win) return Promise.resolve();
      if (!leaving.current) {
        let done = () => {};
        const promise = new Promise<void>((resolve) => { done = resolve; });
        setTimeout(done, TEARDOWN_MS);
        leaving.current = { promise, done };
        win.postMessage({ jsonrpc: "2.0", id: TEARDOWN_ID, method: "ui/resource-teardown", params: {} }, "*");
      }
      return leaving.current.promise;
    },
  }), [initialized, waitsUser]);

  // Na camada de cima do navegador: dentro da conversa, `fixed` fica preso à caixa da mensagem (`content-visibility`), e levar o
  // iframe para outro lugar do DOM o recarregaria.
  const shellRef = useCallback((element: HTMLDivElement | null) => {
    if (element && fullscreen) element.showPopover?.();
  }, [fullscreen]);

  // Ponte JSON-RPC MCP Apps (iframe ↔ host)
  useEffect(() => {
    const onMessage = (event: MessageEvent) => {
      const el = frameRef.current;
      const win = el?.contentWindow;
      if (!el || !win || event.source !== win) return;
      const data = event.data as Record<string, unknown> | null;
      if (!data || typeof data !== "object") return;

      // Mensagens de ciclo de vida da casca isolada
      const frame = data.__av_mcp_frame as { ready?: boolean; mounted?: boolean; error?: string; zoomWheel?: unknown; zoomKey?: unknown } | undefined;
      if (frame) {
        if (frame.ready) {
          setBoot((n) => n + 1);
          setMounted(false);
          setInitialized(false);
          setFrameError(null);
          live.current = undefined;
          leaving.current = null;
        }
        if (frame.mounted) setMounted(true);
        // O navegador avisa assim que uma medida ficou para o quadro seguinte, ao arrastar uma divisória: não é erro do app.
        if (typeof frame.error === "string" && !frame.error.startsWith("ResizeObserver loop")) setFrameError(frame.error.slice(0, 300));
        // A casca manda o gesto de zoom que o plugin não tratou; o evento sobe até o `ZoomPane` em volta.
        if (frame.zoomWheel !== undefined) {
          const wheel = zoomWheelFrom(frame.zoomWheel, el);
          if (wheel) el.dispatchEvent(wheel);
        }
        if (frame.zoomKey !== undefined && document.activeElement === el) {
          const key = zoomKeyFrom(frame.zoomKey);
          if (key) el.dispatchEvent(key);
        }
        return;
      }

      if (data.jsonrpc !== "2.0") return;
      if (typeof data.method !== "string") {
        // Um erro também serve: é um app que não trata a despedida.
        if (data.id === TEARDOWN_ID) leaving.current?.done();
        return;
      }
      if (data.method === "ui/notifications/agent-vision/item") {
        const item = (data.params as Record<string, unknown> | undefined)?.id;
        setPanelItem(typeof item === "string" ? item.slice(0, 64) : undefined);
        return;
      }
      if (data.method === "ui/notifications/agent-vision/folder") {
        if (fullBleed) onFolder?.((data.params as Record<string, unknown> | undefined)?.folder);
        return;
      }
      if (data.method === "ui/notifications/agent-vision/open-file") {
        // Só com o usuário no painel: um app não troca a tela sozinho.
        const request = openFileRequest(data.params);
        if (request && fullBleed && document.activeElement === frameRef.current) onOpenFile?.(request);
        return;
      }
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
        reply({
          protocolVersion: "2025-11-21",
          hostInfo: { name: "agent-vision", version: "1.0.0" },
          hostCapabilities: { serverTools: {}, openLinks: {} },
          hostContext: hostContext(readTheme(appearance), i18n.language, projectId, fullBleed, fullscreen, { projectId: screenProjectId, workspace: screenWorkspace, folder: screenFolder, revision: projectsRevision }),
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
        // Sair é livre; cobrir a janela, só com o clique do usuário. A resposta é o modo de agora, e a troca avisa depois.
        const leaves = params.mode === "inline" && fullscreen;
        if (leaves) setFullscreen(false);
        if (params.mode === "fullscreen" && !fullBleed && !fullscreen) setPendingFullscreen(true);
        reply({ mode: displayModeOf(fullBleed, fullscreen && !leaves) });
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
        const text = messageText(params);
        if (text) {
          setPendingMessage(text.slice(0, 4000));
          reply({ accepted: true });
        } else {
          fail(-32602, "mensagem sem texto");
        }
        return;
      }

      if (method === "ui/agent-vision/add-project") {
        // Como abrir um arquivo: só com o usuário no painel. Quem escolhe a pasta é ele, no diálogo do app.
        if (!onAddProject || !fullBleed || document.activeElement !== frameRef.current) fail(-32000, "só o painel em uso pode pedir um projeto");
        else void onAddProject().then((added) => reply({ projectId: added }));
        return;
      }

      if (method === "ui/agent-vision/edit-workspace") {
        const workspace = typeof params.workspaceId === "string" ? params.workspaceId : undefined;
        if (!onEditWorkspace || !fullBleed || document.activeElement !== frameRef.current) fail(-32000, "só o painel em uso pode pedir um espaço de trabalho");
        else void onEditWorkspace(workspace).then((saved) => reply({ workspaceId: saved }));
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
  }, [appearance, fullBleed, fullscreen, i18n.language, kind, projectId, screenProjectId, screenWorkspace, screenFolder, projectsRevision, onFolder, onOpenFile, onAddProject, onEditWorkspace, sourceId]);

  if (resource.isPending) {
    return <p className="p-4 text-sm text-muted-fg">{t("router.loadingScreen")}</p>;
  }
  // Uma releitura que falha (o daemon voltou antes do plugin) não tira da tela o app que já está aberto.
  if (resource.isError && !resource.data) {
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
      ref={shellRef}
      popover={fullscreen ? "manual" : undefined}
      className={cx(
        "flex min-h-0 min-w-0 flex-col bg-bg",
        fullscreen && "text-fg fixed inset-0 z-50 m-0 h-full max-h-none w-full max-w-none overflow-hidden border-0 p-0",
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
              onClick={() => { setPendingFullscreen(false); setFullscreen((v) => !v); }}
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
            {compose() && (
              <Button
                className="bg-primary text-primary-fg"
                onClick={() => {
                  compose()?.insert(pendingMessage);
                  setPendingMessage(null);
                }}
              >
                {t("plugins.insertDraft")}
              </Button>
            )}
            <Button
              onClick={() => {
                void copyText(pendingMessage).then((copied) => {
                  // Sem copiar, a mensagem fica: é a única cópia dela. Outra pode ter chegado nesse meio-tempo.
                  if (copied) setPendingMessage((now) => (now === pendingMessage ? null : now));
                });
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
      {pendingFullscreen && (
        <div className="flex items-center justify-between gap-2 border-t border-line bg-muted/60 px-3 py-2 text-xs">
          <span className="min-w-0 flex-1 wrap-anywhere">{t("plugins.mcpApp.fullscreenAsk")}</span>
          <div className="flex shrink-0 items-center gap-1">
            <Button onClick={() => { setPendingFullscreen(false); setFullscreen(true); }}>{t("plugins.mcpApp.fullscreenAllow")}</Button>
            <Button onClick={() => setPendingFullscreen(false)}>{t("plugins.mcpApp.dismiss")}</Button>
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
