import { useEffect, useRef, useState, type ReactNode } from "react";
import i18next from "i18next";
import { useTranslation } from "react-i18next";
import { ArrowLeftIcon, ArrowRightIcon, InfoIcon, LoaderCircleIcon, MessageSquarePlusIcon, PlusIcon, RotateCwIcon, XIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Input } from "@ui-sdk/react/input";
import { api } from "@/api";
import { cx } from "@/lib/cx";
import { getActiveCompose } from "@/lib/mcp-apps";
import { nativeBrowser, useNativeTabs, type NativePlace } from "@/lib/native-browser";
import { tauri } from "@/lib/tauri";

// O painel pode estar em dois lugares (a tela e a janela de ferramentas), e a aba só cabe num: o que abriu por último.
const owners: symbol[] = [];

/** O retângulo do elemento, ou `null` se ele não aparece ou se algo da interface (menu, diálogo) está na frente. */
export function visiblePlace(element: HTMLElement): NativePlace | null {
  const rect = element.getBoundingClientRect();
  if (rect.width < 1 || rect.height < 1) return null;
  // A webview fica sempre acima do HTML: ela precisa sair para o que está na frente aparecer.
  const steps = [0.02, 0.25, 0.5, 0.75, 0.98];
  for (const x of steps) for (const y of steps) {
    const hit = document.elementFromPoint(rect.left + rect.width * x, rect.top + rect.height * y);
    if (!hit || !element.contains(hit)) return null;
  }
  const scale = window.devicePixelRatio || 1;
  const [x, y] = [Math.round(rect.left * scale), Math.round(rect.top * scale)];
  return { x, y, width: Math.round(rect.right * scale) - x, height: Math.round(rect.bottom * scale) - y };
}

/** Mantém a aba ativa sobre o elemento enquanto ele estiver à vista. Devolve se este painel é o que a mostra. */
function usePlacement(ref: React.RefObject<HTMLElement | null>, shown: boolean) {
  const [owner, setOwner] = useState(true);
  useEffect(() => {
    if (!shown) return;
    const me = Symbol("navegador");
    owners.push(me);
    let last = "";
    const update = () => {
      const mine = owners.at(-1) === me;
      setOwner(mine);
      if (!mine) {
        last = "";
        return;
      }
      const place = ref.current && !document.hidden ? visiblePlace(ref.current) : null;
      const key = JSON.stringify(place);
      if (key === last) return;
      last = key;
      nativeBrowser.place(place).catch(() => { last = ""; });
    };
    update();
    // A posição muda sem aviso (uma divisória arrastada, um menu que abre); o tamanho avisa.
    const timer = window.setInterval(update, 100);
    const observer = new ResizeObserver(update);
    if (ref.current) observer.observe(ref.current);
    return () => {
      window.clearInterval(timer);
      observer.disconnect();
      owners.splice(owners.indexOf(me), 1);
      if (!owners.length) void nativeBrowser.place(null).catch(() => {});
    };
  }, [ref, shown]);
  return owner;
}

interface BrowserTab {
  id: string;
  title: string;
  url: string;
  active: boolean;
  loading?: boolean;
}

interface BrowserChromeProps {
  tabs: BrowserTab[];
  error?: string;
  onSelect: (id: string) => void;
  onClose: (id: string) => void;
  onNewTab: () => void;
  onNavigate: (target: { url: string } | { action: "back" | "forward" | "reload" }) => void;
  children: ReactNode;
}

