/** `spec` também é a linguagem dos pacotes RPM: só vira painel o que começa como um. */
const PANEL = /(?:^|\n)[ \t]*(?:`{3,}|~{3,})spec[^\n]*\n\s*\{\s*"(?:op|root|state|elements)"/;
export const hasPanel = (text: string) => PANEL.test(text);

/** Caminho relativo à pasta da tarefa, sem sair dela. O daemon confere de novo. */
export const isInside = (path: string) => !!path && !/^([a-z]+:|[\\/])/i.test(path) && !path.split(/[\\/]/).includes("..");
