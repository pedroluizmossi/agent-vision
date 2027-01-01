import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { InfoIcon, LoaderCircleIcon, XIcon } from "lucide-react";
import { type BrowserTab, callBrowser, isBlank } from "@/lib/browser-plugin";
import { cx } from "@/lib/cx";
import { nativeBrowser, useNativeTabs, type NativePlace } from "@/lib/native-browser";
import { tauri } from "@/lib/tauri";
import { BrowserChrome, type BrowserStep } from "./browser/BrowserChrome";
import { PlainButton } from "@/components/PlainButton";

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
    // Depois do clique de um agent na página, um clique aqui leva a janela do app para cima dela. O Chromium faz isso antes ou depois
    // de avisar, então são duas vezes.
    let again: number | undefined;
    const raise = () => {
      if (owners.at(-1) !== me || last === "null") return;
      const now = () => void nativeBrowser.raise().catch(() => {});
      now();
      window.clearTimeout(again);
      again = window.setTimeout(now, 150);
    };
    window.addEventListener("pointerdown", raise, true);
    window.addEventListener("focus", raise);
    return () => {
      window.removeEventListener("pointerdown", raise, true);
      window.removeEventListener("focus", raise);
      window.clearTimeout(again);
      window.clearInterval(timer);
      observer.disconnect();
      owners.splice(owners.indexOf(me), 1);
      if (!owners.length) void nativeBrowser.place(null).catch(() => {});
    };
  }, [ref, shown]);
  return owner;
}

/** O navegador da janela: a barra é da interface, e a página é uma webview do shell por cima do espaço reservado. */
export function NativeBrowser({ pluginId }: { pluginId: string }) {
  const { t } = useTranslation();
  const tabs = useNativeTabs();
  const list = tabs.data ?? [];
  const active = list.find((tab) => tab.active);
  const page = useRef<HTMLDivElement>(null);
  const blank = isBlank(active);
  const owner = usePlacement(page, !blank);
  const [error, setError] = useState("");
  const run = (work: Promise<unknown>) => {
    setError("");
    work.then(() => tabs.refetch()).catch((e: unknown) => setError(e instanceof Error ? e.message : String(e)));
  };
  const device = active?.device;
  const place = "text-muted-fg flex items-center justify-center text-center text-sm";
  const elsewhere = owner ? null : t("nativeBrowser.elsewhere");

  return (
    <BrowserChrome
      pluginId={pluginId}
      tabs={list}
      loading={!!active?.loading}
      canBack={!!active?.can_back}
      canForward={!!active?.can_forward}
      error={error || (tabs.isError ? tabs.error?.message : "")}
      onError={setError}
      onSelect={(id) => run(nativeBrowser.select(id))}
      onClose={(ids, next) => run((async () => {
        // Antes de fechar: o shell escolheria a vizinha pela ordem dele, e não pela da tela.
        if (next) await nativeBrowser.select(next);
        for (const id of ids) await nativeBrowser.close(id);
      })())}
      onNewTab={(url) => run(nativeBrowser.open(url))}
      onNavigate={(target) => run(nativeBrowser.go(target))}
      onDevtools={(id) => run(nativeBrowser.devtools(id))}
    >
      {device ? (
        // Do tamanho escolhido, ou menor na mesma proporção: o shell encolhe o desenho até caber aqui.
        <div className="bg-muted/40 flex min-h-0 flex-1 items-center justify-center [container-type:size]">
          <div ref={page} className={place} style={{ aspectRatio: `${device[0]} / ${device[1]}`, width: `min(100cqw, ${(100 * device[0]) / device[1]}cqh, ${device[0]}px)` }}>
            {elsewhere}
          </div>
        </div>
      ) : (
        <div ref={page} className={cx(place, "min-h-0 flex-1")}>{elsewhere}</div>
      )}
    </BrowserChrome>
  );
}

