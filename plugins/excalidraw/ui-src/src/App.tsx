import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  CaptureUpdateAction, Excalidraw, exportToBlob, exportToCanvas, getSceneVersion, languages, restoreElements,
} from "@excalidraw/excalidraw";
import type { ExcalidrawImperativeAPI, ExcalidrawProps } from "@excalidraw/excalidraw/types";
import {
  BoardSession, fileParts, isGone, loadScene, MAX_SAVE_BYTES, UnsavedError, type BoardMeta, type SaveReply,
} from "./session.ts";
import { closestLanguage, textsFor } from "./texts.ts";

type Elements = Parameters<NonNullable<ExcalidrawProps["onChange"]>>[0];
type Files = Parameters<NonNullable<ExcalidrawProps["onChange"]>>[2];
type EditorFile = Files[string];

/** O que o usuário vê, pronto para gravar. */
interface Drawing {
  elements: Elements;
  background: string;
  gridSize: number;
}

interface Loaded {
  meta: BoardMeta;
  elements: Elements;
  files: EditorFile[];
  background: string;
  roughness: number;
}

const LANGUAGES = languages.map((language) => language.code);
/** O iframe não tem `allow-downloads`: exportar e salvar como imagem não fariam nada. Abrir um arquivo funciona. */
const UI_OPTIONS: ExcalidrawProps["UIOptions"] = {
  canvasActions: { loadScene: true, saveToActiveFile: false, export: false, saveAsImage: false, toggleTheme: false },
};
const WHITE = "#ffffff";
const SNAPSHOT_BYTES = 380 * 1024;
const message = (error: unknown) => (error instanceof Error ? error.message : String(error));

// ---------------- Ponte JSON-RPC MCP Apps ----------------
let nextRpcId = 1;
const pending = new Map<number, { resolve: (v: unknown) => void; reject: (e: Error) => void }>();

function rpcRequest(method: string, params: Record<string, unknown> = {}): Promise<unknown> {
  const id = nextRpcId++;
  return new Promise((resolve, reject) => {
    pending.set(id, { resolve, reject });
    window.parent.postMessage({ jsonrpc: "2.0", id, method, params }, "*");
  });
}

function rpcNotify(method: string, params: Record<string, unknown> = {}) {
  window.parent.postMessage({ jsonrpc: "2.0", method, params }, "*");
}

async function callTool<T = unknown>(name: string, args: Record<string, unknown> = {}): Promise<T> {
  const res = (await rpcRequest("tools/call", { name, arguments: args })) as {
    isError?: boolean;
    content?: { text?: string }[];
  };
  if (res?.isError) {
    throw new Error(res.content?.[0]?.text || "erro na ferramenta");
  }
  const raw = res?.content?.[0]?.text;
  return (raw ? JSON.parse(raw) : res) as T;
}

/** Muda quando há o que gravar: os elementos, o fundo ou uma imagem que terminou de entrar. */
function signature(elements: Elements, background: string, files: Files): string {
  const images = elements.filter((e) => e.type === "image" && e.fileId && files[e.fileId]).length;
  return [getSceneVersion(elements), elements.length, images, background].join(":");
}

async function readBoard(id: string): Promise<Loaded> {
  const { first, scene } = await loadScene((part) =>
    callTool<{ meta: BoardMeta; roughness: number; rev: string; parts: number; data: string }>("load_scene", { id, part }));
  const { elements = [], files = {}, appState } = scene as { elements?: Elements; files?: Files; appState?: { viewBackgroundColor?: string } };
  // Exportar carrega as fontes dos textos. Sem elas, o editor mediria o texto com a fonte substituta, e a medida errada seria gravada.
  const texts = elements.filter((e) => e.type === "text" && !e.isDeleted);
  if (texts.length) await exportToCanvas({ elements: texts as never, files: null, maxWidthOrHeight: 16 }).catch(() => {});
  return {
    meta: first.meta, roughness: first.roughness, files: Object.values(files), background: appState?.viewBackgroundColor ?? WHITE,
    // As medidas dos textos escritos por um agent são estimadas.
    elements: restoreElements(elements, null, { refreshDimensions: true, repairBindings: true }),
  };
}

async function sendFile(id: string, file: EditorFile) {
  const parts = fileParts(file.dataURL);
  for (const [part, data] of parts.entries()) {
    await callTool("save_file", { id, file_id: file.id, mime_type: file.mimeType, created: file.created, part, parts: parts.length, data });
  }
}

