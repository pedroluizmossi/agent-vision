import { ActionMenu, copyText } from "./menus/ActionMenu";
import { createContext, lazy, Suspense, useContext, useMemo, useState, type ComponentProps } from "react";
import { useTranslation } from "react-i18next";
import { CheckIcon, CopyIcon } from "lucide-react";
import {
  defaultRemarkPlugins, defaultTranslations, Streamdown, type Components, type CustomRenderer, type CustomRendererProps,
} from "streamdown";
import { Button } from "@ui-sdk/react/button";
import { Tooltip, TooltipContent, TooltipTrigger } from "@ui-sdk/react/tooltip";
import { useHighlightedCode } from "@/hooks/use-highlighted-code";
import { linkSafety } from "@/components/ExternalLinkDialog";
import { AppLink } from "@/components/AppLink";
import { FileLink } from "@/components/FileLinks";
import { appLink } from "@/lib/app-links";
import { cx } from "@/lib/cx";
import { fileLink } from "@/lib/file-links";
import { hasPanel, PanelPlace } from "@/lib/agent-panel";
import { markdownPortal } from "@/lib/markdown-portal";
import { useMermaid } from "@/lib/mermaid";
import { useTextMotion } from "@/lib/text-motion";

const JsonRenderBlock = lazy(() => import("./json-render/JsonRenderBlock"));
const specRenderers = [{
  language: "spec",
  component: (props: CustomRendererProps) => <Suspense fallback={null}><JsonRenderBlock {...props} /></Suspense>,
}];

const markdownLabels = Object.keys(defaultTranslations);
const LOCAL_IMAGE_EXT = /\.(png|jpe?g|gif|webp|avif|svg)$/i;

type MdastNode = {
  type?: string; url?: string; alt?: string; value?: string; children?: MdastNode[];
  data?: { hName: string; hProperties: Record<string, string> };
};

/** A tag em que um link para arquivo vira: passa pelo sanitizador só com estes atributos. */
const FILE_TAG = "av-file";
/** A tag em que um link do assistente para uma tela ou para a documentação vira (`lib/app-links.ts`). */
const APP_TAG = "av-app";
// `av-callout` é o bloco de destaque de um arquivo Markdown (`lib/markdown-file.ts`).
const allowedTags = { [FILE_TAG]: ["path", "line"], [APP_TAG]: ["to"], "av-callout": ["kind"] };
const fileComponents: Components = { [FILE_TAG]: FileLink, [APP_TAG]: AppLink };

