// O mini chat no cartão do Canvas: a versão estreita da conversa (`ChatView`), a mesma do Assistente e do painel ao lado.
import { memo, useEffect, useState, type ComponentType, type DragEvent } from "react";
import { useTranslation } from "react-i18next";
import { MessageSquareIcon, XIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import type { Task } from "@/api";
import { cx } from "@/lib/cx";
import { StillText } from "@/lib/text-motion";
import { SubtaskScope } from "../SubtaskPanel";

type Chat = ComponentType<{ task: Task; compact: "card"; field: boolean }>;

let turn: Promise<unknown> = Promise.resolve();
/** Um chat por vez: abrir muitos juntos numa montagem só travaria a tela até o último. */
const inTurn = () => (turn = turn.then(() => new Promise((next) => setTimeout(next))));

/**
 * O `ChatView`, quando chega a vez deste cartão. Carrega sob demanda (ele usa o `Transcript`, que chega de volta aos cartões), mas
 * sem `lazy`: o React monta o que sai de um `Suspense` em fatias e recomeça do zero a cada atualização da página. Com os outros
 * chats recebendo texto a cada quadro, a montagem não acabaria.
 */
function useChatView(): Chat | null {
  const [view, setView] = useState<{ Chat: Chat } | null>(null);
  useEffect(() => {
    let gone = false;
    void import("../ChatView").then(async ({ ChatView }) => {
      await inTurn();
      if (!gone) setView({ Chat: ChatView });
    });
    return () => { gone = true; };
  }, []);
  return view?.Chat ?? null;
}

const fieldOf = (section: HTMLElement) => section.querySelector<HTMLFormElement>("form[data-scope=conversation]");

/** Num cartão pequeno, mirar no campo é difícil: o arquivo solto em qualquer ponto da conversa vai para o campo dela. */
const dropAnywhere = {
  onDragOver: (e: DragEvent<HTMLElement>) => {
    if (e.dataTransfer.types.includes("Files") && fieldOf(e.currentTarget)) e.preventDefault();
  },
  onDrop: (e: DragEvent<HTMLElement>) => {
    const field = fieldOf(e.currentTarget);
    // O que caiu no próprio campo ele já recebeu.
    if (!e.dataTransfer.files.length || !field || field.contains(e.target as Node)) return;
    e.preventDefault();
    field.dispatchEvent(new window.DragEvent("drop", { bubbles: true, cancelable: true, dataTransfer: e.dataTransfer }));
  },
};

/**
 * `memo`: o Canvas se redesenha ao arrastar, ao chegar uma tarefa e a cada tique do relógio, e nada disso é da conversa. O texto
 * de cada chat chega pela consulta dele, sem passar pelo Canvas. As classes `no*` são do React Flow: aqui dentro a roda rola o
 * chat, arrastar seleciona o texto e as teclas são da conversa.
 */
export const CardChat = memo(function CardChat({ task, name, beside }: { task: Task; name: string; beside: boolean }) {
  const { t } = useTranslation();
  const Chat = useChatView();
  return (
    <section aria-label={t("live.board.chat", { name })} {...dropAnywhere}
      className="nodrag nopan nowheel nokey border-line pointer-events-auto min-h-0 flex-1 cursor-auto overflow-hidden border-t select-text">
      {Chat
        ? <StillText value><SubtaskScope value={null}><Chat task={task} compact="card" field={!beside} /></SubtaskScope></StillText>
        : <p role="status" className="av-shimmer text-muted-fg p-3 text-sm">{t("comms.loading")}</p>}
    </section>
  );
});

/** O mesmo botão abre e fecha, para o foco não se perder. */
export function CardChatButton({ open, name, onToggle }: { open: boolean; name: string; onToggle: () => void }) {
  const { t } = useTranslation();
  const label = t(open ? "live.chat.close" : "live.chat.open", { name });
  const Icon = open ? XIcon : MessageSquareIcon;
  return (
    <Button aria-expanded={open} aria-label={label} title={label} onClick={onToggle}
      className={cx("nodrag text-muted-fg hover:text-fg pointer-events-auto absolute end-7 size-6 border-transparent bg-transparent p-0 shadow-none", open ? "top-1.5" : "bottom-1")}>
      <Icon aria-hidden className="size-3.5" />
    </Button>
  );
}
