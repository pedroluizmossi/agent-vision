# Adicionar ou mudar um agent

O passo a passo para acrescentar uma CLI de agent (ou mudar como uma existente é chamada e lida). Um
agent novo passa por todas as camadas: domínio, adapter, catálogo, terminal, app, sessões locais e
documentação. Antes, leia [Arquitetura](../conceitos/arquitetura.md#de-uma-tarefa-a-um-processo-e-de-volta)
para entender o papel do adapter.

Muita coisa casa por `match` exaustivo sobre `AgentKind`: depois do passo 1, o compilador aponta boa
parte dos lugares que faltam. O que não é `match` (tabelas do app, documentação) está listado abaixo.

## 1. O tipo do agent

Em `crates/core/src/model.rs`, acrescente a variante em `AgentKind` e complete:

- `AgentKind::ALL`;
- `as_str` (o nome em `snake_case` que vai no JSON e na API);
- `label` (o nome para mostrar);
- `binary` (o executável procurado no `PATH`);
- `FromStr` (os nomes aceitos na CLI, como `claude`, `claude-code`, `claude_code`).

Em `crates/core/src/manager/mod.rs`, dê a ele a variável do caminho do binário em `binary_env_var`
(`AV_<NOME>_BIN`). Com ela, `Manager::with_binaries` e `env_binaries` resolvem o programa, e a aba
**Sistema** mostra se a CLI foi encontrada.

`AgentKind` é exportado para o TypeScript pelo ts-rs: rode `cargo bindings` e
commite `app/src/bindings/core.ts` ([ADR 0003](decisoes/0003-tipos-typescript-gerados-com-ts-rs.md)).

## 2. O adapter

Em `crates/core/src/adapters/`, cada CLI é um arquivo com um `Adapter`, ligado ao tipo em `adapters::of`. Os
métodos com corpo no trait são o caso comum: só escreva os que fogem dele (arquivo de sessão, stderr, conta). Se a
CLI informa custo ou tokens **acumulados na sessão**, marque em `Result.cumulative`; o `Runner` desconta.

### `build_invocation`

Acrescente o braço em `build_invocation` e escreva a `<cli>_invocation(spec, program, turn)`, que devolve
uma `Invocation` (programa, argumentos, stdin e variáveis de ambiente). Ela precisa tratar:

- **Modo não interativo com saída JSONL** (`-p --output-format stream-json`, `exec --json`,
  `--print --mode json`).
- **Prompt pelo stdin**, nunca como argumento (escape e prompts que começam com `-`).
- **Retomar a sessão** quando `turn.resume` existe: é assim que o segundo turno continua a conversa.
- **Autonomia** (`spec.autonomy`): `read_only` e `full` em flags da CLI. A tabela vai para a
  [referência de autonomia](../referencia/autonomia.md).
- **Modelo e esforço** (`spec.model`, `effort(spec)`, que já descarta valor inválido).
- **Função e instruções** (`persona(spec)`): como texto de sistema, ou por um arquivo de regras que a CLI
  leia fora do repositório (é o que o Antigravity faz). No começo do primeiro prompt, só em último caso: os hooks do usuário
  leem o prompt como texto dele.
- **Plano** (`plan_tool`): o nome da ferramenta com que o agent mantém a lista de passos, que entra na orientação do texto
  de sistema. Confira se a CLI a oferece por padrão; se não, ligue-a na invocação.
- **Ferramentas de orquestração** (`turn.orchestration`): o endpoint MCP do daemon com o id da tarefa
  (`o.url`). Entregue de um jeito que a CLI aceite **sem pedir aprovação**, porque não há terminal para
  aprovar: `--mcp-config` + `--allowedTools` no Claude Code, `-c mcp_servers.agent_vision.*` com
  `default_tools_approval_mode="approve"` no Codex. Uma CLI que não aceita servidor MCP por execução
  precisa de outro caminho, como a extensão do Oh My Pi (`--extension` com `o.omp_extension` e
  `AV_MCP_URL` no ambiente), gerada da mesma tabela `TOOLS` de `orchestration.rs`.
  O servidor só aceita o token da tarefa (`o.token`) em `Authorization: Bearer`: ponha-o no ambiente
  (`AV_MCP_TOKEN`, função `token_env`) e faça a CLI lê-lo de lá, nunca no argv. O Claude Code expande
  `${AV_MCP_TOKEN}` no cabeçalho do `--mcp-config` e o Codex usa `bearer_token_env_var`.

### `parse_line`

Acrescente o braço em `parse_line` com a `parse_<cli>(valor, estado)`, que recebe uma linha já lida como
JSON e devolve `Option<Vec<EventKind>>`:

- `Some(eventos)` para os tipos que o parser lê (mesmo que a lista saia vazia);
- `None` para um tipo desconhecido, que entra na contagem de **Formato dos logs**
  (`crates/core/src/formats.rs`).

Mapeie a saída da CLI para os eventos normalizados:

| Evento | Quando emitir |
| ------ | ------------- |
| `SessionStarted { session_id, model }` | assim que a CLI disser o id da sessão (obrigatório para continuar a conversa) |
| `Message` / `Thinking` | texto e raciocínio do agent (use `push_text`) |
| `ToolCall { id, name, input }` | chamada de ferramenta |
| `ToolResult { id, output, is_error }` | resultado, com o mesmo `id` (use `truncate`) |
| `Result { text, is_error, cost_usd, duration_ms, tokens, model }` | fim do turno: decide `completed` ou `failed` e traz tokens e custo |
| `Error` | erro informado pela CLI |
| `Retry { attempt, max, delay_ms, reason }` | o provedor do modelo falhou e a CLI vai tentar de novo |
| `Plan { items }` | a lista de passos do agent, inteira a cada mudança |
| `RateLimit { limits }` | limites do plano, se a CLI informar no stream |

Linha que não é JSON vira `Raw` sozinha. Estado que atravessa linhas (última mensagem, custo somado por
mensagem) fica em `ParseState`.

Crie também a lista `<CLI>_IGNORED` com os tipos que o parser ignora **de propósito**, cada um com o
motivo num comentário, e ponha o nome do tipo em `stream_name` se o subtipo decide o que a linha é.
Um tipo fora das duas listas aparece em **Formato dos logs** na aba **Sistema**, que é como se percebe
que a CLI mudou de formato.

### Custo e tokens

Em `crates/core/src/cost.rs` e no `Runner::finish_turn` (`manager/runner.rs`), decida como o custo do
novo agent é tratado ([Custos e limites](../conceitos/custos-e-limites.md)):

- a CLI informa custo? Então ele vale; ela informa preço de lista mesmo com assinatura (como o Oh My
  Pi)? Então vira equivalente em API;
- não informa? Então o daemon estima pelos tokens com `Manager::model_price` (`manager/limits.rs`), que
  precisa saber onde achar o preço do modelo;
- como saber se a conta é por assinatura (`Manager::subscription`)?

## 3. Catálogo, terminal e presets

- `crates/core/src/catalog.rs`: a lista de modelos da CLI (`models`), lida da própria CLI com tempo
  limite de 8 s, e, se fizer sentido, o preço dos modelos.
- `crates/daemon/src/terminal.rs`: `resume_args`, os argumentos para abrir a TUI do agent retomando
  uma sessão (`--resume <id>`, `resume <id>`).
- `crates/core/src/presets.rs`: os presets de exemplo de um banco novo, se o agent deve ter algum.

## 4. O app

- `app/src/api.ts`: `AGENT_LABEL` e `AGENT_SHORT_LABEL` (o tipo `AgentKind` já vem gerado).
- `app/src/lib/brands.ts`: `AGENT_BRAND`, e o token `--brand-*` em `app/src/index.css` se for uma marca
  nova.
- `app/src/components/sidebar/SessionItems.tsx`: `SESSION_FILTERS`, os filtros de sessão da barra lateral.
- Procure outros usos com `rg -n '"codex"' app/src`: formulário do Delegar, presets, terminais, limites.

## 5. Sessões locais

Se a CLI guarda histórico local, ensine o daemon a lê-lo, **somente leitura** e só dentro dos projetos
cadastrados ([ADR 0008](decisoes/0008-sessoes-locais-somente-leitura.md)):

- `crates/core/src/sessions.rs`: onde fica o histórico, a lista de sessões e a conversa;
- `crates/core/src/session_stats.rs`: tokens, custo, ferramentas e limites para o índice, com a lista de
  tipos ignorados;
- `crates/core/src/comms/`: o extrator de quem criou quem e quem falou com quem, se a CLI tiver
  subagentes ou mensagens entre agents. Mudou o que um extrator grava? Suba `comms::INDEX_VERSION`.

## 6. Documentação

- [Autonomia](../referencia/autonomia.md): a tabela com as flags do novo agent.
- [Compatibilidade entre as CLIs](../referencia/paridade-entre-clis.md): responda a cada recurso e informe a versão conferida em
  `crates/core/src/features.rs` (não compila sem isso), regere as tabelas com
  `UPDATE_REFERENCE_DOCS=1 cargo test -p av-core matriz_em_dia` e preencha à mão a coluna de "Como cada CLI se integra".
- [Instalação](../comecar/instalacao.md): o binário nos requisitos.
- [Ambiente](../referencia/ambiente.md): `AV_<NOME>_BIN`.

## Testes

Os testes do adapter ficam em `adapters/tests.rs` (streams inteiros em `adapters/fixtures/`, sem caminhos, ids nem dados da conta), com linhas JSONL **reais**, copiadas da saída da
CLI. Para cada agent, cubra pelo menos:

- a invocação: prompt no stdin, flags de cada autonomia, retomada da sessão e a orquestração
  (`orquestracao_chega_a_cada_cli_do_jeito_dela`);
- o parsing de um turno completo;
- os tipos desconhecidos e os ignorados (`unknown_after`);
- o mesmo turno das outras CLIs, no módulo `parity` (não compila sem o novo agent).

Exemplo de teste de parsing, no formato de `parses_claude_stream`, para uma CLI hipotética `AgentKind::Novo`
que grava `{"type":"start"}`, `{"type":"text"}` e `{"type":"done"}`:

```rust
#[test]
fn le_o_stream_do_novo() {
    let mut st = ParseState::default();
    let lines = [
        r#"{"type":"start","session":"s1","model":"novo-1"}"#,
        r#"{"type":"text","text":"Olá"}"#,
        r#"{"type":"tool","id":"t1","name":"shell","args":{"cmd":"ls"}}"#,
        r#"{"type":"tool_output","id":"t1","output":"a.txt","error":false}"#,
        r#"{"type":"done","text":"Pronto","usage":{"input":10,"output":3}}"#,
        "texto solto",
    ];
    let events: Vec<_> = lines
        .iter()
        .flat_map(|l| parse_line(AgentKind::Novo, l, &mut st))
        .collect();
    assert_eq!(
        events,
        vec![
            EventKind::SessionStarted { session_id: "s1".into(), model: Some("novo-1".into()) },
            EventKind::Message { text: "Olá".into() },
            EventKind::ToolCall { id: Some("t1".into()), name: "shell".into(), input: json!({"cmd": "ls"}) },
            EventKind::ToolResult { id: Some("t1".into()), output: "a.txt".into(), is_error: false },
            EventKind::Result {
                text: Some("Pronto".into()),
                is_error: false,
                cost_usd: None,
                duration_ms: None,
                tokens: Some(crate::model::TokenUsage { input: 10, output: 3, cached: 0, cache_write: 0 }),
                model: None,
            },
            EventKind::Raw { line: "texto solto".into() },
        ]
    );
}
```

O teste de integração (`crates/core/tests/manager.rs`) roda o `Manager` de verdade com uma CLI falsa:
um script sh que imprime o JSONL (gravado por `av_fake_cli::sh`, que roda também no Windows), passado
por `Manager::with_binaries`, com `Store::in_memory()`. Veja
`fake_claude` e `runs_task_and_records_events`; um agent novo ganha o seu `fake_<cli>` se o
comportamento dele no `Runner` for diferente (custo, sessão, limites).

Rode só os testes relacionados:

```sh
cargo test -p av-core adapters
cargo test -p av-core --test manager
cargo bindings                         # depois de mudar AgentKind
```

Mais sobre testes em [Testes](testes.md).
