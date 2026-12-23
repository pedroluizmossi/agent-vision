# 0058. A matriz de compatibilidade fica no código

- **Estado:** aceita
- **Data:** 2026-12-23
- Continua a [0052](0052-paridade-entre-as-clis.md), que decidiu o mesmo comportamento nas quatro CLIs.

## Contexto

O Claude Code oferece comandos que as outras CLIs não têm, ou têm com outro nome: voltar a conversa, perguntar em paralelo, ver
os servidores MCP. Se o recurso nascer como "do Claude", a segunda CLI vira exceção espalhada pelo código e pelo app.

A comparação entre as CLIs era uma tabela escrita à mão. Ela não separava o que a CLI não oferece do que só falta fazer, e nada
avisava quando ficava velha.

## Decisão

- **O recurso é do agent-vision, e cada CLI diz como o atende.** A lista é `Feature`, em `crates/core/src/features.rs`, e a
  resposta de cada CLI é uma de cinco: funciona, funciona adaptado, falta fazer, não levantado, não dá.
- **Toda CLI responde a todo recurso.** São `match` exaustivos: um recurso novo ou uma CLI nova não compila sem a resposta.
- **Não saber é uma resposta.** "Não levantado" existe para ninguém escrever "não" por palpite. A nota diz se o meio foi
  testado ou só encontrado.
- **As tabelas da documentação saem do código**, com as versões conferidas, e um teste falha se a página estiver velha.
- **Quem implementa um recurso novo muda a matriz no mesmo commit.**
- **O app pergunta se a CLI tem o recurso, não qual é a CLI.** O daemon manda em `AgentInfo.features` o que funciona ali: os que
  dependem da sessão viva somem quando ela está desligada.
- **Voltar a conversa e voltar os arquivos são dois recursos.** O `thread/revert` do Codex faz só o primeiro.

## Alternativas descartadas

- **Manter só a tabela no Markdown.** Foi o que envelheceu.
- **Pôr a resposta no trait `Adapter`.** Ela ficaria em quatro arquivos, e a comparação, que é o que se lê, em nenhum.
- **Perguntar tudo à CLI ao abrir.** Só o Claude Code informa parte do que aceita. Vale como confirmação de um recurso, quando ele
  for implementado, mas não preenche a matriz.
- **Mandar a matriz inteira na API**, com o que falta e as notas. O app só precisa saber o que funciona.

## Consequências

- A matriz é uma declaração: só a linha do login é comparada com os adapters. O comportamento continua coberto pelos testes de
  cada adapter e pelo módulo `parity`.
- As comparações diretas com uma CLI que já existem no app e no core continuam. Elas saem conforme cada recurso for mexido.
- Conferir uma versão nova de uma CLI pede atualizar `versions`, em `features.rs`.