function localImagePathFromFileUrl(url: string): string | null {
  if (!url.startsWith("file://")) return null;
  let rest = url.slice("file://".length);
  if (rest.startsWith("localhost/")) rest = rest.slice("localhost".length);
  if (!rest.startsWith("/")) return null;
  const clean = rest.split(/[?#]/, 1)[0] ?? "";
  return LOCAL_IMAGE_EXT.test(clean) ? clean : null;
}

function mdastText(node: MdastNode): string {
  if (typeof node.value === "string") return node.value;
  return node.children?.map(mdastText).join("") ?? "";
}

/**
 * Converte `file://` de imagens (tanto `![](file:///...)` quanto `[nome](file:///...)`, como o Antigravity escreve)
 * em nós `image` com caminho absoluto antes do `rehype-harden` bloquear o esquema `file:`. O [`AgentImage`] e o daemon
 * conferem se o caminho está dentro da pasta da tarefa. O link para outro arquivo vira a tag do [`FileLink`]; `anyPath`:
 * também os caminhos sem `file://` (a conversa de um agent).
 */
function remarkLocalFiles({ anyPath }: { anyPath: boolean }) {
  const visit = (node: MdastNode) => {
    if (!node.children) return;
    for (let i = 0; i < node.children.length; i++) {
      const child = node.children[i]!;
      if ((child.type === "image" || child.type === "link") && typeof child.url === "string") {
        const local = localImagePathFromFileUrl(child.url);
        if (local) {
          node.children[i] = {
            type: "image",
            url: local,
            alt: child.type === "image" ? (child.alt ?? "") : mdastText(child),
          };
          continue;
        }
        if (anyPath && child.type === "link" && appLink(child.url)) {
          child.data = { hName: APP_TAG, hProperties: { to: child.url } };
          continue;
        }
        const file = child.type === "link" ? fileLink(child.url, anyPath) : null;
        if (file) {
          child.data = { hName: FILE_TAG, hProperties: { path: file.path, ...(file.line ? { line: String(file.line) } : {}) } };
        }
      }
      visit(child);
    }
  };
  return (tree: MdastNode) => { visit(tree); };
}

type Plugins = ComponentProps<typeof Streamdown>["remarkPlugins"];
const remarkPlugins: Plugins = [...Object.values(defaultRemarkPlugins), [remarkLocalFiles, { anyPath: false }]];
const agentRemarkPlugins: Plugins = [...Object.values(defaultRemarkPlugins), [remarkLocalFiles, { anyPath: true }]];

/**
 * Como as tags aparecem no Markdown de uma parte do app (as imagens na conversa de uma tarefa), sem mudar o modo de
 * leitura: o texto que chega aos poucos continua sendo completado. O objeto precisa ser estável.
 */
export const MarkdownComponents = createContext<Components | undefined>(undefined);

/**
 * Markdown do app. `live`: o texto está chegando agora (anima só o que é novo, ver `lib/text-motion.ts`);
 * `caret`: mostra o cursor no fim enquanto `live`. `components` troca como as tags aparecem (os work items); o
 * objeto precisa ser estável, e o texto é lido como pronto, sem completar o Markdown que ficou aberto. Sem ele,
 * valem os de [`MarkdownComponents`]. `renderers` troca o bloco de código de algumas linguagens e `extraRemark` acrescenta
 * plugins de remark (objetos estáveis também).
 */
export function Markdown({ text, className, live = false, caret = false, components, renderers, extraRemark }: {
  text: string;
  className?: string;
  live?: boolean;
  caret?: boolean;
  components?: Components;
  renderers?: CustomRenderer[];
  extraRemark?: Plugins;
}) {
  const { t } = useTranslation();
  const inherited = useContext(MarkdownComponents);
  const chosen = components ?? inherited;
  // Estável enquanto os de quem chama forem: senão o Streamdown refaz tudo a cada render.
  const shown = useMemo(() => (chosen ? { ...fileComponents, ...chosen } : fileComponents), [chosen]);
  const motion = useTextMotion();
  const mermaid = useMermaid(text);
  // Só na resposta de um agent: o raciocínio dele e o texto de um work item não montam painel.
  const place = useContext(PanelPlace);
  const panels = place !== null && !!inherited && !components && hasPanel(text);
  const plugins = useMemo(() => {
    const blocks = [...(panels ? specRenderers : []), ...(renderers ?? [])];
    return blocks.length ? { ...mermaid, renderers: blocks } : mermaid;
  }, [panels, mermaid, renderers]);
  const files = !components && inherited ? agentRemarkPlugins : remarkPlugins;
  const remark = useMemo(() => (extraRemark ? [...files!, ...extraRemark] : files), [files, extraRemark]);
  const translations = useMemo(
    () => Object.fromEntries(markdownLabels.map((key) => [key, t(`content.markdown.${key}`)])),
    [t],
  );
  const animate = live ? motion.animate : null;
  const showCaret = live && caret && motion.caret;
  return (
    <Streamdown
      className={cx("av-markdown text-sm leading-relaxed [&>*:first-child]:mt-0", className)}
      translations={translations}
      plugins={plugins}
      remarkPlugins={remark}
      allowedTags={allowedTags}
      portal={markdownPortal}
      linkSafety={linkSafety}
      tableMaxHeight={0}
      mode={components ? "static" : undefined}
      components={shown}
      animated={animate ?? undefined}
      isAnimating={animate !== null || showCaret}
      caret={showCaret ? "block" : undefined}
    >
      {text}
    </Streamdown>
  );
}

export function CodeBlock({
  value,
  language,
  error,
  label,
}: {
  value: string;
  language: string;
  error?: boolean;
  label: string;
}) {
  const { t } = useTranslation();
  const lines = useHighlightedCode(value, language);
  const [copied, setCopied] = useState(false);
  return (
    <ActionMenu target={{ kind: "code", text: value, copy: copyText }}>
      <figure
        className={cx(
          "group relative overflow-hidden rounded-lg border bg-[var(--av-chrome,var(--ui-background))] text-xs",
          error ? "border-danger/50 text-danger" : "border-line",
        )}
      >
        <figcaption className="sr-only">{label}</figcaption>
        <pre className="max-h-80 overflow-auto px-3 py-2.5 font-mono leading-relaxed whitespace-pre-wrap break-words">
          <code>
            {lines.map((line, i) => (
              // Linhas não têm identidade além da posição no bloco.
              <span key={i} className="block min-h-lh">
                {line}
              </span>
            ))}
          </code>
        </pre>
        <Tooltip closeOnPress={false}>
          <TooltipTrigger
            render={
              <Button
                aria-label={t("content.copyLabel", { label })}
                className="absolute top-1.5 right-1.5 opacity-0 group-hover:opacity-100 focus-visible:opacity-100"
                onClick={async () => {
                  await navigator.clipboard.writeText(value);
                  setCopied(true);
                  setTimeout(() => setCopied(false), 1500);
                }}
              />
            }
          >
            {copied ? <CheckIcon aria-hidden /> : <CopyIcon aria-hidden />}
          </TooltipTrigger>
          <TooltipContent>{t(copied ? "content.copied" : "content.copy")}</TooltipContent>
        </Tooltip>
      </figure>
    </ActionMenu>
  );
}
