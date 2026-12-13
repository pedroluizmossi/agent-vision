import { PencilIcon, Trash2Icon } from "lucide-react";
import type { LinkSummary } from "@/api";
import { resourceAction, targetReader } from "./resource";

/**
 * As operações de um vínculo entre projetos, declaradas uma vez. O alvo leva o resumo (o vínculo e os bots que o
 * usam); quem executa é o `LinkActionHost`, dono do editor e da confirmação de apagar. Criar um vínculo é o
 * formulário da tela de vínculos.
 */
export type LinkTarget = { kind: "link"; summary: LinkSummary };

export const linkOf = targetReader<LinkTarget>("link", "summary");
const link = resourceAction("link", linkOf);

export const LINK_ACTIONS = [
  link("link.edit", "links.menu.edit", PencilIcon, [0, 0]),
  // Em uso por um bot, o daemon recusa: a confirmação diz de quais bots tirar e não deixa confirmar.
  link("link.delete", "links.menu.delete", Trash2Icon, [1, 0], { destructive: true }),
];
