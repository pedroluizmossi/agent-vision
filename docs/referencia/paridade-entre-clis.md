# Paridade entre as CLIs

O que cada CLI oferece dentro do agent-vision, com a [sessão viva](../conceitos/ciclo-da-tarefa.md#sessão-viva) ligada (o
padrão). As versões conferidas foram Claude Code 2.1.353, Codex 0.179.0, Oh My Pi 19.8.6 e Antigravity 1.6.2.

| Recurso | Claude Code | Codex | Oh My Pi | Antigravity |
| --- | --- | --- | --- | --- |
| Mensagem no meio do turno (**Enviar agora**) | Sim | Sim | Sim | Não: sai no fim do turno, e a fila avisa |
| Cancelar para o comando | Sim | Sim | Sim ¹ | Sim, encerrando o processo |
| Ferramenta aparece ao começar | Sim | Sim | Sim | Sim |
| Uso soma todas as chamadas do turno | Sim | Sim | Sim | Sim |
| Aviso de nova tentativa do provedor | Sim | Sim | Sim ² | Não visto ⁴ |
| Plano do agent | Sim | Sim | Sim | Sim |
| Contexto em porcentagem | Sim | Sim | Sim | Não: a CLI não informa o tamanho da janela |
| Comando em segundo plano segura a tarefa | Sim | Sim | Sim ³ | Não levantado |
| Pergunta com opções no fim do turno | Sim | Sim | Sim | Sim |
| Pergunta registrada, com o agent trabalhando (`question_*`) | Sim | Sim | Sim, por `av_call` | Sim |
| Pergunta que para o turno até a resposta | Sim | Não | Não | Não |
| Ferramentas do agent-vision em só leitura | Sim | Sim | Sim | Sim |
| Conferir o login | Sim | Sim | Não | Sim |
| Estado das sessões do terminal | Sim | Sim | Sim | Não |
| Árvore de subagents da CLI | Sim | Sim | Sim | Não |

1. Com um comando em segundo plano, o Oh My Pi não tem um pedido para encerrar só ele: o processo é encerrado, e a próxima
   mensagem retoma a sessão em outro.
2. O Oh My Pi tenta algumas vezes por conta própria antes do primeiro aviso, por cerca de 16 segundos no teste.
3. O turno da CLI fica aberto até o comando acabar. A conversa não lista o comando à parte.
4. Com a conexão recusada, o Antigravity não tentou de novo: a tarefa falhou na hora, com o erro. Uma falha do servidor do
   modelo (5xx, limite de uso) não foi testada.

As diferenças que dependem da CLI e as decisões estão na
[ADR 0052](../contribuir/decisoes/0052-paridade-entre-as-clis.md). Para acrescentar uma CLI, preencha uma coluna inteira
([Adicionar um agent](../contribuir/adicionar-agent.md)).
