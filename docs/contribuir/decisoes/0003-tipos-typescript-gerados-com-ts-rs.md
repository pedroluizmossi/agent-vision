# 0003. Tipos do TypeScript gerados dos tipos Rust com ts-rs

- **Estado:** aceita
- **Data:** 2026-11-25 (commit `3f805db`)

## Contexto

O app repetia à mão, em `app/src/api.ts`, os tipos que a API do daemon devolve. As cópias divergiam do
Rust: quando a geração foi ligada, apareceram campos que o daemon sempre envia marcados como opcionais
e um campo (`account` em `LocalSession`) que faltava.

## Decisão

Os tipos que a API devolve levam `#[derive(ts_rs::TS)]` e `#[ts(export, export_to = "core.ts")]`. O
`cargo bindings` grava `app/src/bindings/core.ts`, e `api.ts` e `lib/sessions.ts` reexportam de lá.

## Consequências

- Mudou um desses tipos? Rode `cargo bindings` e commite o arquivo gerado. O `cargo test` falha se ele
  estiver desatualizado (teste `core_ts_em_dia`), e com ele o CI.
- Nenhum teste grava no app. O ts-rs reescreve o arquivo com os tipos exportados **naquela execução**, e um
  filtro o deixava truncado; agora os testes dele escrevem em `target/ts-rs`, e o conteúdo conferido ou
  gravado vem de uma exportação completa: o binário de testes do core roda a si mesmo num diretório
  temporário (`crates/core/src/core_ts.rs`).
- Um tipo novo que vai para o app ganha os dois atributos, e os tipos que ele usa também.
- Só o core gera (a exportação completa sai do binário de testes dele). Os tipos montados
  no daemon e os de query string (`TaskFilter`, `SystemInfo`, `TerminalInfo`...) continuam escritos à mão
  no `api.ts`.
- Detalhes de mapeamento: `skip_serializing_if` só vira `?:` com `default` junto (sem ele, use
  `#[ts(optional)]`); `serde_json::Value` leva `#[ts(type = "unknown")]`; nome diferente no TS usa
  `#[ts(rename = "...")]`.
- Para envio, `TaskSpecInput` exige só `agent`, `prompt` e `cwd`. Os testes do app usam os valores
  padrão de `app/src/test/fixtures.ts`, onde entra todo campo obrigatório novo.