interface WebState {
  running?: boolean;
  busy?: boolean;
  tabs?: BrowserTab[];
  can_back?: boolean;
  can_forward?: boolean;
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
  const [ways, setWays] = useState({ back: false, forward: false });
  // O plugin só responde quando a página abriu: enquanto isso, dá para parar.
  const [going, setGoing] = useState(0);
  const pickingRef = useRef(false);
  const hoverRef = useRef<{ x: number; y: number } | null>(null);
  const hoveringRef = useRef(false);
  const blank = isBlank(tabs.find((tab) => tab.active));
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
        void callBrowser<WebState>(pluginId, "app_resize", { width: w, height: h })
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
  }, [pluginId, running, blank]);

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
          const next = await callBrowser<WebState>(pluginId, "app_state", { capture: true, stream: true, since: seqRef.current });
          if (!alive) break;
          setStreamError("");
          if (!next.busy) {
            setRunning(!!next.running);
            if (Array.isArray(next.tabs)) setTabs(next.tabs);
            setWays((old) => (old.back === !!next.can_back && old.forward === !!next.can_forward ? old : { back: !!next.can_back, forward: !!next.can_forward }));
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
          await callBrowser<WebState>(pluginId, "app_wheel", next);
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
  }, [blank]);

  // Só ao apontar um elemento a página precisa saber onde está o ponteiro. Um pedido por vez, com o último lugar.
  const hover = async (at: { x: number; y: number } | null) => {
    if (!pickingRef.current || !at) return;
    hoverRef.current = at;
    if (hoveringRef.current) return;
    hoveringRef.current = true;
    try {
      while (hoverRef.current) {
        const next = hoverRef.current;
        hoverRef.current = null;
        await callBrowser(pluginId, "app_hover", next);
      }
    } catch {
      // O clique mostra o erro, se ele continuar.
    } finally {
      hoveringRef.current = false;
    }
  };

  const navigate = async (target: { url: string } | { action: BrowserStep }) => {
    if ("action" in target && target.action === "stop") {
      await callBrowser(pluginId, "app_stop").catch((e: unknown) => setError(e instanceof Error ? e.message : String(e)));
      return;
    }
    setGoing((n) => n + 1);
    await act(() => callBrowser<WebState>(pluginId, "app_navigate", target), true);
    setGoing((n) => n - 1);
  };

  return (
    <BrowserChrome
      pluginId={pluginId}
      tabs={tabs}
      loading={going > 0}
      canBack={ways.back}
      canForward={ways.forward}
      onPicking={(picking) => { pickingRef.current = picking; }}
      onError={setError}
      error={error || streamError}
      onSelect={(id) => void act(() => callBrowser<WebState>(pluginId, "app_tab_select", { id }), true)}
      onClose={(ids, next) => void act(async () => {
        if (next) await callBrowser(pluginId, "app_tab_select", { id: next });
        for (const id of ids) await callBrowser(pluginId, "app_tab_close", { id });
      }, true)}
      onNewTab={(url) => void act(() => callBrowser<WebState>(pluginId, "app_tab_new", url ? { url } : {}), true)}
      onNavigate={(target) => void navigate(target)}
    >
      {noticeOpen && (
        <div role="status" className="border-line bg-muted/50 text-muted-fg flex items-center justify-between gap-2 border-b px-3 py-1.5 text-xs">
          <span className="flex min-w-0 items-center gap-1.5">
            <InfoIcon aria-hidden className="size-3.5 shrink-0" />
            <span>{t("nativeBrowser.webNotice")}</span>
          </span>
          <PlainButton
            aria-label={t("plugins.mcpApp.dismiss")}
            className="hover:text-fg shrink-0 p-0.5"
            onClick={() => setNoticeOpen(false)}
          >
            <XIcon aria-hidden className="size-3.5" />
          </PlainButton>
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
          // No Windows o AltGr chega como Ctrl+Alt, e é com ele que se escreve "@" e "€".
          const shortcut = (e.ctrlKey || e.metaKey || e.altKey) && !e.getModifierState("AltGraph");
          if (shortcut || (e.key === "Tab" && e.shiftKey)) return;
          if (["Shift", "Control", "Alt", "Meta", "AltGraph", "CapsLock", "Dead", "Process", "Unidentified"].includes(e.key) || /^F\d+$/.test(e.key)) return;
          e.preventDefault();
          const key = e.key;
          typingRef.current = typingRef.current.then(() => act(() => callBrowser<WebState>(pluginId, "app_key", { key })));
        }}
      >
        {running && frameSrc ? (
          <img
            ref={imgRef}
            src={frameSrc}
            alt={t("nativeBrowser.label")}
            draggable={false}
            className="block h-full w-full cursor-pointer object-contain select-none"
            onMouseMove={(e) => void hover(mapCoords(e.clientX, e.clientY))}
            onClick={(e) => {
              wrapRef.current?.focus();
              const at = mapCoords(e.clientX, e.clientY);
              if (at) void act(() => callBrowser<WebState>(pluginId, "app_click", at));
            }}
          />
        ) : (
          <LoaderCircleIcon aria-label={t("router.loadingScreen")} className="size-5 animate-spin motion-reduce:animate-none" />
        )}
      </div>
    </BrowserChrome>
  );
}

export default NativeBrowser;