/** Barra de abas e endereço compartilhada entre o navegador nativo (Tauri) e o painel web (CDP screencast). */
function BrowserChrome({ tabs, error, onSelect, onClose, onNewTab, onNavigate, children }: BrowserChromeProps) {
  const { t } = useTranslation();
  const active = tabs.find((tab) => tab.active);
  const [draft, setDraft] = useState<string | null>(null);
  const address = active?.url === "about:blank" ? "" : active?.url ?? "";
  const name = (tab: { title: string; url: string }) =>
    tab.title || (tab.url && tab.url !== "about:blank" ? tab.url : t("nativeBrowser.newTab"));
  const send = () => {
    if (active) getActiveCompose()?.insert(t("nativeBrowser.reference", { title: name(active), url: active.url }));
  };

  return (
    <section className="flex h-full min-h-0 flex-col" aria-label={t("nativeBrowser.label")}>
      <div className="border-line bg-muted/40 flex items-center gap-1 overflow-x-auto border-b px-2 pt-1.5 [scrollbar-width:thin]">
        {tabs.map((tab) => (
          <div key={tab.id} className={cx("flex max-w-48 shrink-0 items-center rounded-t-md border border-b-0 text-xs",
            tab.active ? "border-line bg-bg text-fg" : "text-muted-fg border-transparent")}>
            <button type="button" aria-pressed={tab.active} title={name(tab)} className="flex min-w-0 items-center gap-1.5 px-2 py-1.5"
              onClick={() => onSelect(tab.id)}>
              {tab.loading && <LoaderCircleIcon aria-hidden className="size-3 shrink-0 animate-spin motion-reduce:animate-none" />}
              <span className="truncate">{name(tab)}</span>
            </button>
            <button type="button" aria-label={t("nativeBrowser.closeTab", { title: name(tab) })} className="hover:text-fg pr-1.5"
              onClick={() => onClose(tab.id)}>
              <XIcon aria-hidden className="size-3" />
            </button>
          </div>
        ))}
        <Button aria-label={t("nativeBrowser.newTab")} title={t("nativeBrowser.newTab")} className="mb-1 border-transparent bg-transparent px-1.5 shadow-none"
          onClick={onNewTab}>
          <PlusIcon aria-hidden className="size-3.5" />
        </Button>
      </div>
      <form className="border-line flex items-center gap-1 border-b px-2 py-1.5" onSubmit={(e) => {
        e.preventDefault();
        const url = (draft ?? address).trim();
        if (!url) return;
        setDraft(null);
        onNavigate({ url });
      }}>
        {([["back", ArrowLeftIcon], ["forward", ArrowRightIcon], ["reload", RotateCwIcon]] as const).map(([action, Icon]) => (
          <Button key={action} aria-label={t(`nativeBrowser.${action}`)} title={t(`nativeBrowser.${action}`)} disabled={!active}
            className="px-1.5" onClick={() => onNavigate({ action })}>
            <Icon aria-hidden className="size-3.5" />
          </Button>
        ))}
        <Input aria-label={t("nativeBrowser.address")} placeholder="https://" className="min-w-0 flex-1" value={draft ?? address}
          onChange={(e) => setDraft(e.target.value)} onFocus={(e) => e.target.select()} onBlur={() => setDraft(null)} />
        <Button aria-label={t("nativeBrowser.send")} title={t("nativeBrowser.send")} disabled={!address} className="px-1.5" onClick={send}>
          <MessageSquarePlusIcon aria-hidden className="size-3.5" />
        </Button>
      </form>
      {error && <p role="alert" className="text-failed border-line border-b px-3 py-1.5 text-xs wrap-anywhere">{error}</p>}
      {children}
    </section>
  );
}

/** O navegador da janela: a barra é da interface, e a página é uma webview do shell por cima do espaço reservado. */
export function NativeBrowser() {
  const { t } = useTranslation();
  const tabs = useNativeTabs();
  const list = tabs.data ?? [];
  const active = list.find((tab) => tab.active);
  const page = useRef<HTMLDivElement>(null);
  const owner = usePlacement(page, !!active);
  const [error, setError] = useState("");
  const run = (work: Promise<unknown>) => {
    setError("");
    work.then(() => tabs.refetch()).catch((e: unknown) => setError(e instanceof Error ? e.message : String(e)));
  };

  return (
    <BrowserChrome
      tabs={list}
      error={error || (tabs.isError ? tabs.error?.message : "")}
      onSelect={(id) => run(nativeBrowser.select(id))}
      onClose={(id) => run(nativeBrowser.close(id))}
      onNewTab={() => run(nativeBrowser.open())}
      onNavigate={(target) => run(nativeBrowser.go(target))}
    >
      <div ref={page} className="text-muted-fg flex min-h-0 flex-1 items-center justify-center p-6 text-center text-sm">
        {active ? (owner ? null : t("nativeBrowser.elsewhere")) : t("nativeBrowser.empty")}
      </div>
    </BrowserChrome>
  );
}

interface WebState {
  running?: boolean;
  busy?: boolean;
  tabs?: BrowserTab[];
  active_tab?: string | null;
  url?: string;
  title?: string;
  width?: number;
  height?: number;
  frame_jpeg?: string;
  seq?: number;
  /** Nada mudou desde o `since` do pedido: o `seq` é só o eco dele. */
  unchanged?: boolean;
  /** O texto do `alert` ou `confirm` que o gesto abriu na página, e que o plugin cancelou. */
  dismissed_dialog?: string;
}

async function callBrowserTool(pluginId: string, tool: string, args: Record<string, unknown> = {}): Promise<WebState> {
  const res = await api.mcpAppCall("plugin", pluginId, tool, args);
  const content = Array.isArray(res.content) ? (res.content as { text?: string }[]) : [];
  if (res.isError) throw new Error(content[0]?.text || i18next.t("nativeBrowser.error"));
  if (res.structuredContent && typeof res.structuredContent === "object") return res.structuredContent as WebState;
  const raw = content[0]?.text;
  return raw ? (JSON.parse(raw) as WebState) : {};
}

