import { useContext, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQuery } from "@tanstack/react-query";
import { api } from "@/api";
import { AgentImageTask } from "@/components/AgentImage";
import { isInside, PanelPlace } from "@/lib/agent-panel";
import { useAppearance } from "./use-appearance";

const MAX_HTML = 128 * 1024;
const MIN_HEIGHT = 40;
const MAX_HEIGHT = 720;
const TOKENS = ["background", "foreground", "muted", "muted-foreground", "border", "primary", "primary-foreground", "destructive", "radius"];

/** O que navega ou tenta carregar de fora. A CSP da página já barra a rede; um link ainda trocaria a prévia por um site. */
const REMOVED = "script[src],meta,base,link,iframe,frame,object,embed,animate[attributeName$=href],set[attributeName$=href]";

export function previewBody(html: string): string {
  const page = new DOMParser().parseFromString(html, "text/html");
  for (const element of page.querySelectorAll(REMOVED)) element.remove();
  for (const element of page.querySelectorAll("*")) {
    for (const { name, value } of [...element.attributes]) {
      if (/(^|:)href$|^(action|formaction|ping)$/i.test(name) && !value.trim().startsWith("#")) element.removeAttribute(name);
    }
  }
  return page.head.innerHTML + page.body.innerHTML;
}

/** Os tokens do tema viram variáveis da prévia, para ela combinar com o app. */
function themeOf(appearance: string) {
  const style = getComputedStyle(document.documentElement);
  return {
    tokens: Object.fromEntries(TOKENS.map((name) => [`--ui-${name}`, style.getPropertyValue(`--ui-${name}`)])),
    scheme: appearance.startsWith("dark") ? "dark" : "light",
    font: style.fontFamily,
  };
}

/**
 * HTML, CSS e script que o agent escreveu num arquivo da tarefa. Rodam na página isolada do daemon (`routes/panels.rs`): origem
 * própria, sem rede e sem acesso ao app. Dela só voltam a altura do conteúdo e o texto de um erro.
 */
export function Preview({ file, label, height }: { file: string; label: string; height?: number | null }) {
  const { t } = useTranslation();
  const task = useContext(AgentImageTask);
  const place = useContext(PanelPlace);
  const appearance = useAppearance();
  const frame = useRef<HTMLIFrameElement>(null);
  const [ready, setReady] = useState(false);
  const [content, setContent] = useState(0);
  const [broken, setBroken] = useState<string | null>(null);
  const allowed = isInside(file);
  const { data, error } = useQuery({
    queryKey: ["spec-preview", task, file, place],
    queryFn: async () => (await api.taskFile(task!, file)).text,
    enabled: !!task && allowed,
    staleTime: Number.POSITIVE_INFINITY,
    retry: false,
  });
  const html = useMemo(() => (data === undefined || data.length > MAX_HTML ? null : previewBody(data)), [data]);

  useEffect(() => {
    const listen = (event: MessageEvent) => {
      if (!frame.current || event.source !== frame.current.contentWindow) return;
      const said = (event.data as { preview?: { ready?: unknown; height?: unknown; error?: unknown } } | null)?.preview;
      if (!said) return;
      if (said.ready === true) setReady(true);
      if (typeof said.height === "number" && Number.isFinite(said.height)) setContent(said.height);
      if (typeof said.error === "string") setBroken(said.error.slice(0, 200));
    };
    window.addEventListener("message", listen);
    return () => window.removeEventListener("message", listen);
  }, []);
  // A origem da página é opaca: não há outro destino para nomear. O que vai é o arquivo do agent e as cores do tema.
  useEffect(() => {
    if (ready && html !== null) frame.current?.contentWindow?.postMessage({ theme: themeOf(appearance), html }, "*");
  }, [ready, html, appearance]);

  if (!allowed || error || (data !== undefined && html === null)) return <p className="text-failed text-xs">{t("agentPanel.chart.error", { label, file })}</p>;
  const tall = Math.min(MAX_HEIGHT, Math.max(MIN_HEIGHT, height ?? 0, content));
  return (
    <div className="min-w-0">
      <iframe ref={frame} title={label} sandbox="allow-scripts" src={api.previewFrame()} referrerPolicy="no-referrer"
        className="border-line block w-full rounded-md border" style={{ height: tall }} />
      {broken && <p className="text-failed mt-1 text-xs wrap-anywhere">{t("agentPanel.previewError", { reason: broken })}</p>}
    </div>
  );
}
