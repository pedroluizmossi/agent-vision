import { expect, test } from "vitest";
import * as foundation from "./foundation";
import * as home from "./home";
import * as projects from "./projects";
import * as task from "./task";
import * as docbot from "./docbot";
import * as bots from "./bots";
import { EVENT_KINDS } from "@/lib/docbot";

const files = { foundation, home, projects, task, docbot, bots };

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
test("todo evento do bot de documentação tem rótulo em inglês e em português", () => {
  const missing = EVENT_KINDS.flatMap((kind) =>
    (["en", "pt"] as const).filter((language) => !(`docbot.event.${kind}` in docbot[language])).map((language) => `${language}: ${kind}`),
  );
  expect(missing).toEqual([]);
});
