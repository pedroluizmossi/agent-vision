// Os lugares da conversa (ADR 0066): cada tela entrega o conteúdo das peças que tem, e o layout do usuário
// (`lib/chat-layout.ts`) diz onde cada uma aparece. Peça sem conteúdo na tela atual é pulada.
import { useMemo, type ReactNode } from "react";
import { isPluginPiece, piecesAt, withPlugins, type BuiltinPiece, type ChatLayout, type ChatSlot, type PluginPiece } from "@/lib/chat-layout";
import { useUserSettings } from "@/lib/settings-context";
import { useContributions } from "./PluginSurfaces";

export interface ChatPieces {
  nodes: Partial<Record<BuiltinPiece, ReactNode>>;
  /** A peça de um plugin muda de forma com o lugar: botão, ou painel aberto acima do campo. */
  plugin?: (id: PluginPiece, slot: ChatSlot) => ReactNode;
}

/** O layout em vigor, já com as peças dos plugins ligados. */
export function useChatLayout(): ChatLayout {
  const layout = useUserSettings().chatLayout;
  const plugins = useContributions("chat");
  return useMemo(() => withPlugins(layout, plugins), [layout, plugins]);
}

// Botões do cabeçalho têm contorno e altura próprios; no campo e na linha seguem os vizinhos.
const GUEST: Partial<Record<ChatSlot, string>> = {
  tools: "contents text-sm [&_button]:h-8 [&_button]:border-transparent [&_button]:bg-transparent [&_button]:px-1.5 [&_button]:text-sm [&_button]:shadow-none",
  line: "contents [&_button]:h-6 [&_button]:border-transparent [&_button]:bg-transparent [&_button]:px-0 [&_button]:text-[11px] [&_button]:shadow-none [&_svg]:size-3",
};
GUEST.send = GUEST.tools;

/**
 * O conteúdo de um lugar; `null` quando nada ali tem o que mostrar. `guests` são as peças de outra parte da tela.
 * `data-piece` é por onde o estilo próprio do usuário acha a peça (ADR 0067); o invólucro não tem caixa.
 */
export function chatSlot(layout: ChatLayout, slot: ChatSlot, own: ChatPieces, guests?: ChatPieces): ReactNode[] | null {
  const out: ReactNode[] = [];
  for (const id of piecesAt(layout, slot)) {
    if (isPluginPiece(id)) {
      const node = (own.plugin ?? guests?.plugin)?.(id, slot);
      if (node) out.push(<span key={id} data-piece={id} className="contents">{node}</span>);
      continue;
    }
    const key = id as BuiltinPiece;
    if (own.nodes[key]) out.push(<span key={id} data-piece={id} className="contents">{own.nodes[key]}</span>);
    else if (guests?.nodes[key]) out.push(<span key={id} data-piece={id} className={GUEST[slot]}>{guests.nodes[key]}</span>);
  }
  return out.length ? out : null;
}
