import { createContext } from "react";

/** `spec` também é a linguagem dos pacotes RPM: só vira painel o que começa como um. */
const PANEL = /(?:^|\n)[ \t]*(?:`{3,}|~{3,})spec[^\n]*\n\s*\{\s*"(?:op|root|state|elements)"/;
/** Os painéis de uma resposta que o daemon recusou (por `panelId`) e o que ele pediu ao agent. */
export interface PanelRefusal { panels: string[]; problems: string[]; attempt: number; max: number }

/**
 * A mensagem que está sendo desenhada, pelo id dela. É parte da identidade do painel (o mesmo formulário mandado duas
 * vezes são dois) e, sem ela, nada vira painel: o raciocínio do agent mostra o bloco como código.
 */
export const PanelPlace = createContext<string | null>(null);

/** O que foi recusado na resposta que está sendo desenhada. */
export const RefusedPanels = createContext<PanelRefusal | null>(null);

export const hasPanel = (text: string) => PANEL.test(text);

/** Caminho relativo à pasta da tarefa, sem sair dela. O daemon confere de novo. */
export const isInside = (path: string) => !!path && !/^([a-z]+:|[\\/])/i.test(path) && !path.split(/[\\/]/).includes("..");
