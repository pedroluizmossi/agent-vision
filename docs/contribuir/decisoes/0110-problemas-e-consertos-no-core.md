# 0110. O assistente é só mais um cliente, e os problemas saem do core

- **Status:** aceita
- **Data:** 2026-12-31

## Contexto

Com a [Ajuda virando o assistente](0104-a-ajuda-e-o-assistente.md), o caminho mais curto seria ensinar a ele tudo o que falta: diagnosticar, consertar,
agendar, vigiar, lembrar. O resto do sistema ficaria para trás, com o assistente sabendo o que o quadro, a CLI e os bots não sabem.

O diagnóstico já mostrava o custo disso. As regras do que não está bem moravam na tela **Sistema**. O que resolve uma falha estava escrito uma vez na
conversa, outra na CLI `av` e outra na configuração inicial, e cada lugar sugeria um comando de login diferente para a mesma CLI.

## Decisão

1. **Nada de útil mora só no assistente.** O que serve a ele fica no core e chega, na mesma mudança, a pelo menos um cliente fora dele: uma tela, a
   CLI, um bot ou um workflow. No assistente ficam a conversa, o painel e as instruções.
2. **Cresce em cima do que já é comum.** As ações já passam pelo `Manager`, os avisos já saem do barramento e os pedidos de clique já têm registro. O que
   falta entra ali, sem uma camada nova por cima.
3. **Os problemas são uma lista só** (`av_core::problems`). O daemon completa os fatos que o core não conhece (CLIs dos plugins, editor, sandbox,
   benchmarks) por um `trait`. Leem a mesma lista a aba **Sistema**, o aviso do cabeçalho, o painel do assistente, a ferramenta `problems`, o
   `GET /api/problems` e o `av doctor`.
4. **O conserto é um dado, não um texto.** Cada problema traz ações de uma lista fechada, a mais indicada primeiro. O comando de login vem do adapter da
   CLI, já na conta certa. Cada cliente executa a ação com o que ele já tem para isso.
5. **Ler a lista não abre processo.** Ela usa a última conferência das CLIs e dos logins, e diz de quando é. Conferir é um pedido: abrir a tela, rodar o
   `av doctor` ou perguntar ao assistente.
6. **A tarefa que falhou entra na lista, mas não é um defeito do app.** O assistente e o `av doctor` a mostram. A saúde do app a deixa para **Sua atenção**.
7. **O assistente reenvia sem clique só o que delegou** (`task_retry`), como já era com mensagem e cancelamento.

## Alternativas descartadas

- **Um catálogo de ações, com regras e fila de pedidos por onde tudo passaria, das telas aos bots:** mesclar, delegar e reenviar já chamam a mesma função
  em todos os clientes. O que se repete é a descrição da ferramenta, e isso não paga reescrever partes que funcionam.
- **Copiar as regras do app para o core:** ficariam duas listas, que divergiriam como os comandos de login.
- **Um teto diário de gasto em dólar:** em plano por assinatura não há valor por tarefa. O limite que vale é o de execuções por hora.
- **Regras do tipo "reenvie até 2 vezes" para o assistente:** a tentativa automática já existe por tarefa, para qualquer um que a envie.

## Consequências

- Problema novo entra em `problems.rs` e ganha o texto do app em `settings.system.problem`. As telas e a CLI o mostram sem mais nada.
- A lista do app depende do daemon: sem resposta, o painel diz que não deu para conferir, em vez de "tudo funcionando".
- O login do Oh My Pi continua fora, porque a CLI não tem comando que o diga.
- Só o conserto do login sai do app: quem entra na conta é o usuário, num terminal.
