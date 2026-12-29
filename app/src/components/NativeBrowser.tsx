import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { ArrowLeftIcon, ArrowRightIcon, LoaderCircleIcon, MessageSquarePlusIcon, PlusIcon, RotateCwIcon, XIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Input } from "@ui-sdk/react/input";
import { cx } from "@/lib/cx";
import { getActiveCompose } from "@/lib/mcp-apps";
import { nativeBrowser, useNativeTabs, type NativePlace } from "@/lib/native-browser";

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

/** O navegador da janela: a barra é da interface, e a página é uma webview do shell por cima do espaço reservado. */
export function NativeBrowser() {
  const { t } = useTranslation();
  const tabs = useNativeTabs();
  const list = tabs.data ?? [];
  const active = list.find((tab) => tab.active);
  const page = useRef<HTMLDivElement>(null);
  const owner = usePlacement(page, !!active);
  const [draft, setDraft] = useState<string | null>(null);
  const [error, setError] = useState("");
  const run = (work: Promise<unknown>) => {
    setError("");
    work.then(() => tabs.refetch()).catch((e: unknown) => setError(e instanceof Error ? e.message : String(e)));
  };
  const address = active?.url === "about:blank" ? "" : active?.url ?? "";
  const name = (tab: { title: string; url: string }) =>
    tab.title || (tab.url && tab.url !== "about:blank" ? tab.url : t("nativeBrowser.newTab"));
  const send = () => {
    if (active) getActiveCompose()?.insert(t("nativeBrowser.reference", { title: name(active), url: active.url }));
  };

  return (
    <section className="flex h-full min-h-0 flex-col" aria-label={t("nativeBrowser.label")}>
      <div className="border-line bg-muted/40 flex items-center gap-1 overflow-x-auto border-b px-2 pt-1.5 [scrollbar-width:thin]">
        {list.map((tab) => (
          <div key={tab.id} className={cx("flex max-w-48 shrink-0 items-center rounded-t-md border border-b-0 text-xs",
            tab.active ? "border-line bg-bg text-fg" : "text-muted-fg border-transparent")}>
            <button type="button" aria-pressed={tab.active} title={name(tab)} className="flex min-w-0 items-center gap-1.5 px-2 py-1.5"
              onClick={() => run(nativeBrowser.select(tab.id))}>
              {tab.loading && <LoaderCircleIcon aria-hidden className="size-3 shrink-0 animate-spin motion-reduce:animate-none" />}
              <span className="truncate">{name(tab)}</span>
            </button>
            <button type="button" aria-label={t("nativeBrowser.closeTab", { title: name(tab) })} className="hover:text-fg pr-1.5"
              onClick={() => run(nativeBrowser.close(tab.id))}>
              <XIcon aria-hidden className="size-3" />
            </button>
          </div>
        ))}
        <Button aria-label={t("nativeBrowser.newTab")} title={t("nativeBrowser.newTab")} className="mb-1 border-transparent bg-transparent px-1.5 shadow-none"
          onClick={() => run(nativeBrowser.open())}>
          <PlusIcon aria-hidden className="size-3.5" />
        </Button>
      </div>
      <form className="border-line flex items-center gap-1 border-b px-2 py-1.5" onSubmit={(e) => {
        e.preventDefault();
        const url = (draft ?? address).trim();
        if (!url) return;
        setDraft(null);
        run(nativeBrowser.go({ url }));
      }}>
        {([["back", ArrowLeftIcon], ["forward", ArrowRightIcon], ["reload", RotateCwIcon]] as const).map(([action, Icon]) => (
          <Button key={action} aria-label={t(`nativeBrowser.${action}`)} title={t(`nativeBrowser.${action}`)} disabled={!active}
            className="px-1.5" onClick={() => run(nativeBrowser.go({ action }))}>
            <Icon aria-hidden className="size-3.5" />
          </Button>
        ))}
        <Input aria-label={t("nativeBrowser.address")} placeholder="https://" className="min-w-0 flex-1" value={draft ?? address}
          onChange={(e) => setDraft(e.target.value)} onFocus={(e) => e.target.select()} onBlur={() => setDraft(null)} />
        <Button aria-label={t("nativeBrowser.send")} title={t("nativeBrowser.send")} disabled={!address} className="px-1.5" onClick={send}>
          <MessageSquarePlusIcon aria-hidden className="size-3.5" />
        </Button>
      </form>
      {(error || tabs.isError) && <p role="alert" className="text-failed border-line border-b px-3 py-1.5 text-xs wrap-anywhere">{error || tabs.error?.message}</p>}
      <div ref={page} className="text-muted-fg flex min-h-0 flex-1 items-center justify-center p-6 text-center text-sm">
        {active ? (owner ? null : t("nativeBrowser.elsewhere")) : t("nativeBrowser.empty")}
      </div>
    </section>
  );
}

export default NativeBrowser;