export function App() {
  const [api, setApi] = useState<ExcalidrawImperativeAPI | null>(null);
  const apiRef = useRef<ExcalidrawImperativeAPI | null>(null);
  apiRef.current = api;

  const [theme, setTheme] = useState<"light" | "dark">(
    document.documentElement.dataset.theme === "dark" ? "dark" : "light",
  );
  const [locale, setLocale] = useState("pt-BR");
  const t = textsFor(locale);
  // Por referência: trocar o idioma não pode refazer a abertura do quadro.
  const texts = useRef(t);
  texts.current = t;
  const [inlineMode, setInlineMode] = useState(false);
  const [sidebarOpen, setSidebarOpen] = useState(true);
  const [boards, setBoards] = useState<BoardMeta[]>([]);
  const [activeId, setActiveId] = useState<string | null>(null);
  const [title, setTitle] = useState("");
  const [status, setStatus] = useState(t.connecting);
  const [confirming, setConfirming] = useState<string | null>(null);
  const titleInput = useRef<HTMLInputElement>(null);

  // O nome que um agent deu chega pela lista: o campo o acompanha, menos enquanto o usuário escreve nele.
  const listedTitle = boards.find((b) => b.id === activeId)?.title;
  useEffect(() => {
    if (listedTitle !== undefined && document.activeElement !== titleInput.current) setTitle(listedTitle);
  }, [listedTitle]);

  /** O cartão da conversa mostra um quadro só, também em tela cheia. O painel navega entre todos. */
  const card = useRef(false);
  /** O último quadro pedido, que pode ainda estar abrindo. */
  const target = useRef<string | null>(null);
  const lastSaved = useRef("");
  const lastRoughness = useRef<number | null>(null);
  const lastProjectId = useRef<string | null | undefined>(undefined);
  const pointerDown = useRef(false);
  const snapshotTimer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const onGone = useRef<(id: string) => void>(() => {});

  const fail = useCallback((error: unknown) => setStatus(texts.current.error(message(error))), []);

  // Uma sessão por tela. O que ela usa daqui é referência ou `setState`, que não mudam.
  const session = useMemo(() => {
    const snapshot = async () => {
      const editor = apiRef.current;
      const current = created.current;
      if (!editor || !current || created.dirty) return;
      const elements = editor.getSceneElements();
      if (!elements.length) return;
      const background = editor.getAppState().viewBackgroundColor;
      try {
        // Uma imagem grande demais sai menor, em vez de deixar a antiga no lugar.
        for (const maxWidthOrHeight of [1280, 900, 640, 420]) {
          const blob = await exportToBlob({
            elements,
            // Sempre no claro: as cores gravadas são as do tema claro, e o editor é que as inverte no escuro.
            appState: { exportBackground: true, exportWithDarkMode: false, viewBackgroundColor: background === "transparent" ? WHITE : background },
            files: editor.getFiles(),
            mimeType: "image/png",
            maxWidthOrHeight,
          });
          if (blob.size > SNAPSHOT_BYTES) continue;
          const dataUrl = await new Promise<string>((resolve, reject) => {
            const reader = new FileReader();
            reader.onload = () => resolve(String(reader.result || ""));
            reader.onerror = () => reject(new Error("falha ao ler PNG"));
            reader.readAsDataURL(blob);
          });
          await callTool("save_snapshot", { id: current.id, png_base64: dataUrl, updated_at: current.updatedAt });
          return;
        }
      } catch {
        // Melhor esforço: não interrompe a edição, e o agent é avisado de que a imagem é antiga.
      }
    };
    const scheduleSnapshot = () => {
      clearTimeout(snapshotTimer.current);
      snapshotTimer.current = setTimeout(() => void snapshot(), 800);
    };

    const created: BoardSession<Loaded, Drawing> = new BoardSession<Loaded, Drawing>({
      load: readBoard,
      save: async (id, base, { elements, background, gridSize }) => {
        // Sem o título, que tem a própria gravação, e sem as imagens, que só vão se o plugin ainda não as tem.
        const scene = { type: "excalidraw", version: 2, source: "agent-vision-excalidraw", elements, appState: { viewBackgroundColor: background, gridSize } };
        if (new TextEncoder().encode(JSON.stringify(scene)).length > MAX_SAVE_BYTES) throw new Error(texts.current.tooLarge);
        const reply = await callTool<SaveReply & { missing_files?: string[] }>("save_scene", { id, base, scene });
        for (const fileId of reply.missing_files ?? []) {
          const file = apiRef.current?.getFiles()[fileId];
          if (file) await sendFile(id, file);
        }
        return reply;
      },
      show: ({ meta, elements, files, background, roughness }, same) => {
        setActiveId(meta.id);
        if (!same || document.activeElement !== titleInput.current) setTitle(meta.title);
        const editor = apiRef.current;
        if (!editor) return;
        const { selectedElementIds, selectedGroupIds, editingGroupId, currentItemRoughness } = editor.getAppState();
        lastSaved.current = signature(elements, background, Object.fromEntries(files.map((file) => [file.id, file])));
        editor.updateScene({
          elements,
          appState: {
            viewBackgroundColor: background,
            // Só quando muda a configuração: depois, vale o que o usuário escolheu na barra.
            currentItemRoughness: roughness === lastRoughness.current ? currentItemRoughness : roughness,
            ...(same ? { selectedElementIds, selectedGroupIds, editingGroupId } : { selectedElementIds: {}, selectedGroupIds: {}, editingGroupId: null }),
          },
          // O desfazer não volta para antes da abertura, nem desfaz o que um agent desenhou.
          captureUpdate: CaptureUpdateAction.NEVER,
        });
        lastRoughness.current = roughness;
        editor.addFiles(files);
        lastSaved.current = signature(editor.getSceneElementsIncludingDeleted(), background, editor.getFiles());
        if (!same) {
          editor.history.clear();
          setTimeout(() => {
            if (elements.some((e) => !e.isDeleted)) editor.scrollToContent(editor.getSceneElements(), { fitToViewport: true, animate: false });
          }, 60);
        }
        if (meta.snapshot_at !== meta.updated_at) scheduleSnapshot();
      },
      idle: async () => {
        while (!apiRef.current || pointerDown.current || apiRef.current.getAppState().editingTextElement) {
          await new Promise((resolve) => setTimeout(resolve, 100));
        }
      },
      onGone: (id) => onGone.current(id),
      onStatus: (next, meta) => {
        setStatus(texts.current[next]);
        if (meta) setBoards((prev) => prev.map((b) => (b.id === meta.id ? meta : b)));
        if (next === "saved") scheduleSnapshot();
      },
      onError: (error, doing) => {
        if (doing === "load" && error instanceof UnsavedError) return;
        // A próxima mudança tenta de novo com a cena inteira.
        lastSaved.current = "";
        setStatus((doing === "save" ? texts.current.saveError : texts.current.error)(message(error)));
      },
    });
    return created;
  }, []);

  const openBoard = useCallback(async (id: string) => {
    target.current = id;
    try {
      await session.open(id);
    } catch (error) {
      if (target.current === id) target.current = session.current?.id ?? null;
      if (isGone(error)) onGone.current(id);
      // Sem gravar o quadro atual não dá para sair dele, e o motivo já está na tela.
      else if (!(error instanceof UnsavedError)) fail(error);
    }
  }, [fail, session]);

  /** `openFirst`: escolhe um quadro se o da tela não é desta lista. */
  const refreshBoards = useCallback(async (openFirst = true) => {
    const list = (await callTool<{ boards?: BoardMeta[] }>("list_boards", {})).boards ?? [];
    setBoards(list);
    const wanted = target.current;
    if (!openFirst) {
      if (wanted) await openBoard(wanted);
      return;
    }
    // O cartão da conversa, ou o painel aberto a partir dele, já disse que quadro mostrar.
    if (card.current && wanted) return;
    if (wanted && list.some((b) => b.id === wanted)) return;
    if (list.length) return openBoard(list[0].id);
    const created = await callTool<{ meta: BoardMeta }>("create_board", { title: texts.current.mainBoard, elements: [] });
    setBoards([created.meta]);
    await openBoard(created.meta.id);
  }, [openBoard]);

  onGone.current = (id) => {
    session.forget(id);
    setBoards((prev) => prev.filter((b) => b.id !== id));
    if (target.current !== id && target.current !== null) return;
    target.current = null;
    if (card.current) setStatus(texts.current.gone);
    else refreshBoards(true).catch(fail);
  };

  const applyContext = useCallback((context: { theme?: string; locale?: string; displayMode?: string }) => {
    if (context.theme === "dark" || context.theme === "light") setTheme(context.theme);
    if (typeof context.locale === "string" && context.locale) setLocale(context.locale);
    if (context.displayMode) {
      const isInline = context.displayMode === "inline";
      setInlineMode(isInline);
      if (isInline) setSidebarOpen(false);
    }
  }, []);

  // Listener JSON-RPC do host
  useEffect(() => {
    const onMessage = (event: MessageEvent) => {
      if (event.source !== window.parent) return;
      const msg = event.data as Record<string, unknown> | null;
      if (!msg || typeof msg !== "object" || msg.jsonrpc !== "2.0") return;
      if (typeof msg.id === "number" && pending.has(msg.id)) {
        const entry = pending.get(msg.id)!;
        pending.delete(msg.id);
        const err = msg.error as { message?: string } | undefined;
        if (err) entry.reject(new Error(err.message || "Erro RPC"));
        else entry.resolve(msg.result);
        return;
      }
      if (msg.method === "ui/resource-teardown") {
        // O host vai fechar o iframe e espera um instante pelo que falta gravar.
        void session.flush().finally(() => window.parent.postMessage({ jsonrpc: "2.0", id: msg.id, result: {} }, "*"));
        return;
      }
      if (msg.method === "ui/notifications/host-context-changed") {
        const params = (msg.params ?? {}) as { theme?: string; locale?: string; displayMode?: string; projectId?: string | null };
        applyContext(params);
        if ("projectId" in params && (params.projectId ?? null) !== lastProjectId.current) {
          lastProjectId.current = params.projectId ?? null;
          if (!card.current) refreshBoards(true).catch(fail);
        }
      } else if (msg.method === "ui/notifications/tool-result") {
        const params = (msg.params ?? {}) as { content?: { text?: string }[]; _meta?: Record<string, unknown> };
        let result: { meta?: { id?: string; title?: string; updated_at?: string }; deleted?: string } | null = null;
        try {
          result = JSON.parse(params.content?.[0]?.text || "null");
        } catch {
          // Não é o resultado de um quadro.
        }
        const id = result?.meta?.id;
        // Um agent mudou o título: o desenho é o mesmo, então a cena não é relida.
        if (id && id === session.current?.id && result?.meta?.title && document.activeElement !== titleInput.current) setTitle(result.meta.title);
        if (typeof result?.deleted === "string") {
          onGone.current(result.deleted);
        } else if (id && (card.current || !target.current || params._meta?.["agent-vision/open"] === true)) {
          // Sempre a cena de agora: a do resultado pode ser de uma conversa antiga.
          if (session.current?.id === id) session.touched({ id, updated_at: result?.meta?.updated_at }).catch(fail);
          else void openBoard(id);
        } else if (id) {
          // Um agent mexeu num quadro: a lista muda, e a tela só se for o quadro dela.
          session.touched({ id, updated_at: result?.meta?.updated_at }).catch((error) => (isGone(error) ? onGone.current(id) : fail(error)));
        }
        if (!card.current) {
          void callTool<{ boards?: BoardMeta[] }>("list_boards", {}).then((res) => setBoards(res.boards ?? []), () => {});
        }
      }
    };
    window.addEventListener("message", onMessage);
    return () => window.removeEventListener("message", onMessage);
  }, [applyContext, fail, openBoard, refreshBoards, session]);

  // Handshake MCP Apps
  useEffect(() => {
    let alive = true;
    void (async () => {
      try {
        const init = (await rpcRequest("ui/initialize", {
          protocolVersion: "2025-11-21",
          appInfo: { name: "agent-vision-excalidraw", version: "0.2.0" },
          appCapabilities: {},
        })) as { hostContext?: { theme?: string; locale?: string; displayMode?: string; projectId?: string | null; "agent-vision/panel"?: boolean } };
        if (!alive) return;
        const context = init?.hostContext ?? {};
        applyContext(context);
        card.current = !(context["agent-vision/panel"] ?? context.displayMode !== "inline");
        lastProjectId.current = context.projectId ?? null;
        rpcNotify("ui/notifications/initialized", {});
        await refreshBoards(true);
      } catch (err) {
        if (alive) fail(err);
      }
    })();
    return () => {
      alive = false;
    };
  }, [applyContext, fail, refreshBoards]);

  // Fechar o painel não espera a pausa da gravação automática: o traço entra ao soltar o ponteiro, ou quando a tela perde o foco.
  useEffect(() => {
    const flush = () => void session.flush();
    const down = () => {
      pointerDown.current = true;
    };
    const up = () => {
      pointerDown.current = false;
      // O Excalidraw ainda vai fechar o traço e avisar da mudança.
      setTimeout(flush, 50);
    };
    const leave = () => {
      pointerDown.current = false;
      flush();
    };
    const events: [EventTarget, string, () => void][] = [
      [window, "pointerdown", down], [window, "pointerup", up], [window, "pointercancel", up],
      [window, "blur", leave], [window, "pagehide", leave], [document, "visibilitychange", leave],
    ];
    for (const [where, name, run] of events) where.addEventListener(name, run, true);
    return () => {
      for (const [where, name, run] of events) where.removeEventListener(name, run, true);
    };
  }, [session]);

  const handleChange = useCallback<NonNullable<ExcalidrawProps["onChange"]>>((elements, appState, files) => {
    if (!session.current) return;
    const background = appState.viewBackgroundColor;
    const next = signature(elements, background, files);
    if (next === lastSaved.current) return;
    lastSaved.current = next;
    session.edit({ elements, background, gridSize: appState.gridSize });
  }, [session]);

  const openLink = useCallback<NonNullable<ExcalidrawProps["onLinkOpen"]>>((element, event) => {
    // O iframe não abre janelas: quem abre é o app, depois de perguntar.
    event.preventDefault();
    const url = element.link ?? "";
    if (/^https:\/\//i.test(url)) rpcRequest("ui/open-link", { url }).catch(fail);
    else fail(new Error(texts.current.onlyHttps));
  }, [fail]);

  const createNewBoard = async () => {
    try {
      const created = await callTool<{ meta: BoardMeta }>("create_board", { title: `${t.board} ${boards.length + 1}`, elements: [] });
      setBoards((prev) => [created.meta, ...prev]);
      await openBoard(created.meta.id);
    } catch (error) {
      fail(error);
    }
  };

  const deleteBoard = async (id: string) => {
    setConfirming(null);
    try {
      await callTool("delete_board", { id });
      onGone.current(id);
    } catch (error) {
      fail(error);
    }
  };

  const renameActive = () => {
    // Só passar pelo campo não renomeia: o nome dele pode ser mais velho que o do agent.
    if (!activeId || !title.trim() || title.trim() === listedTitle) return;
    callTool<{ meta: BoardMeta }>("rename_board", { id: activeId, title: title.trim() }).then((res) => {
      setBoards((prev) => prev.map((b) => (b.id === res.meta.id ? res.meta : b)));
    }, fail);
  };

  return (
    <div className="av-shell">
      {sidebarOpen && (
        <aside className="av-sidebar">
          <div className="av-sidebar-header">
            <span>{t.boards}</span>
            <button className="av-btn primary" onClick={() => void createNewBoard()}>
              {t.newBoard}
            </button>
          </div>
          <div className="av-board-list">
            {boards.map((b) => (
              <div className="av-board-row" key={b.id}>
                <button
                  className={`av-board-item ${b.id === activeId ? "active" : ""}`}
                  onClick={() => void openBoard(b.id)}
                >
                  <span className="av-board-title">{b.title}</span>
                  <span className="av-board-count">{b.element_count}</span>
                </button>
                {boards.length > 1 && (
                  <button
                    className="av-btn danger"
                    title={t.deleteBoard}
                    aria-label={t.deleteBoard}
                    onClick={() => (confirming === b.id ? void deleteBoard(b.id) : setConfirming(b.id))}
                    onBlur={() => setConfirming(null)}
                  >
                    {confirming === b.id ? t.confirmDelete : "×"}
                  </button>
                )}
              </div>
            ))}
          </div>
        </aside>
      )}
      <main className="av-main">
        <div className="av-topbar">
          {!inlineMode && (
            <button className="av-btn" onClick={() => setSidebarOpen((v) => !v)}>
              {sidebarOpen ? t.hideBoards : t.boards}
            </button>
          )}
          <input
            ref={titleInput}
            className="av-title-input"
            value={title}
            onChange={(e) => setTitle(e.target.value)}
            onBlur={renameActive}
            onKeyDown={(e) => e.key === "Enter" && renameActive()}
            placeholder={t.titlePlaceholder}
          />
          <button
            className="av-btn"
            onClick={() => {
              const current = apiRef.current;
              if (current) {
                const els = current.getSceneElements();
                if (els.length > 0) current.scrollToContent(els, { fitToViewport: true, animate: true });
              }
            }}
          >
            {t.fit}
          </button>
          <button className="av-btn" onClick={() => void refreshBoards(false).catch(fail)}>
            {t.refresh}
          </button>
          {activeId && (
            <button
              className="av-btn"
              title={t.sendHint}
              onClick={() => {
                const count = apiRef.current?.getSceneElements().filter((e) => !e.isDeleted).length ?? 0;
                void rpcRequest("ui/message", {
                  role: "user",
                  content: [{ type: "text", text: t.reference(title || t.untitled, activeId, count) }],
                }).catch(fail);
              }}
            >
              {t.send}
            </button>
          )}
          <span className="av-status">{status}</span>
        </div>
        <div className="av-canvas-host">
          <Excalidraw
            excalidrawAPI={setApi}
            theme={theme}
            langCode={closestLanguage(locale, LANGUAGES)}
            onChange={handleChange}
            onLinkOpen={openLink}
            UIOptions={UI_OPTIONS}
          />
        </div>
      </main>
    </div>
  );
}
