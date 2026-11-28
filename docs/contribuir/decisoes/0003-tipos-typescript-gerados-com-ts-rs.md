# 0003. Tipos do TypeScript gerados dos tipos Rust com ts-rs

- **Estado:** aceita
- **Data:** 2026-11-25 (commit `3f805db`)

## Contexto

O app repetia à mão, em `app/src/api.ts`, os tipos que a API do daemon devolve. As cópias divergiam do
Rust: quando a geração foi ligada, apareceram campos que o daemon sempre envia marcados como opcionais
e um campo (`account` em `LocalSession`) que faltava.

## Decisão

Os tipos que a API devolve levam `#[derive(ts_rs::TS)]` e `#[ts(export, export_to = "core.ts")]`. O
`cargo test` grava `app/src/bindings/core.ts` (configurado em `.cargo/config.toml`), e `api.ts` e
`lib/sessions.ts` reexportam de lá.

## Consequências

- Mudou um desses tipos? Rode `cargo test -p av-core export_bindings` e commite o arquivo gerado. O CI
  falha se ele ficar diferente.
- O arquivo é reescrito com os tipos exportados **naquela execução**: um `cargo test -p av-core` com outro
  filtro (`cargo test -p av-core skills`) grava um `core.ts` só com os tipos dos testes que rodaram. Se
  isso acontecer, rode de novo o `export_bindings` sem filtro de módulo antes de commitar.
- Um tipo novo que vai para o app ganha os dois atributos, e os tipos que ele usa também.
- Só o core gera (cada crate testa num processo próprio e o export reescreve o arquivo). Os tipos montados
  no daemon e os de query string (`TaskFilter`, `SystemInfo`, `TerminalInfo`...) continuam escritos à mão
  no `api.ts`.
- Detalhes de mapeamento: `skip_serializing_if` só vira `?:` com `default` junto (sem ele, use
  `#[ts(optional)]`); `serde_json::Value` leva `#[ts(type = "unknown")]`; nome diferente no TS usa
  `#[ts(rename = "...")]`.
- Para envio, `TaskSpecInput` exige só `agent`, `prompt` e `cwd`. Os testes do app usam os valores
  padrão de `app/src/test/fixtures.ts`, onde entra todo campo obrigatório novo.
