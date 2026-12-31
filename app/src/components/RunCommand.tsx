// "Executar" nos blocos de comando das respostas do agent (ADR 0068). Só o clique executa: o app faz um pedido, e quem escolhe o
// terminal livre e entrega o comando, uma vez, é o daemon. O resultado aparece embaixo do bloco (`CommandRun.tsx`).
import { createContext, useContext, useRef, useState, type ComponentProps } from "react";
import { useTranslation } from "react-i18next";
import { LoaderCircleIcon, PlayIcon } from "lucide-react";
import { CodeBlock, CodeBlockCopyButton, CodeBlockDownloadButton, type CustomRenderer, type CustomRendererProps } from "streamdown";
import { toast } from "@ui-sdk/react/toast";
import { useHighlightedCode } from "@/hooks/use-highlighted-code";
import { blockName, type ToldResults } from "@/lib/command-results";
import { useDaemonShell } from "@/lib/daemon";
import {
  hiddenCharacter, isUnfinished, PLAIN, PLAIN_COMMAND, remarkPlainCommands, runsInShell, SHELL_LANGUAGES, WINDOWS_LANGUAGES, withoutLooseFence,
} from "@/lib/run-command";
import { useRunInTerminal } from "@/lib/terminals";
import { AgentImageTask } from "./AgentImage";
import { CommandRun, ICON_BUTTON, keepFocus } from "./CommandRun";
import { Markdown } from "./Content";
import { CopyButton } from "./CopyButton";
import { MessageId } from "./transcript/transcript-parts";
import { PlainButton } from "@/components/PlainButton";

/** A pasta em que o agent da conversa roda; sem ela, os blocos não têm o botão. */
export const RunFolder = createContext<string | null>(null);
/** O que o agent já recebeu dos comandos desta conversa. */
export const ToldCommands = createContext<ToldResults>(() => null);
/** O texto da resposta que contém o bloco, para saber se ele já chegou inteiro. */
const AnswerText = createContext("");

// Fora do componente: a identidade não muda, senão o Streamdown refaz tudo a cada render.
const renderers: CustomRenderer[] = [{ language: [...SHELL_LANGUAGES, ...WINDOWS_LANGUAGES, PLAIN, PLAIN_COMMAND], component: CommandBlock }];
const extraRemark = [remarkPlainCommands];

/**
 * O Markdown de uma resposta do agent. O resto da conversa (pedidos, entregas, prévias) usa o [`Markdown`] comum.
 * `arriving`: o texto ainda não chegou inteiro.
 */
export function AnswerMarkdown({ arriving = false, ...props }: Omit<ComponentProps<typeof Markdown>, "renderers" | "extraRemark"> & { arriving?: boolean }) {
  const folder = useContext(RunFolder);
  return (
    <AnswerText value={folder ? props.text : ""}>
      <Markdown {...props} text={folder && arriving ? withoutLooseFence(props.text) : props.text}
        renderers={folder ? renderers : undefined} extraRemark={folder ? extraRemark : undefined} />
    </AnswerText>
  );
}

/** O segundo clique de um duplo pode chegar depois da resposta, que é rápida num terminal já aberto. */
const HOLD_MS = 600;

/** Um comando que dá para executar, ou o mesmo bloco que o Streamdown monta. O sem linguagem aparece, copia e baixa como sem linguagem. */
function CommandBlock(props: CustomRendererProps) {
  const { code, language: found, isIncomplete, meta } = props;
  const folder = useContext(RunFolder);
  const shell = useDaemonShell(found === PLAIN_COMMAND || WINDOWS_LANGUAGES.includes(found))?.kind;
  // No `cmd` o daemon não sabe quando o comando acaba: ali o resultado fica no terminal.
  if (folder && runsInShell(found, shell)) return <RunnableBlock code={code} language={found} incomplete={isIncomplete} folder={folder} reveal={shell === "cmd"} />;
  const language = found === PLAIN || found === PLAIN_COMMAND ? "" : found;
  const startLine = Number(/startLine=(\d+)/.exec(meta ?? "")?.[1]) || undefined;
  return (
    <CodeBlock className={language && `language-${language}`} code={code} language={language} isIncomplete={isIncomplete}
      startLine={startLine} lineNumbers={!/\bnoLineNumbers\b/.test(meta ?? "")}>
      <CodeBlockDownloadButton code={code} language={language} />
      <CodeBlockCopyButton />
    </CodeBlock>
  );
}

function RunnableBlock({ code, language, incomplete, folder, reveal }: { code: string; language: string; incomplete: boolean; folder: string; reveal: boolean }) {
  const { t } = useTranslation();
  const lines = useHighlightedCode(code, WINDOWS_LANGUAGES.includes(language) ? "text" : "bash");
  const message = useContext(MessageId) ?? "";
  const block = blockName(message, code);
  return (
    <div data-streamdown="code-block" className="border-line my-4 overflow-hidden rounded-lg border">
      <div className="flex items-start gap-1 py-1.5 pr-2 pl-3">
        <pre className="min-w-0 flex-1 overflow-x-auto py-1 font-mono text-[length:var(--av-code-font-size,13px)] leading-relaxed">
          {/* Linhas não têm identidade além da posição no bloco. */}
          <code>{lines.map((line, i) => <span key={i} className="block min-h-lh">{line}</span>)}</code>
        </pre>
        {/* Da altura da primeira linha, também num comando de várias. */}
        <span className="flex h-7 shrink-0 items-center gap-1">
          <RunButton code={code} incomplete={incomplete} folder={folder} block={block} reveal={reveal} />
          <CopyButton text={code} label={t("content.markdown.copyCode")} />
        </span>
      </div>
      <CommandRun block={block} told={useContext(ToldCommands)(message, code)} />
    </div>
  );
}

function RunButton({ code, incomplete, folder, block, reveal }: { code: string; incomplete: boolean; folder: string; block: string; reveal: boolean }) {
  const { t } = useTranslation();
  const text = useContext(AnswerText);
  const runInTerminal = useRunInTerminal(useContext(AgentImageTask) ?? "");
  const [opening, setOpening] = useState(false);
  // O segundo clique também pode chegar antes de o estado mudar.
  const busy = useRef(false);
  if (!code.trim()) return null;
  const run = async () => {
    if (busy.current) return;
    const hidden = hiddenCharacter(code);
    if (hidden) {
      toast.error(t("content.run.hidden"), { description: t("content.run.hiddenDetail", { code: hidden }) });
      return;
    }
    busy.current = true;
    setOpening(true);
    await Promise.all([runInTerminal(folder, code, { block, reveal }), new Promise((resolve) => setTimeout(resolve, HOLD_MS))]);
    busy.current = false;
    setOpening(false);
  };
  const Icon = opening ? LoaderCircleIcon : PlayIcon;
  return (
    <PlainButton data-run-command aria-label={t("content.run")} title={t("content.run.in", { folder })}
      disabled={incomplete || isUnfinished(code, text)} aria-disabled={opening || undefined} aria-busy={opening || undefined}
      onMouseDown={keepFocus} onClick={() => void run()} className={ICON_BUTTON}>
      <Icon aria-hidden size={14} className={opening ? "animate-spin motion-reduce:animate-none" : undefined} />
    </PlainButton>
  );
}
