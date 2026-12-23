# Paridade entre as CLIs

O que cada CLI oferece dentro do agent-vision, com a [sessão viva](../conceitos/ciclo-da-tarefa.md#sessão-viva) ligada (o
padrão). As versões conferidas foram Claude Code 2.1.353, Codex 0.179.0, Oh My Pi 19.8.6 e Antigravity 1.6.2.

| Recurso | Claude Code | Codex | Oh My Pi | Antigravity |
| --- | --- | --- | --- | --- |
| Mensagem no meio do turno (**Enviar agora**) | Sim | Sim | Sim | Sim |
| Cancelar para o comando | Sim | Sim | Sim ¹ | Sim |
| Ferramenta aparece ao começar | Sim | Sim | Sim | Sim |
| Uso soma todas as chamadas do turno | Sim | Sim | Sim | Sim |
| Aviso de nova tentativa do provedor | Sim | Sim | Sim ² | Sim ⁴ |
| Plano do agent | Sim | Sim | Sim | Sim |
| Contexto em porcentagem | Sim | Sim | Sim | Sim |
| Comando em segundo plano segura a tarefa | Sim | Sim | Sim ³ | Sim |
| Pergunta com opções no fim do turno | Sim | Sim | Sim | Sim |
| Pergunta registrada, com o agent trabalhando (`question_*`) | Sim | Sim | Sim, por `av_call` | Sim |
| Pergunta que para o turno até a resposta | Sim | Não | Não | Sim |
| Ferramentas do agent-vision em só leitura | Sim | Sim | Sim | Sim |
| Conferir o login | Sim | Sim | Não | Sim |
| Estado das sessões do terminal | Sim | Sim | Sim | Não |
| Árvore de subagents da CLI | Sim | Sim | Sim | Na conversa da tarefa ⁵ |

1. Com um comando em segundo plano, o Oh My Pi não tem um pedido para encerrar só ele: o processo é encerrado, e a próxima
   mensagem retoma a sessão em outro.
2. O Oh My Pi tenta algumas vezes por conta própria antes do primeiro aviso, por cerca de 16 segundos no teste.
3. O turno da CLI fica aberto até o comando acabar. A conversa não lista o comando à parte.
4. O Antigravity diz a tentativa e o motivo, não o máximo nem a hora da próxima. Conferido com a conexão cortada; um erro do
   servidor do modelo (5xx, limite de uso) não foi testado.
5. As ferramentas do subagent aparecem dentro da chamada que o abriu. A árvore das sessões abertas no terminal não.

No Antigravity, a tabela vale com o `av` no `PATH` do daemon, que serve de ponte para o hub da CLI
([ADR 0057](../contribuir/decisoes/0057-hub-do-antigravity.md)). Sem ele, a tarefa roda no modo por turno.

As diferenças que dependem da CLI e as decisões estão na
[ADR 0052](../contribuir/decisoes/0052-paridade-entre-as-clis.md). Para acrescentar uma CLI, preencha uma coluna inteira
([Adicionar um agent](../contribuir/adicionar-agent.md)).
