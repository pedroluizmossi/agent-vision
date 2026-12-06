# 0033. Bot de documentação: parecer conferido sobre PRs, com a edição no projeto de destino

- **Estado:** aceita e implementada (`crates/core/src/docbot/`, `store/docbot.rs`, `manager/docbot.rs`;
  `crates/daemon/src/docbot.rs`, `routes/docbot.rs`; no app, Configurações → Bots e a tela do bot)
- **Data:** 2026-12-06

## Contexto

Uma mudança num repositório pode deixar errada uma promessa feita em outro. Exemplo: o PR `api#42` muda a
validade do token de 24 horas para 1 hora. O portal `docs` continua dizendo 24 horas, e um exemplo do `sdk`
recomenda renovar a cada 12 horas. Nenhum dos dois mora no repositório do PR, e o exemplo do SDK nem cita o
valor antigo: ele só depende dele.

Para cobrir isso, o usuário quer cadastrar um bot uma vez, ligá-lo a vários projetos e perguntar duas coisas:
o que um PR exige da documentação (onde e por quê) e quais mudanças já entregues ainda têm documentação pendente.

O agent-vision tinha peças para isso, mas não o conjunto:

- **Projetos e presets.** O projeto é uma pasta. A tarefa copia o preset e as instruções do projeto no envio
  ([0006](0006-tarefa-copia-preset-no-envio.md)).
- **Delegação.** A delegação põe a subtarefa na pasta do pai (`manager/delegation.rs`, `cwd: parent.run_dir()`),
  e a [0025](0025-workspaces-agrupam-projetos.md) deixou a tarefa multi-repositório de fora.
- **Integração com o GitHub.** O `gh` lia issues, mas não o diff nem o head SHA de um PR. Não havia push nem
  criação de PR.
- **Resposta do modelo.** Não havia resultado de tarefa com formato verificável, só o padrão de "pergunta única
  conferida pelo código" do diário e do rascunho de serviço.

## Decisão

1. **O bot é configuração.** O bot (`Bot`) guarda os presets do analista e do editor e os **vínculos**
   (`BotLink`: origem → destino). Cada vínculo tem as pastas que podem ser lidas (`read`), a superfície pública
   da origem (`surface`), se é permitido editar o destino, o teto de autonomia e quando publicar. O bot não tem
   conversa nem memória: o que passa de um PR para outro são as lacunas abertas, como dado.
2. **O PR é a identidade do trabalho.** Cada PR vira um pedido (`DocRequest`), único por bot + repositório +
   número. Cada commit analisado vira uma análise (`Analysis`) imutável, com `client_ref = pedido@sha#geração`.
   O mesmo evento não abre outra análise, e um commit novo deixa a anterior `superseded_by`.
3. **Quem diz onde procurar é o vínculo, não o modelo.** O analista roda só leitura numa pasta montada pelo
   daemon. Ela contém o diff e os arquivos permitidos, lidos com `git2` dos commits fixados, sem checkout
   ([0004](0004-libgit2-em-vez-do-binario-git.md)), e o PR é lido pelo `gh`
   ([0005](0005-core-sem-rede.md)). O modo só leitura das CLIs não confina a leitura a uma
   pasta, então isso **reduz o alcance**, mas não é sandbox.
4. **Achar a promessa depende de regra e de modelo.**
   - O daemon extrai do diff os literais e identificadores que mudaram, com variantes de unidade.
   - O daemon busca trechos nos destinos pelo valor antigo e também pelo **assunto**. A busca pelo assunto é o que
     alcança a promessa derivada.
   - O modelo diz o fato que mudou e julga se cada trecho continua verdadeiro com o fato novo.
5. **O parecer é conferido** (`docbot::report::verify`). Toda citação precisa existir no blob do commit
   registrado, e uma lacuna sem citação válida cai. Um destino que não pôde ser lido é `unreachable` e nunca
   conta como coberto: o veredito vira `incomplete`. "Consultado, sem menção" (`consulted_silent`) não é lacuna.
6. **A edição em outro projeto não usa `delegate`.** A lacuna aceita vira um item planejado
   ([0016](0016-planejamento-e-execucao-de-tarefas.md)) no projeto de destino, e a execução dele é uma tarefa
   comum ali, em worktree. Assim as instruções, as conexões e o teto do destino valem sem nada novo. O teto da
   tarefa é o menor entre o do preset, o do vínculo e o do projeto. Duas lacunas no mesmo arquivo viram
   dependência (uma edição por arquivo por vez), e valores incompatíveis viram `conflict` para o usuário.
7. **Analisar, preparar e publicar são fases separadas.** Analisar é um job só leitura
   ([0017](0017-operacoes-longas-como-jobs-e-tela-de-atividade.md)). Preparar é a tarefa de edição. Publicar é sempre um clique do
   usuário:
   - o daemon cria a branch e o commit pela API de dados do Git (`gh api`) e abre o PR com `gh pr create`;
   - não usa `git push`, porque o binário `git` executaria a config e os hooks de pastas que os agents editam;
   - o bot nunca faz merge;
   - a política `publish` do vínculo (`on_source_release` por padrão) avisa antes de publicar uma mudança que ainda
     não está em produção.
8. **As transições são funções puras** (`docbot::state`, no molde da política de eventos de PR do Orca):
   - mesmo SHA não faz nada;
   - SHA novo reanalisa;
   - PR fechado sem merge torna as lacunas abertas `obsolete` (nada publicado é desfeito);
   - uma release com o merge marca o pedido como em produção;
   - uma lacuna só fica `done` quando a citação antiga sumiu do branch padrão do destino.

   A vigia (`AV_DOCBOT_WATCH_SECS`) relê os pedidos abertos pelo `gh`, só em polling, sem webhook de entrada.

## Consequências

- O usuário cadastra o bot uma vez e acompanha tudo numa tela própria, com as abas Pedidos e Pendências. As
  edições aparecem no quadro do projeto de destino como qualquer outro item.
- Achar a promessa derivada depende da busca pelo assunto. Se ela trouxer trechos demais, o pacote é truncado
  (fica marcado no parecer) e o custo sobe. Ranquear por índice de código é um passo futuro.
- O checkout local do destino pode estar defasado. O parecer registra o SHA lido e o do GitHub quando eles
  diferem.
- Só GitHub. Azure DevOps e webhooks de entrada ficam fora; um plugin pode cobrir o gatilho.
- O confinamento real da leitura (bubblewrap) fica para depois e só existiria no Linux.
