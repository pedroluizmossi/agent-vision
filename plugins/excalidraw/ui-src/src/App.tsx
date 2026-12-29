import { useCallback, useEffect, useRef, useState } from "react";
import { Excalidraw, exportToBlob, getSceneVersion, restoreElements } from "@excalidraw/excalidraw";
import type { ExcalidrawImperativeAPI } from "@excalidraw/excalidraw/types";

interface BoardMeta {
  id: string;
  title: string;
  element_count: number;
  updated_at: string;
}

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
    throw new Error(res.content?.[0]?.text || "Erro na ferramenta");
  }
  const raw = res?.content?.[0]?.text;
  return (raw ? JSON.parse(raw) : res) as T;
}

export function App() {
  const [api, setApi] = useState<ExcalidrawImperativeAPI | null>(null);
  const apiRef = useRef<ExcalidrawImperativeAPI | null>(null);
  apiRef.current = api;

  const [theme, setTheme] = useState<"light" | "dark">(
    document.documentElement.dataset.theme === "dark" ? "dark" : "light",
  );
  // Por referência: trocar o tema não pode refazer a abertura do quadro.
  const themeRef = useRef(theme);
  themeRef.current = theme;
  const [inlineMode, setInlineMode] = useState(false);
  const [sidebarOpen, setSidebarOpen] = useState(true);
  const [boards, setBoards] = useState<BoardMeta[]>([]);
  const [activeId, setActiveId] = useState<string | null>(null);
  const [title, setTitle] = useState("");
  const [status, setStatus] = useState("Conectando…");

  const activeIdRef = useRef<string | null>(null);
  activeIdRef.current = activeId;
  const lastSavedVersion = useRef(-1);
  const suppressSave = useRef(false);
  const saveTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  /** A gravação que espera o usuário parar de desenhar. */
  const pendingSave = useRef<(() => Promise<void>) | null>(null);
  /** O quadro que está na tela, na versão em que foi lido. Sem ele, o editor vazio da abertura seria gravado por cima. */
  const loaded = useRef<{ id: string; updatedAt: string } | null>(null);
  /** Só a última leitura pedida vai para a tela. */
  const openSeq = useRef(0);
  const hasInlineScene = useRef(false);
  const lastProjectId = useRef<string | null | undefined>(undefined);
  const pendingScene = useRef<{ meta: BoardMeta; elements: readonly Record<string, unknown>[] } | null>(null);

  const captureSnapshot = useCallback(
    async (
      id: string,
      // eslint-disable-next-line @typescript-eslint/no-explicit-any
      elements: readonly any[],
      appState?: Record<string, unknown>,
      files?: Record<string, unknown>,
    ) => {
      const visible = elements.filter((e) => !e?.isDeleted);
      if (!visible.length) return;
      try {
        const blob = await exportToBlob({
          elements: visible,
          // eslint-disable-next-line @typescript-eslint/no-explicit-any
          appState: { ...(appState ?? {}), exportBackground: true, viewBackgroundColor: themeRef.current === "dark" ? "#121212" : "#ffffff" } as any,
          // eslint-disable-next-line @typescript-eslint/no-explicit-any
          files: (files ?? {}) as any,
          mimeType: "image/png",
          maxWidthOrHeight: 1280,
        });
        if (!blob || blob.size > 380 * 1024) return;
        const dataUrl = await new Promise<string>((resolve, reject) => {
          const reader = new FileReader();
          reader.onload = () => resolve(String(reader.result || ""));
          reader.onerror = () => reject(new Error("falha ao ler PNG"));
          reader.readAsDataURL(blob);
        });
        await callTool("save_snapshot", { id, png_base64: dataUrl });
      } catch {
        // Snapshot é melhor-esforço; não interrompe edição nem exibição.
      }
    },
    [],
  );

  const flushSave = useCallback(async () => {
    if (saveTimer.current) clearTimeout(saveTimer.current);
    saveTimer.current = null;
    const save = pendingSave.current;
    pendingSave.current = null;
    await save?.();
  }, []);

  const applySceneToCanvas = useCallback(
    (meta: BoardMeta, elements: readonly Record<string, unknown>[]) => {
      setActiveId(meta.id);
      setTitle(meta.title || "Quadro");
      const currentApi = apiRef.current;
      if (!currentApi) {
        pendingScene.current = { meta, elements };
        return;
      }
      suppressSave.current = true;
      loaded.current = { id: meta.id, updatedAt: meta.updated_at };
      // eslint-disable-next-line @typescript-eslint/no-explicit-any
      const typed = restoreElements(elements as any, null, { refreshDimensions: true, repairBindings: true }) as any;
      currentApi.updateScene({ elements: typed });
      lastSavedVersion.current = getSceneVersion(typed);
      setTimeout(() => {
        if (typed.length > 0) {
          currentApi.scrollToContent(typed, { fitToViewport: true, animate: false });
          void captureSnapshot(meta.id, typed, currentApi.getAppState() as unknown as Record<string, unknown>, currentApi.getFiles() as unknown as Record<string, unknown>);
        }
        suppressSave.current = false;
      }, 60);
      setStatus("Pronto");
    },
    [captureSnapshot],
  );

  // Quando o Excalidraw terminar de montar, aplica qualquer cena que chegou antes dele
  useEffect(() => {
    if (api && pendingScene.current) {
      const { meta, elements } = pendingScene.current;
      pendingScene.current = null;
      applySceneToCanvas(meta, elements);
    }
  }, [api, applySceneToCanvas]);

  const openBoard = useCallback(
    async (id: string) => {
      const seq = ++openSeq.current;
      setStatus("Carregando…");
      // O que o usuário acabou de desenhar entra antes de a cena ser lida de novo.
      await flushSave();
      const data = await callTool<{ meta: BoardMeta; scene: { elements?: Record<string, unknown>[] } }>("load_scene", {
        id,
      });
      if (seq !== openSeq.current) return;
      applySceneToCanvas(data.meta, Array.isArray(data.scene?.elements) ? data.scene.elements : []);
    },
    [applySceneToCanvas, flushSave],
  );

  const refreshBoards = useCallback(
    async (openFirst = true) => {
      const res = await callTool<{ boards?: BoardMeta[] }>("list_boards", {});
      const list = Array.isArray(res?.boards) ? res.boards : [];
      // O cartão da conversa já disse que quadro mostrar enquanto a lista vinha.
      if (openFirst && hasInlineScene.current) {
        setBoards(list);
        return;
      }
      if (!list.length) {
        const created = await callTool<{ meta: BoardMeta; scene?: { elements?: Record<string, unknown>[] } }>(
          "create_board",
          { title: "Quadro principal", elements: [] },
        );
        setBoards([created.meta]);
        applySceneToCanvas(created.meta, created.scene?.elements ?? []);
        return;
      }
      setBoards(list);
      const current = activeIdRef.current;
      if (openFirst && (!current || !list.some((b) => b.id === current))) {
        await openBoard(list[0].id);
      } else if (current && list.some((b) => b.id === current)) {
        await openBoard(current);
      }
    },
    [applySceneToCanvas, openBoard],
  );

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
      if (msg.method === "ui/notifications/host-context-changed") {
        const params = (msg.params ?? {}) as { theme?: string; displayMode?: string; projectId?: string | null };
        if (params.theme === "dark" || params.theme === "light") setTheme(params.theme);
        if (params.displayMode) {
          const isInline = params.displayMode === "inline";
          setInlineMode(isInline);
          if (isInline) setSidebarOpen(false);
        }
        if ("projectId" in params && params.projectId !== lastProjectId.current) {
          lastProjectId.current = params.projectId ?? null;
          if (!hasInlineScene.current) void refreshBoards(true);
        }
      } else if (msg.method === "ui/notifications/tool-result") {
        try {
          const params = (msg.params ?? {}) as { content?: { text?: string }[] };
          const raw = params.content?.[0]?.text;
          const parsed = raw ? JSON.parse(raw) : null;
          if (parsed?.meta?.id) {
            hasInlineScene.current = true;
            // Sempre a cena de agora: a do resultado pode ser de uma conversa antiga.
            openBoard(parsed.meta.id).catch((err) => setStatus("Erro: " + (err instanceof Error ? err.message : String(err))));
            void callTool<{ boards?: BoardMeta[] }>("list_boards", {}).then((res) => {
              if (Array.isArray(res?.boards)) setBoards(res.boards);
            });
          } else {
            // Atualização genérica (push ao vivo de outro board): recarrega o ativo
            void refreshBoards(false);
          }
        } catch {
          void refreshBoards(false);
        }
      }
    };
    window.addEventListener("message", onMessage);
    return () => window.removeEventListener("message", onMessage);
  }, [applySceneToCanvas, openBoard, refreshBoards]);

  // Handshake MCP Apps
  useEffect(() => {
    let alive = true;
    void (async () => {
      try {
        const init = (await rpcRequest("ui/initialize", {
          protocolVersion: "2025-11-21",
          appInfo: { name: "agent-vision-excalidraw", version: "0.2.0" },
          appCapabilities: {},
        })) as { hostContext?: { theme?: string; displayMode?: string; projectId?: string | null } };
        if (!alive) return;
        if (init?.hostContext?.theme === "dark" || init?.hostContext?.theme === "light") {
          setTheme(init.hostContext.theme);
        }
        if (init?.hostContext && "projectId" in init.hostContext) {
          lastProjectId.current = init.hostContext.projectId ?? null;
        }
        const isInline = init?.hostContext?.displayMode === "inline";
        setInlineMode(isInline);
        if (isInline) setSidebarOpen(false);
        rpcNotify("ui/notifications/initialized", {});
        if (!hasInlineScene.current) {
          await refreshBoards(true);
        }
      } catch (err) {
        if (alive) setStatus("Erro: " + (err instanceof Error ? err.message : String(err)));
      }
    })();
    return () => {
      alive = false;
    };
  }, [refreshBoards]);

  // Auto-save com debounce quando elementos mudam
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const handleChange = useCallback((elements: readonly any[], appState: Record<string, unknown>, files: Record<string, unknown>) => {
    const id = activeIdRef.current;
    if (suppressSave.current || !id || loaded.current?.id !== id) return;
    const ver = getSceneVersion(elements);
    if (ver === lastSavedVersion.current) return;
    lastSavedVersion.current = ver;
    setStatus("Alterações pendentes…");
    if (saveTimer.current) clearTimeout(saveTimer.current);
    pendingSave.current = async () => {
      setStatus("Salvando…");
      await callTool<{ meta: BoardMeta; merged?: boolean }>("save_scene", {
        // Sem o título, que tem a própria gravação: a tela já pode estar em outro quadro.
        id,
        base: loaded.current?.id === id ? loaded.current.updatedAt : undefined,
        scene: {
          type: "excalidraw",
          version: 2,
          source: "agent-vision-excalidraw",
          elements,
          appState: { viewBackgroundColor: appState.viewBackgroundColor, gridSize: appState.gridSize },
          files,
        },
      })
        .then((res) => {
          if (res?.meta) {
            setBoards((prev) => prev.map((b) => (b.id === res.meta.id ? res.meta : b)));
            if (loaded.current?.id === id) loaded.current.updatedAt = res.meta.updated_at;
          }
          setStatus("Salvo");
          // Um agent mexeu no quadro no meio: a tela mostra as duas edições.
          if (res?.merged && activeIdRef.current === id && !pendingSave.current) void openBoard(id);
          void captureSnapshot(id, elements, appState, files);
        })
        .catch((err) => {
          // A próxima mudança tenta de novo com a cena inteira.
          lastSavedVersion.current = -1;
          setStatus("Erro ao salvar: " + (err instanceof Error ? err.message : String(err)));
        });
    };
    saveTimer.current = setTimeout(() => void flushSave(), 600);
  }, [captureSnapshot, flushSave, openBoard]);

  const createNewBoard = async () => {
    await flushSave();
    const created = await callTool<{ meta: BoardMeta }>("create_board", {
      title: `Quadro ${boards.length + 1}`,
      elements: [],
    });
    setBoards((prev) => [created.meta, ...prev]);
    applySceneToCanvas(created.meta, []);
  };

  const deleteBoard = async (id: string) => {
    await callTool("delete_board", { id });
    const next = boards.filter((b) => b.id !== id);
    setBoards(next);
    if (activeId === id) {
      if (next.length > 0) await openBoard(next[0].id);
      else await refreshBoards(true);
    }
  };

  const renameActive = () => {
    if (!activeId || !title.trim()) return;
    void callTool<{ meta: BoardMeta }>("rename_board", { id: activeId, title: title.trim() }).then((res) => {
      if (res?.meta) {
        setBoards((prev) => prev.map((b) => (b.id === res.meta.id ? res.meta : b)));
      }
    });
  };

  return (
    <div className="av-shell">
      {sidebarOpen && (
        <aside className="av-sidebar">
          <div className="av-sidebar-header">
            <span>Quadros</span>
            <button className="av-btn primary" onClick={() => void createNewBoard()}>
              + Novo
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
                    title="Apagar quadro"
                    onClick={() => void deleteBoard(b.id)}
                  >
                    ×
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
              {sidebarOpen ? "Ocultar quadros" : "Quadros"}
            </button>
          )}
          <input
            className="av-title-input"
            value={title}
            onChange={(e) => setTitle(e.target.value)}
            onBlur={renameActive}
            onKeyDown={(e) => e.key === "Enter" && renameActive()}
            placeholder="Título do quadro"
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
            Ajustar
          </button>
          <button className="av-btn" onClick={() => void refreshBoards(false)}>
            Atualizar
          </button>
          {activeId && (
            <button
              className="av-btn"
              title="Envia uma referência deste quadro para o rascunho da conversa"
              onClick={() => {
                const count = apiRef.current?.getSceneElements().filter((e) => !e.isDeleted).length ?? 0;
                void rpcRequest("ui/message", {
                  text: `Quadro Excalidraw "${title || "Sem título"}" (id: ${activeId}, ${count} elementos). Use excalidraw__get_board ou excalidraw__get_board_image para inspecioná-lo.`,
                });
              }}
            >
              Enviar ao chat
            </button>
          )}
          <span className="av-status">{status}</span>
        </div>
        <div className="av-canvas-host">
          <Excalidraw
            excalidrawAPI={setApi}
            theme={theme}
            onChange={handleChange}
            UIOptions={{
              canvasActions: {
                loadScene: true,
                saveToActiveFile: false,
                export: { saveFileToDisk: true },
                toggleTheme: false,
              },
            }}
          />
        </div>
      </main>
    </div>
  );
}
