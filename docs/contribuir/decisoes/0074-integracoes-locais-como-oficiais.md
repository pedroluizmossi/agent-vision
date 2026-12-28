# 0074. ai-memory e Code Index como oficiais compilados, e ferramentas em todos os oficiais

- **Estado:** aceita (substitui a [0040](0040-integracoes-opcionais.md) e completa a [0071](0071-provedores-por-capacidade.md))
- **Data:** 2026-12-27

## Contexto

O ai-memory e o Code Index eram plugins só no nome. O pacote em Python escolhia o transporte, e quem falava com o serviço era o
daemon, que comparava o id e o resumo do pacote em seis arquivos. No Windows, os dois nem passavam pelo plugin. O índice tinha rotas,
tela de configuração e um campo de preset só dele.

Isso tinha efeito para o usuário: um workflow não podia chamar nenhum dos dois, e o GitHub e o Azure DevOps, que já eram plugins,
não ofereciam ferramenta alguma. Um passo não conseguia comentar numa issue.

## Decisão

1. **Os dois são plugins compilados** (`crates/official-plugins`), iguais no Linux e no Windows. Não usam Python nem sandbox. O que
   sabe do serviço (login, escopo, lista de ferramentas, formato da resposta) sai do daemon.
2. **Três pedidos novos, só para oficiais** (`plugins/local.rs`): `server/*` fala com o servidor do próprio usuário, e `cli/run` roda a
   CLI do plugin. O `http/request` não serve aqui: ele só aceita HTTPS na porta padrão, e estes servidores ficam em `127.0.0.1`. O
   plugin declara como achar o servidor numa função pura, que o daemon chama. Ele recebe o endereço, nunca o token.
3. **A visão do projeto é uma capacidade**, `code_insights`. Outro índice pode atendê-la sem mudar o app. O core confere a resposta.
4. **Todo oficial oferece ferramentas**, no contrato que já existia. O provedor recebe o projeto no contexto da chamada, e as do
   GitHub e do Azure DevOps só alcançam o repositório ou o board dele.
5. **A ferramenta diz se grava**, com `annotations.readOnlyHint`, como no MCP. A tarefa que só lê não recebe a que diz `false`. A que
   não diz nada continua passando: o plugin confere a autonomia, como antes.
6. **Um workflow chama as ferramentas de um oficial sem liberar antes.** A liberação existe para código de fora, e quem escreve o
   workflow é a pessoa.
7. **`code_index` e `ai_memory` deixam de existir.** A leitura os transforma em `plugin_tools` (`legacy_tools.rs`), em presets,
   tarefas, agendamentos e bundles.

## Alternativas

- **Liberar `http://` local e a CLI a qualquer plugin.** Um plugin de fora alcançaria os serviços da máquina e sairia do sandbox.
- **Manter os pacotes e só tirar a comparação de ids.** O Windows continuaria com um caminho próprio, e o Linux, dependendo de Python.
- **Migrar as tarefas antigas no banco.** Reescreveria milhares de registros na primeira subida, para um campo que a leitura resolve.

## Consequências

- Na primeira subida, o que estava escolhido no pacote antigo (ligado, configuração e projetos) passa para o oficial, e a pasta sai se
  ninguém mexeu nela. `plugins/catalog.json` guarda em `retired` os resumos dos pacotes que o app já instalou.
- As ferramentas têm prefixo também no Windows: `code-index__search_code`, e não mais `search_code`.
- Um oficial aceita restrição e configuração por projeto. Um campo do esquema com `project_only` só aparece ali.
- O texto que uma ferramenta manda a um site passa pelo filtro de segredos. As menções não são desarmadas: o comentário é um pedido
  explícito do preset ou do workflow.
- `/api/code-index*`, `/api/system/ai-memory` e `/api/plugins/{id}/probe` deixam de existir. No lugar ficam
  `/api/projects/{id}/code`, `/api/help/assistant` e o `/api/providers/{id}/test` de todo provedor.
