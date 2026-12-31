import { readFileSync, readdirSync } from "node:fs";
import * as vault from "./vault";
import * as workflows from "./workflows";
import * as store from "./store";
import { expect, test } from "vitest";
import * as foundation from "./foundation";
import * as home from "./home";
import * as projects from "./projects";
import * as task from "./task";
import * as botLinks from "./bot-links";
import * as bots from "./bots";
import * as memory from "./memory";
import * as rules from "./rules";
import official from "@/bindings/providers.json";
import { BOT_TEMPLATES } from "@/lib/bots";

const files = { store, vault, workflows, foundation, home, projects, task, botLinks, bots, memory, rules };

// O i18n junta os arquivos num dicionário só: uma chave repetida em dois arquivos faz um texto
// sobrescrever o outro sem erro nenhum (o título do Resumo do dia já virou "Resumo" assim).
test("nenhuma chave de texto se repete entre os arquivos de idioma", () => {
  for (const language of ["en", "pt"] as const) {
    const owner = new Map<string, string>();
    const repeated: string[] = [];
    for (const [name, file] of Object.entries(files)) {
      for (const key of Object.keys(file[language])) {
        const first = owner.get(key);
        if (first) repeated.push(`${key} (${first} e ${name})`);
        else owner.set(key, name);
      }
    }
    expect(repeated, language).toEqual([]);
  }
});

// O histórico do bot mostra o rótulo do `kind` em todo idioma (o texto do evento só vem em português).
test("todo evento do bot tem rótulo em inglês e em português", () => {
  const missing = ["trigger_fired", "trigger_failed"].flatMap((kind) =>
    (["en", "pt"] as const).filter((language) => !(`botLinks.event.${kind}` in botLinks[language])).map((language) => `${language}: ${kind}`),
  );
  expect(missing).toEqual([]);
});

// O seletor de modelos (estado vazio e primeiro passo do Novo bot) mostra título e texto de cada modelo.
test("todo modelo de bot tem título e texto em inglês e em português", () => {
  const missing = BOT_TEMPLATES.flatMap((id) =>
    (["en", "pt"] as const).flatMap((language) =>
      (["title", "text"] as const)
        .map((part) => `bots.templates.${id}.${part}`)
        .filter((key) => !(key in bots[language]))
        .map((key) => `${language}: ${key}`),
    ),
  );
  expect(missing).toEqual([]);
});

// A missão do modelo vai para o campo Missão do assistente: vazia, o i18next devolveria a chave crua.
test("todo modelo de bot (menos o em branco) tem missão em inglês e em português", () => {
  const missing = BOT_TEMPLATES.filter((id) => id !== "blank").flatMap((id) =>
    (["en", "pt"] as const)
      .filter((language) => !(bots[language] as Record<string, string>)[`bots.template.${id}.instructions`]?.trim())
      .map((language) => `${language}: ${id}`),
  );
  expect(missing).toEqual([]);
});

// Em português o i18next usa a categoria `many` (números grandes, como 1.000.000): sem ela, a chave
// cai no texto cru. Todo plural em pt precisa de `_one`, `_many` e `_other`.
test("todo plural em português tem _one, _many e _other", () => {
  const missing = Object.entries(files).flatMap(([name, file]) => {
    const keys = Object.keys(file.pt);
    const bases = new Set(keys.filter((k) => /_(one|other)$/.test(k)).map((k) => k.replace(/_(one|other)$/, "")));
    return [...bases].flatMap((base) =>
      ["_one", "_many", "_other"].filter((suffix) => !keys.includes(base + suffix)).map((suffix) => `${name}: ${base}${suffix}`),
    );
  });
  expect(missing).toEqual([]);
});

// Chave que não existe aparece crua na tela, nos dois idiomas. Só as escritas por extenso; as montadas ficam de fora.
test("toda chave de texto escrita no código existe em inglês e em português", () => {
  const src = `${process.cwd()}/src`;
  const sources = (readdirSync(src, { recursive: true }) as string[]).filter((f) => /\.tsx?$/.test(f) && !/\.test\.tsx?$|^(locales|test|bindings)\//.test(f.replaceAll("\\", "/")));
  const known = (["en", "pt"] as const).map((language) => new Set(Object.values(files).flatMap((file) => Object.keys(file[language]).flatMap((key) => [key, key.replace(/_(zero|one|many|other)$/, "")]))));
  const missing = sources.flatMap((file) =>
    [...readFileSync(`${src}/${file}`, "utf8").matchAll(/\bt\(\s*(?:[^"'`(),]*\?\s*)?"([\w-]+(?:\.[\w-]+)+)"(?:\s*:\s*"([\w-]+(?:\.[\w-]+)+)")?/g)]
      .flatMap((match) => [match[1], match[2]])
      .filter((key) => key && !known.every((keys) => keys.has(key)))
      .map((key) => `${file}: ${key}`),
  );
  expect(missing).toEqual([]);
});

// Os rótulos montados com o valor do daemon não passam pelo teste acima.
test("toda capacidade de um provedor tem rótulo em inglês e em português", () => {
  const missing = [...new Set(official.flatMap((provider) => provider.capabilities))].flatMap((capability) =>
    (["en", "pt"] as const).filter((language) => !(`integrations.capability.${capability}` in projects[language])).map((language) => `${language}: ${capability}`),
  );
  expect(missing).toEqual([]);
});
