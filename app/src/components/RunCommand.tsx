// "Executar no terminal" nos blocos de comando das respostas do agent (ADR 0068). Só o clique executa: o app faz um
// pedido, e quem escolhe o terminal livre e entrega o comando, uma vez, é o daemon.
import { createContext, useContext, useRef, useState, type ComponentProps } from "react";
import { useTranslation } from "react-i18next";
import { LoaderCircleIcon, SquareTerminalIcon } from "lucide-react";
import { CodeBlock, CodeBlockCopyButton, CodeBlockDownloadButton, type CustomRenderer, type CustomRendererProps } from "streamdown";
import { toast } from "@ui-sdk/react/toast";
import { useDaemonShell } from "@/lib/daemon";
import {
  hiddenCharacter, isUnfinished, PLAIN, PLAIN_COMMAND, remarkPlainCommands, runsInShell, SHELL_LANGUAGES, WINDOWS_LANGUAGES, withoutLooseFence,
} from "@/lib/run-command";
import { useRunInTerminal } from "@/lib/terminals";
import { AgentImageTask } from "./AgentImage";
import { Markdown } from "./Content";
import { PlainButton } from "@/components/PlainButton";

/** A pasta em que o agent da conversa roda; sem ela, os blocos não têm o botão. */
export const RunFolder = createContext<string | null>(null);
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

/** O bloco de código do Streamdown. O botão de executar dele leva `data-run-command`. */
export const RUN_BLOCK = '[data-streamdown="code-block"]';

/** O segundo clique de um duplo pode chegar depois da resposta, que é rápida num terminal já aberto. */
const HOLD_MS = 600;

/** O mesmo bloco que o Streamdown monta, com um botão a mais. O sem linguagem aparece, copia e baixa como sem linguagem. */
function CommandBlock({ code, language: found, isIncomplete, meta }: CustomRendererProps) {
  const language = found === PLAIN || found === PLAIN_COMMAND ? "" : found;
  const startLine = Number(/startLine=(\d+)/.exec(meta ?? "")?.[1]) || undefined;
  return (
    <CodeBlock className={language && `language-${language}`} code={code} language={language} isIncomplete={isIncomplete}
      startLine={startLine} lineNumbers={!/\bnoLineNumbers\b/.test(meta ?? "")}>
      <CodeBlockDownloadButton code={code} language={language} />
      <CodeBlockCopyButton />
      <RunButton code={code} language={found} incomplete={isIncomplete} />
    </CodeBlock>
  );
}

function RunButton({ code, language, incomplete }: { code: string; language: string; incomplete: boolean }) {
  const { t } = useTranslation();
  const folder = useContext(RunFolder);
  const text = useContext(AnswerText);
  const shell = useDaemonShell(language === PLAIN_COMMAND || WINDOWS_LANGUAGES.includes(language))?.kind;
  const runInTerminal = useRunInTerminal(useContext(AgentImageTask) ?? "");
  const [opening, setOpening] = useState(false);
  // O segundo clique também pode chegar antes de o estado mudar.
  const busy = useRef(false);
  if (!folder || !code.trim() || !runsInShell(language, shell)) return null;
  const run = async () => {
    if (busy.current) return;
    const hidden = hiddenCharacter(code);
    if (hidden) {
      toast.error(t("content.run.hidden"), { description: t("content.run.hiddenDetail", { code: hidden }) });
      return;
    }
    busy.current = true;
    setOpening(true);
    await Promise.all([runInTerminal(folder, code), new Promise((resolve) => setTimeout(resolve, HOLD_MS))]);
    busy.current = false;
    setOpening(false);
  };
  const Icon = opening ? LoaderCircleIcon : SquareTerminalIcon;
  return (
    <PlainButton data-run-command aria-label={t("content.run")} title={t("content.run.in", { folder })}
      disabled={incomplete || isUnfinished(code, text)} aria-disabled={opening || undefined} aria-busy={opening || undefined}
      onClick={() => void run()}
      className="text-muted-fg hover:text-fg cursor-pointer p-1 transition-all disabled:cursor-not-allowed disabled:opacity-50 aria-disabled:cursor-progress">
      <Icon aria-hidden size={14} className={opening ? "animate-spin motion-reduce:animate-none" : undefined} />
    </PlainButton>
  );
}
