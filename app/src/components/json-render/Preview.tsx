import { useContext, useMemo } from "react";
import { useTranslation } from "react-i18next";
import { useQuery } from "@tanstack/react-query";
import { api } from "@/api";
import { AgentImageTask } from "@/components/AgentImage";
import { isInside } from "@/lib/agent-panel";
import { useAppearance } from "./use-appearance";

const MAX_HTML = 128 * 1024;
const TOKENS = ["background", "foreground", "muted", "muted-foreground", "border", "primary", "primary-foreground", "destructive", "radius"];

/** Só estilo escrito no próprio arquivo: nada de rede, script, formulário ou imagem de fora. */
const CSP = "default-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:";

/** O que navega, carrega ou substitui a CSP. O `sandbox` já barra quase tudo; um link ainda abriria um site na prévia. */
const REMOVED = "script,meta,base,link,iframe,frame,object,embed,animate[attributeName$=href],set[attributeName$=href]";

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

/**
 * HTML e CSS que o agent escreveu num arquivo da tarefa, num iframe com `sandbox` vazio (sem script, sem origem, sem
 * navegação) e com a CSP acima. Os tokens do tema entram como variáveis, para a prévia combinar com o app.
 */
export function Preview({ file, label, height }: { file: string; label: string; height?: number | null }) {
  const { t } = useTranslation();
  const task = useContext(AgentImageTask);
  const appearance = useAppearance();
  const allowed = isInside(file);
  const { data, error } = useQuery({
    queryKey: ["spec-preview", task, file],
    queryFn: async () => (await api.taskFile(task!, file)).text,
    enabled: !!task && allowed,
    staleTime: Number.POSITIVE_INFINITY,
    retry: false,
  });
  const page = useMemo(() => {
    if (data === undefined || data.length > MAX_HTML) return null;
    const style = getComputedStyle(document.documentElement);
    const tokens = TOKENS.map((name) => `--ui-${name}:${style.getPropertyValue(`--ui-${name}`)}`).join(";");
    return `<!doctype html><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="${CSP}">`
      + `<style>:root{${tokens};color-scheme:${appearance.startsWith("dark") ? "dark" : "light"}}html,body{height:100%;margin:0}body{display:grid;place-items:center;font:14px ${style.fontFamily.replace(/[<>]/g, "")};background:var(--ui-background);color:var(--ui-foreground)}</style>${previewBody(data)}`;
  }, [data, appearance]);
  if (!allowed || error || (data !== undefined && !page)) return <p className="text-failed text-xs">{t("agentPanel.chart.error", { label, file })}</p>;
  return page
    ? <iframe title={label} sandbox="" srcDoc={page} referrerPolicy="no-referrer" className="border-line w-full rounded-md border" style={{ height: height ?? 110 }} />
    : <div role="status" aria-label={label} className="av-shimmer bg-muted rounded-md" style={{ height: height ?? 110 }} />;
}
