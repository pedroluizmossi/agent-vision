# My TODO

Agenda pessoal do Agent Vision. Os TODOs ficam no SQLite local em `data/todo.db`. O plugin não solicita rede, credenciais, acesso aos arquivos dos projetos nem escopos da API. Acesso por agents, preparação de delegações e conclusão automática vêm desativados.

## Instalar e abrir

No Linux, use Node.js 22.18+ em `/usr/bin/node`, com suporte a TypeScript e a `node:sqlite`. Não é preciso instalar módulos. Vale o mesmo [sandbox dos demais plugins](../../docs/guias/plugins.md).

1. Abra **Configurações → Plugins → Plugins oficiais** e instale **My TODO**. Pela CLI, use `av plugin install-official todo`. Se o daemon ainda não incluir esta versão, use `av plugin install ./plugins/todo` na raiz do repositório.
2. Confira as permissões e ligue o plugin.
3. Em **Acessos e extensões**, escolha **Substituir ações do rascunho pelas sugestões do plugin**. Revise as sete ações e aplique as que quiser usar.
4. Abra **Meus TODOs** na paleta ou no ícone de checklist da faixa de ferramentas, que encaixa a agenda ao lado da conversa e mostra quantas pendências há. Para captura rápida, associe uma combinação livre a **todo · Criar TODO** em **Configurações → Atalhos**.

Na atualização da 0.1 ou 0.2, instale a nova versão preservando a pasta de dados, confira as permissões e aplique novamente as sugestões de ações para receber os novos painéis. O banco é migrado na primeira abertura. Para exibir a agenda também na barra superior, adicione `"navigation": true` à ação `agenda` antes de aplicar.

## Início e Chat

O cartão do Início mostra o progresso de hoje, a quantidade de atrasados e até cinco itens. Use a edição do layout para mover ou ocultar o cartão. **Ver todos** abre a agenda.

No Chat, o checklist mostra pendências do projeto e itens vinculados à conversa. Sem projeto, mostra os pessoais sem projeto e os vinculados. Filtre por **Nesta conversa** para ver também os concluídos. Capturar pelo painel vincula a tarefa atual. No botão da mensagem, revise o título e o trecho antes de salvar. Só o texto revisado é enviado ao plugin.

No menu do item, **Usar no chat** permite revisar e inserir o texto no rascunho. Com delegações habilitadas, também é possível enviar ao agent da conversa aberta e atualizar o vínculo. Se ele estiver ocupado, a mensagem entra na fila.

## Agenda

Digite um título na captura de uma linha para adicionar um item para hoje. Em **Novo TODO com detalhes**, preencha horário, prioridade, projeto, categoria e tags separadas por vírgula. Limpe data e horário para deixar sem prazo. A descrição aceita várias linhas em Markdown.

As abas mostram contagens da pesquisa e a lista agrupa os resultados por prioridade, com até 20 por página. A pesquisa ignora caixa e acentos. O progresso considera todos os vencimentos de hoje, inclusive os concluídos ocultos. Um prazo com horário entra em **Atrasados** após o minuto marcado, na hora local. Sem horário, entra no dia seguinte.

Abra o menu de um item para editar, duplicar, excluir ou adiar. **Detalhes e subtarefas** permite criar até 100 itens de checklist de um nível, fora dos contadores principais. Duplicar copia a checklist desmarcada, sem o vínculo da tarefa. Ao concluir ou excluir, o painel oferece desfazer até a próxima interação. A exclusão mantém os dados por até 24 horas para restauração e a limpeza acontece ao iniciar o plugin.

## Integração e permissões

- **Adicionar aos meus TODOs** no menu de uma tarefa encerrada abre um rascunho. Para um TODO existente, use **Vincular tarefa**. O app exibe o estado e um link para a conversa. Os seletores enviam somente o identificador escolhido.
- Ative **Permitir preparar delegações para agents** para usar **Delegar para agent**. Revise o texto, o projeto, o preset, o modelo e a autonomia no diálogo do app. Após o envio, o ID da tarefa principal substitui o vínculo anterior. O plugin não pode enviar tarefas por conta própria.
- O daemon entrega mudanças de estado das tarefas ao plugin. Com **Concluir quando a tarefa vinculada terminar com sucesso**, uma mudança para revisão ou concluída marca o TODO. Vincular a uma tarefa que já terminou não altera o TODO retroativamente.
- Para MCP, autorize o plugin no preset e habilite a leitura nas configurações do My TODO. Isso dá acesso à agenda pessoal inteira, inclusive itens de outros projetos, por `todo__list`, `todo__today` e `todo__search`. A escrita adicional libera `todo__create`, `todo__update` e `todo__complete` para tarefas com autonomia `full`. Ferramentas não delegam, não excluem e não alteram vínculos. Para usar sem preset, a autorização separada de extensões também é necessária.

## Desenvolvimento

Na raiz, com as dependências de desenvolvimento do app instaladas, rode

```sh
app/node_modules/.bin/tsc -p plugins/todo
node --test plugins/todo/tests/*.test.ts
av plugin check --run plugins/todo
```

A cópia de `crates/plugin-sdk/ts/av-plugin-sdk.ts` acompanha o pacote para rodar isolado. Depois de mudar arquivos distribuídos, [atualize o catálogo](../README.md).
