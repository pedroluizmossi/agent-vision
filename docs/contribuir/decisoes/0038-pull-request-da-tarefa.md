# 0038. A tarefa isolada vira pull request

> Registro histórico. As referências ao diário e à revisão automática de documentação foram superadas.

- **Data:** 2026-12-14
- **Estado:** aceita (o item 6 foi revisto pela [0121](0121-worktree-entregue-e-build-das-paradas.md))

## Contexto

Uma tarefa isolada que termina bem fica em revisão, com duas saídas: mesclar na branch local do projeto ou
descartar. Quem trabalha por pull request (revisão no GitHub, CI, fila de merge) não tinha como levar o
trabalho da tarefa até lá sem sair do app, e a tarefa ficava parada em revisão. Depois de mesclar, a worktree
some e a conversa não pode ser retomada, então a correção de uma falha do CI já seria outra tarefa.

O daemon não usa o binário `git` ([0004](0004-libgit2-em-vez-do-binario-git.md)) nem guarda credencial
([0005](0005-core-sem-rede.md)). O bot de documentação já publica sem `git push`, pela API de dados do Git
com o `gh` ([0033](0033-bot-de-documentacao.md)).

## Decisão

1. **O pull request é uma terceira saída da revisão**, ao lado de mesclar e descartar
   (`Manager::publish_task`). Publicar é sempre um pedido do usuário: não há ferramenta do agent para isso, e
   as rotas ficam fora da tabela de escopos. *Revisto em 2026-12-27:* o assistente também publica o que delegou
   ([0039](0039-assistente-que-controla-o-agent-vision.md), item 5).
2. **O publicador é o do bot de documentação** (`bots::publish`), com um modo a mais: o commit parte do
   commit de onde a worktree partiu, e não do branch padrão. Esse commit precisa estar no GitHub; senão a
   publicação é recusada com o motivo. Sem a conferência arquivo por arquivo do bot: o repositório é do próprio
   usuário, e conflito com o branch padrão aparece no PR.
3. **A tarefa continua em revisão, com a worktree de pé.** `Task.pull` guarda o PR (endereço, branch, último
   commit publicado, estado e checks). Nenhum estado novo em `TaskStatus` ([0021](0021-status-e-o-estado-do-trabalho.md)):
   o trabalho segue "pronto para revisar", agora também no GitHub.
4. **Atualizar é publicar de novo.** O commit novo é filho do publicado antes e o branch só avança. Se o branch
   tem commits que não saíram daqui (o "Update branch" do GitHub, um push de outra pessoa), a publicação avisa
   (`ManagerError::PublishWarn`, `409` `publish_warn`) em vez de apagar; com a confirmação do usuário
   (`rebuild`), o branch é refeito a partir do commit de partida da worktree, forçado, e esses commits saem dele.
   O mesmo aviso vale quando a worktree passou a partir de outro commit depois da última publicação
   ([de onde a branch parte](../../conceitos/worktrees.md#de-onde-a-branch-parte)): `TaskPull.base` guarda o ponto de
   partida publicado. Integrar os commits de fora exigiria um merge de três vias pela API; refazer é o que o estado da worktree
   garante.
5. **O CI volta para a conversa por pedido.** Uma vigia (`AV_TASK_PR_WATCH_SECS`) e um botão consultam o estado
   e os checks pelo `gh pr view`. **Enviar falhas do CI ao agent** manda uma mensagem comum do usuário com os
   checks que falharam e o endereço de cada um; o agent corrige na worktree e o usuário atualiza o PR.
6. **O daemon não mescla o PR nem apaga a worktree por conta dele.** Com o PR mesclado no GitHub, a tarefa
   mostra o estado e o usuário descarta a worktree. *Revisto em 2027-01-01:* a worktree é encerrada sozinha quando todo o
   trabalho dela está num pull request mesclado ([0121](0121-worktree-entregue-e-build-das-paradas.md)).
7. **O texto que vai ao GitHub tem as menções desarmadas e passa pelo filtro de segredos** (título, commit e
   corpo, `redaction::redact`): o resumo é texto de modelo, um `@nome` avisaria uma pessoa de verdade, e o pedido
   pode citar uma chave num repositório público. *Revisto em 2026-12-27:* o texto descreve a mudança, e o pedido não
   sai mais ([issue 231](https://github.com/pedroluizmossi/agent-vision/issues/231)). O título é um só, no PR e no commit: o informado, o assunto do único commit do agent ou o título
   da tarefa, cortado entre palavras. A descrição padrão é a resposta final e a origem, sem caminhos da máquina.
   Pelo app, o usuário revisa os dois antes de abrir, e a aprovação de `pull_publish` mostra o texto que sai. O modelo do
   repositório só entra no rascunho revisado: por preencher, ele não é publicado.
   **O texto de um PR aberto só muda a pedido** (`pulls/edit`, que o provedor declara em `[provides.pulls]`). Atualizar
   sem texto não toca nele. Quem revisou manda o que viu, e o provedor recusa se já é outro. Quem não revisou só troca o que
   saiu daqui e ninguém editou: `TaskPull.text` guarda o resumo do último texto enviado.
8. **Publicar não fecha a sessão viva nem segura mensagens.** A worktree fica ocupada durante a publicação
   (`Manager::hold_worktree`, sem o fechamento do processo vivo que o merge faz), e o que chegou nesse tempo é
   entregue no fim, também quando a publicação falha.

## Alternativas descartadas

- **`git push` pelo binário.** Rodaria a config e os hooks de um repositório que os agents editam (a razão do
  0004).
- **Push pela `git2` com as credenciais do sistema.** Poria credencial no processo do daemon e teria de
  reproduzir o que o `gh` já resolve (SSH, helper, SSO).
- **Um estado `in_review` em `TaskStatus`.** Mudaria `is_idle`/`is_settled` e todas as telas por uma distinção
  que o campo `pull` já dá.
- **Corrigir o CI sozinho.** Gasta do plano sem o usuário ver a falha; fica para uma automação que ele ligue
  (um bot, [0034](0034-bots-genericos-vinculos-e-agendamentos.md)).

## Consequências

- Só GitHub (`github.com`), e o PR vai sempre contra o branch padrão do repositório. Uma tarefa que partiu de
  um commit que só existe na máquina precisa que a branch do projeto seja publicada antes.
- Valem os limites do publicador: até 100 arquivos, 4 MiB por arquivo e 16 MiB no total; link simbólico e
  submódulo recusam a publicação. Cada arquivo é uma chamada do `gh`.
- O commit é assinado por quem está logado no `gh`. Um commit que o agent tenha feito dentro da worktree não
  vai como commit: vai o estado final dos arquivos, num commit só por publicação. Se ele fez um só, o assunto é aproveitado.
- Entre a leitura e a gravação do texto há um instante em que uma edição no serviço se perderia: a API do GitHub não
  oferece uma troca condicional.
- Comentários de revisão do PR ainda não voltam para a conversa; só os checks.
