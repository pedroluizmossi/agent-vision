import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { expect, test } from "vitest";
import "@/lib/app-actions";
import { actionCatalog, type ActionCategory, type ActionDef, type TargetKind } from "@/lib/actions";
import i18n from "@/lib/i18n";
import { formatBinding, GLOBAL_SCOPE } from "@/lib/keymap";

/**
 * Gera `docs/referencia/atalhos.md` a partir do catálogo de ações (`defineActions`), com os rótulos
 * em português. O teste só confere o arquivo, salvo com `UPDATE_REFERENCE_DOCS=1`.
 */

// O vitest roda com a raiz em `app/`.
const PATH = "../docs/referencia/atalhos.md";

const CATEGORIES: ActionCategory[] = ["go", "view", "window", "tasks", "services", "terminal", "help", "board"];

const SCOPES: Record<string, string> = {
  [GLOBAL_SCOPE]: "Valem no app todo, com o foco fora de campos de texto, do editor e do terminal (a não ser onde a coluna **Também com o foco em** diz o contrário).",
  board: "Valem na tela do quadro (`#/board`).",
  "tool:services": "Valem com o foco na janela **Serviços** e agem no serviço escolhido nela.",
  terminal: "Valem com o foco num terminal (a tela dele ou a aba do painel) e agem nele. Copiar, colar e quebrar linha estão em [Terminais](../guias/app/terminais.md#atalhos-no-terminal).",
  conversation: "Valem com o foco no campo de uma conversa (tela da tarefa, painel de chats, conversa do projeto).",
  files: "Valem com o foco num arquivo aberto no app, e a rodinha (`Scroll`), com o mouse sobre ele. Salvar é só para um arquivo [em edição](../guias/arquivos-da-tarefa.md#editar-um-arquivo).",
};

const SCOPE_TITLES: Record<string, string> = {
  [GLOBAL_SCOPE]: "Globais",
  board: "Quadro",
  "tool:services": "Janela Serviços",
  terminal: "Terminal",
  files: "Arquivo aberto",
  conversation: "Campo da conversa",
};

const TARGETS: Record<TargetKind, string> = { input: "campo de texto", editor: "editor", terminal: "terminal" };

const cell = (text: string) => text.replace(/[\\|]/g, "\\$&");

function keys(def: ActionDef): string {
  if (!def.keys?.length) return "-";
  return def.keys
    .map((binding) => formatBinding(binding, false).map((chord) => `\`${chord}\``).join(" depois "))
    .join(" ou ");
}

function render(): string {
  const t = i18n.getFixedT("pt-BR");
  const catalog = actionCatalog();
  const scopes = [...new Set(catalog.map((def) => def.scope ?? GLOBAL_SCOPE))].sort((a, b) =>
    a === GLOBAL_SCOPE ? -1 : b === GLOBAL_SCOPE ? 1 : a.localeCompare(b),
  );
  const out: string[] = [
    "---",
    "id: atalhos",
    "title_en: Keyboard shortcuts",
    "category: reference",
    "order: 60",
    "icon: Keyboard",
    "---",
    "",
    "# Atalhos de teclado",
    "",
    "<!-- Arquivo gerado: não edite à mão. -->",
    "",
    "> **Página gerada** a partir do catálogo de ações do app (`app/src/lib/app-actions.ts`, `defineActions`) pelo " +
      "teste `app/src/docs-atalhos.test.ts`, com os rótulos em português de `app/src/locales/`. Para mudar, mude o " +
      "catálogo ou os textos e regenere com `UPDATE_REFERENCE_DOCS=1 pnpm vitest run src/docs-atalhos.test.ts` (na pasta `app/`); o CI falha " +
      "se o arquivo commitado ficar diferente.",
    "",
    "Todas as ações do app, com as teclas padrão e onde cada uma vale. O usuário muda as teclas em " +
      "**Configurações → Atalhos** (uma ação pode ficar sem tecla); a paleta de comandos e a ajuda do `?` mostram as " +
      "teclas em uso. Como usar a paleta e os atalhos: [atalhos e paleta](../guias/app/atalhos-e-paleta.md).",
    "",
    "- `Ctrl` vale `⌘` no macOS, e `Alt` vale `⌥`.",
    "- `G` depois `H` é uma sequência: aperte uma tecla e depois a outra.",
    "- Num escopo interno (o quadro, uma janela), a tecla do escopo tem a vez sobre a mesma tecla global.",
    "- **Na paleta**: a ação aparece na paleta de comandos quando há quem a trate.",
    "",
  ];
  for (const scope of scopes) {
    const defs = catalog
      .filter((def) => (def.scope ?? GLOBAL_SCOPE) === scope)
      .sort((a, b) => CATEGORIES.indexOf(a.category) - CATEGORIES.indexOf(b.category));
    out.push(`## ${SCOPE_TITLES[scope] ?? `Escopo \`${scope}\``}`, "");
    out.push(`Escopo \`${scope}\`. ${SCOPES[scope] ?? ""}`.trim(), "");
    out.push("| Ação | Teclas padrão | Grupo | Também com o foco em | Na paleta | Id |", "|---|---|---|---|---|---|");
    for (const def of defs) {
      const label = t(def.description ?? def.title);
      const allow = def.allowIn?.length ? def.allowIn.map((target) => TARGETS[target]).join(", ") : "-";
      const palette = def.palette === false ? "não" : "sim";
      out.push(
        `| ${cell(label)} | ${keys(def)} | ${cell(t(`keymap.category.${def.category}`))} | ${allow} | ${palette} | \`${def.id}\` |`,
      );
    }
    out.push("");
  }
  return out.join("\n");
}

test("referência de atalhos em dia (docs/referencia/atalhos.md)", () => {
  const page = render();
  // Toda ação tem rótulo em português: a chave não pode sair crua.
  for (const def of actionCatalog()) {
    const key = def.description ?? def.title;
    expect(i18n.getFixedT("pt-BR")(key), def.id).not.toBe(key);
    expect(page).toContain(`\`${def.id}\``);
  }
  const current = existsSync(PATH) ? readFileSync(PATH, "utf8") : null;
  if (current === page) return;
  if (process.env.UPDATE_REFERENCE_DOCS === "1") {
    mkdirSync("../docs/referencia", { recursive: true });
    writeFileSync(PATH, page);
    return;
  }
  expect(current, "Rode `UPDATE_REFERENCE_DOCS=1 pnpm vitest run src/docs-atalhos.test.ts` na pasta app/.").toBe(page);
});
