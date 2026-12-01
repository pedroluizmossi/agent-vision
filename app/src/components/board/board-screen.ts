/** O que o Quadro entrega a cada visão. */
export interface BoardScreenProps {
  /** Projeto do quadro; sem ele, todos. */
  projectId?: string;
  /** Busca já com atraso; vale para as três visões. */
  q?: string;
  /** Item aberto no painel de detalhe. */
  itemId?: string;
  /** Abre (ou fecha, com `null`) o item no painel de detalhe. */
  onItem: (id: string | null) => void;
}