const sleep = (ms: number) => new Promise((done) => setTimeout(done, ms));

/** Painel web (Firefox/Chrome): mesmo topo `@ui-sdk/react` do app desktop, com viewport via `Page.startScreencast`. */
export function WebBrowser({ pluginId }: { pluginId: string }) {
  const { t } = useTranslation();
  const wrapRef = useRef<HTMLDivElement>(null);
  const imgRef = useRef<HTMLImageElement>(null);
  const seqRef = useRef(0);
  const sizeRef = useRef({ width: 1280, height: 800 });
  const wheelRef = useRef<{ x: number; y: number; delta_x: number; delta_y: number } | null>(null);
  const wheelingRef = useRef(false);
  const typingRef = useRef(Promise.resolve());

  const [tabs, setTabs] = useState<BrowserTab[]>([]);
  const [running, setRunning] = useState(false);
  const [frameSrc, setFrameSrc] = useState<string | null>(null);
  const [error, setError] = useState("");
  // O do laço de quadros some sozinho quando o plugin volta a responder.
  const [streamError, setStreamError] = useState("");
  const [dialog, setDialog] = useState<string | null>(null);
  const [noticeOpen, setNoticeOpen] = useState(() => !tauri());

  const act = async (work: () => Promise<WebState | void>, resetSeq = false) => {
    setError("");
    setDialog(null);
    try {
      const done = await work();
      if (typeof done?.dismissed_dialog === "string") setDialog(done.dismissed_dialog);
      if (resetSeq) seqRef.current = 0;
    } catch (e: unknown) {
      setError(e instanceof Error ? e.message : String(e));
    }
  };

  // Ajusta o viewport do Chrome headless ao tamanho real do painel (inclusive quando o navegador acaba de subir).
  useEffect(() => {
    const el = wrapRef.current;
    if (!el || typeof ResizeObserver !== "function") return;
    let last = "";
    let timer: number | undefined;
    const sync = () => {
      const rect = el.getBoundingClientRect();
      // Recolhido ou escondido: a página fica do tamanho que estava.
      if (rect.width < 1 || rect.height < 1) return;
      const w = Math.max(320, Math.min(1920, Math.round(rect.width)));
      const h = Math.max(240, Math.min(1200, Math.round(rect.height)));
      const key = `${w}x${h}`;
      if (key === last) return;
      last = key;
      window.clearTimeout(timer);
      timer = window.setTimeout(() => {
        void callBrowserTool(pluginId, "app_resize", { width: w, height: h })
          .then(() => { seqRef.current = 0; })
          .catch(() => {});
      }, 150);
    };
    const observer = new ResizeObserver(sync);
    observer.observe(el);
    sync();
    return () => {
      observer.disconnect();
      window.clearTimeout(timer);
    };
  }, [pluginId, running]);

  // Loop contínuo de long-poll do screencast (acorda imediatamente quando o compositor gera um novo quadro).
  useEffect(() => {
    let alive = true;
    void (async () => {
      while (alive) {
        if (document.hidden) {
          await sleep(250);
          continue;
        }
        try {
          const next = await callBrowserTool(pluginId, "app_state", { capture: true, stream: true, since: seqRef.current });
          if (!alive) break;
          setStreamError("");
          if (!next.busy) {
            setRunning(!!next.running);
            if (Array.isArray(next.tabs)) setTabs(next.tabs);
            if (next.width && next.height) sizeRef.current = { width: next.width, height: next.height };
            if (!next.unchanged && typeof next.seq === "number" && next.seq > 0) seqRef.current = next.seq;
            if (next.frame_jpeg) setFrameSrc("data:image/jpeg;base64," + next.frame_jpeg);
            if (!next.running) {
              setFrameSrc(null);
              seqRef.current = 0;
            }
          }
          if (!next.running) await sleep(600);
          else if (next.busy) await sleep(80);
        } catch (e: unknown) {
          if (!alive) break;
          setStreamError(e instanceof Error ? e.message : String(e));
          await sleep(800);
        }
      }
    })();
    return () => { alive = false; };
  }, [pluginId]);

  const mapCoords = (clientX: number, clientY: number) => {
    const img = imgRef.current;
    if (!img) return null;
    const rect = img.getBoundingClientRect();
    if (!rect.width || !rect.height) return null;
    // Com `object-contain`, calcula a área real da imagem desenhada dentro do `<img>`.
    const natW = img.naturalWidth || sizeRef.current.width;
    const natH = img.naturalHeight || sizeRef.current.height;
    const scale = Math.min(rect.width / natW, rect.height / natH);
    const drawW = natW * scale;
    const drawH = natH * scale;
    const offsetX = rect.left + (rect.width - drawW) / 2;
    const offsetY = rect.top + (rect.height - drawH) / 2;
    const { width, height } = sizeRef.current;
    const x = ((clientX - offsetX) / drawW) * width;
    const y = ((clientY - offsetY) / drawH) * height;
    return x < 0 || y < 0 || x > width || y > height ? null : { x: Math.round(x), y: Math.round(y) };
  };

  // A roda dispara dezenas de eventos por segundo: um pedido por vez, com a soma do que chegou no meio.
  const onWheel = (e: WheelEvent) => {
    if (!imgRef.current) return;
    e.preventDefault();
    const at = mapCoords(e.clientX, e.clientY);
    if (!at) return;
    const prev = wheelRef.current;
    wheelRef.current = { ...at, delta_x: (prev?.delta_x || 0) + e.deltaX, delta_y: (prev?.delta_y || 0) + e.deltaY };
    if (wheelingRef.current) return;
    wheelingRef.current = true;
    void act(async () => {
      try {
        while (wheelRef.current) {
          const next = wheelRef.current;
          wheelRef.current = null;
          await callBrowserTool(pluginId, "app_wheel", next);
        }
      } finally {
        wheelingRef.current = false;
      }
    });
  };
  const onWheelRef = useRef(onWheel);
  useEffect(() => { onWheelRef.current = onWheel; });
  // Direto no elemento: o `onWheel` do React é passivo, e o `preventDefault` dele não impede a rolagem de fora.
  useEffect(() => {
    const el = wrapRef.current;
    if (!el) return;
    const listen = (e: WheelEvent) => onWheelRef.current(e);
    el.addEventListener("wheel", listen, { passive: false });
    return () => el.removeEventListener("wheel", listen);
  }, []);

  return (
    <BrowserChrome
      tabs={tabs}
      error={error || streamError}
      onSelect={(id) => void act(() => callBrowserTool(pluginId, "app_tab_select", { id }), true)}
      onClose={(id) => void act(() => callBrowserTool(pluginId, "app_tab_close", { id }), true)}
      onNewTab={() => void act(() => callBrowserTool(pluginId, "app_tab_new"), true)}
      onNavigate={(target) => void act(() => callBrowserTool(pluginId, "app_navigate", target), true)}
    >
      {noticeOpen && (
        <div role="status" className="border-line bg-muted/50 text-muted-fg flex items-center justify-between gap-2 border-b px-3 py-1.5 text-xs">
          <span className="flex min-w-0 items-center gap-1.5">
            <InfoIcon aria-hidden className="size-3.5 shrink-0" />
            <span>{t("nativeBrowser.webNotice")}</span>
          </span>
          <button
            type="button"
            aria-label={t("plugins.mcpApp.dismiss")}
            className="hover:text-fg shrink-0 p-0.5"
            onClick={() => setNoticeOpen(false)}
          >
            <XIcon aria-hidden className="size-3.5" />
          </button>
        </div>
      )}
      {dialog !== null && (
        <p role="status" className="border-line border-b px-3 py-1.5 text-xs wrap-anywhere">
          {t("nativeBrowser.dismissedDialog", { text: dialog })}
        </p>
      )}
      <div
        ref={wrapRef}
        tabIndex={0}
        className="bg-bg text-muted-fg relative flex min-h-0 flex-1 items-center justify-center overflow-hidden outline-none"
        onKeyDown={(e) => {
          if (e.ctrlKey || e.metaKey || e.altKey || (e.key === "Tab" && e.shiftKey)) return;
          if (["Shift", "Control", "Alt", "Meta", "CapsLock", "Dead", "Process", "Unidentified"].includes(e.key) || /^F\d+$/.test(e.key)) return;
          e.preventDefault();
          const key = e.key;
          typingRef.current = typingRef.current.then(() => act(() => callBrowserTool(pluginId, "app_key", { key })));
        }}
      >
        {running && frameSrc ? (
          <img
            ref={imgRef}
            src={frameSrc}
            alt={t("nativeBrowser.label")}
            draggable={false}
            className="block h-full w-full cursor-pointer object-contain select-none"
            onClick={(e) => {
              wrapRef.current?.focus();
              const at = mapCoords(e.clientX, e.clientY);
              if (at) void act(() => callBrowserTool(pluginId, "app_click", at));
            }}
          />
        ) : (
          <span className="p-6 text-center text-sm">{t("nativeBrowser.empty")}</span>
        )}
      </div>
    </BrowserChrome>
  );
}

export default NativeBrowser;
