# Decisões de arquitetura

Registro das decisões que moldam o código do agent-vision: o que foi decidido, por quê e o que isso
obriga quem mexe no código a respeitar. Antes de propor algo que contrarie uma delas, leia o registro e
escreva um novo que a substitua.

## O que é um ADR aqui

Um ADR (Architecture Decision Record) é uma página curta sobre **uma** decisão. Ele não descreve o
código (isso fica no `//!` de cada módulo e nos [conceitos](../../conceitos/arquitetura.md)): explica o
problema, a escolha e as consequências, para que ninguém desfaça a decisão sem saber o que ela protege.

Os registros de 0001 a 0010 foram escritos depois das decisões, a partir do código, do `AGENTS.md` e do
histórico do git; a data é a do commit que introduziu a decisão, quando dá para achar. Do 0011 em diante,
o registro foi escrito antes ou durante a implementação, e a data é a da decisão.

## Formato

Arquivo `NNNN-titulo-curto.md`, numerado em sequência, com:

```markdown
# NNNN. Título

- **Estado:** aceita | substituída por [NNNN](NNNN-....md)
- **Data:** AAAA-MM-DD (commit `abc1234`)

## Contexto
O problema e as forças em jogo.

## Decisão
O que foi escolhido, numa ou duas frases afirmativas.

## Consequências
O que fica mais fácil, o que fica mais difícil e as regras que o código passa a seguir.
```

Uma decisão aceita não é editada para mudar de ideia: escreva um ADR novo e marque o antigo como
substituído. Correções de texto e links podem ser feitas a qualquer momento.

## Índice

| Nº | Decisão | Data |
| -- | ------- | ---- |
| [0001](0001-daemon-dono-dos-processos.md) | O daemon é o dono dos processos | 2026-11-23 |
| [0002](0002-sqlite-com-json-na-coluna-data.md) | SQLite com o objeto inteiro em JSON na coluna `data` | 2026-11-23 |
| [0003](0003-tipos-typescript-gerados-com-ts-rs.md) | Tipos do TypeScript gerados dos tipos Rust com ts-rs | 2026-11-25 |
| [0004](0004-libgit2-em-vez-do-binario-git.md) | libgit2 vendorizada em vez do binário `git` | 2026-11-24 |
| [0005](0005-core-sem-rede.md) | O core não tem rede; integrações pelas CLIs `gh`/`az`, sem guardar tokens | 2026-11-24 |
| [0006](0006-tarefa-copia-preset-no-envio.md) | A tarefa copia o preset e as instruções do projeto no envio | 2026-11-24 |
| [0007](0007-orquestracao-por-mcp-e-nao-acp.md) | Orquestração entre agents pelo MCP do próprio daemon, não ACP | 2026-11-24 |
| [0008](0008-sessoes-locais-somente-leitura.md) | Sessões locais das CLIs somente leitura | 2026-11-24 |
| [0009](0009-websocket-so-atualiza-o-cache.md) | No app, o WebSocket só atualiza o cache do TanStack Query | 2026-11-24 |
| [0010](0010-telas-secundarias-sob-demanda.md) | Telas secundárias carregadas sob demanda | 2026-11-24 |
| [0011](0011-plugins-fora-do-processo-e-identidades.md) | Plugins fora do processo, com sandbox obrigatório, e identidades na API do daemon | 2026-11-28 |
| [0012](0012-linux-e-windows-pelo-wsl2.md) | Linux e Windows pelo WSL2; sem macOS (substituída por [0027](0027-linux-e-windows-nativos.md)) | 2026-11-28 |
| [0013](0013-conexoes-e-skills-no-daemon.md) | Conexões e skills no daemon, para as tarefas e para o terminal | 2026-11-28 |
| [0014](0014-diario-falas-gravadas-e-resumos-sob-demanda.md) | Revogada. Diário: falas gravadas e resumos sob demanda | 2026-11-28 |
| [0015](0015-historico-duravel-de-uso.md) | Histórico durável de uso de tarefas e sessões | 2026-11-29 |
| [0016](0016-planejamento-e-execucao-de-tarefas.md) | Itens de trabalho, execuções e conclusão explícita | 2026-11-29 |
| [0017](0017-operacoes-longas-como-jobs-e-tela-de-atividade.md) | Operações longas como jobs do daemon, e uma tela de Atividade | 2026-11-29 |
| [0018](0018-feature-executada-por-um-coordenador.md) | Feature executada por um agent coordenador, e o pai acompanha os filhos | 2026-11-29 |
| [0019](0019-terminal-da-tarefa-abre-um-turno.md) | O terminal de uma tarefa abre um turno dela | 2026-11-29 |
| [0020](0020-delegacao-pelas-sessoes-do-terminal.md) | Delegação pelas sessões do terminal | 2026-11-29 |
| [0021](0021-status-e-o-estado-do-trabalho.md) | O status da tarefa é o estado do trabalho | 2026-11-29 |
| [0022](0022-entrega-de-subtarefas.md) | O resultado de uma subtarefa é entregue a quem a invocou | 2026-11-29 |
| [0023](0023-fila-de-subtarefas.md) | Subtarefas acima do limite esperam na fila | 2026-11-30 |
| [0024](0024-quadro-plano-trabalho-e-execucoes.md) | O quadro tem Plano, Trabalho e Execuções | 2026-11-30 |
| [0025](0025-workspaces-agrupam-projetos.md) | Workspaces agrupam projetos, e a tarefa pertence à pasta de origem | 2026-12-01 |
| [0026](0026-subtarefa-pergunta-e-avisa-quem-delegou.md) | A subtarefa pergunta pelo fim do turno e avisa por notas | 2026-12-02 |
| [0027](0027-linux-e-windows-nativos.md) | Linux e Windows nativos; sem macOS | 2026-12-05 |
| [0028](0028-sessao-viva-do-claude-code.md) | Sessão viva do Claude Code pelo protocolo stream-json | 2026-12-05 |
| [0029](0029-imagens-das-ferramentas.md) | Imagens das ferramentas são arquivos da tarefa, não texto | 2026-12-05 |
| [0030](0030-perguntas-plano-e-fila-na-conversa.md) | Perguntas, plano, "enviar agora" e imagens na conversa | 2026-12-05 |
| [0031](0031-chat-como-porta-de-entrada.md) | O chat é uma porta de entrada do app | 2026-12-05 |
| [0032](0032-servicos-e-segundo-plano-na-conversa.md) | Os serviços do projeto entram na conversa e nas ferramentas do agent | 2026-12-05 |
| [0033](0033-bot-de-documentacao.md) | Revogada. Bot de documentação: parecer conferido sobre PRs, com a edição no projeto de destino | 2026-12-06 |
| [0034](0034-bots-genericos-vinculos-e-agendamentos.md) | Bots genéricos, vínculos reutilizáveis e agendamentos | 2026-12-06 |
| [0035](0035-seletor-de-contexto.md) | Fontes do seletor de contexto da conversa | 2026-12-12 |
| [0036](0036-projetos-em-varios-workspaces.md) | Um projeto pode participar de vários espaços de trabalho | 2026-12-14 |
| [0037](0037-servicos-na-worktree-da-tarefa.md) | Os serviços do projeto também rodam na worktree da tarefa | 2026-12-14 |
| [0038](0038-pull-request-da-tarefa.md) | A tarefa isolada vira pull request | 2026-12-14 |
| [0039](0039-assistente-que-controla-o-agent-vision.md) | Um assistente que controla o agent-vision | 2026-12-14 |
| [0040](0040-integracoes-opcionais.md) | Integrações externas opcionais no catálogo | 2026-12-18 |
| [0041](0041-retomada-da-coordenacao.md) | Retomada da coordenação após aceite | 2026-12-17 |
| [0042](0042-supervisao-do-plano.md) | Supervisão das execuções planejadas | 2026-12-18 |
| [0043](0043-verificacao-do-plano.md) | Verificação e controle do plano | 2026-12-18 |
| [0044](0044-verificacao-por-execucao-e-desfechos.md) | Verificação por execução, diagnóstico antes do conserto e desfecho das entregas | 2026-12-18 |
| [0045](0045-trabalho-continuo-por-projeto.md) | Revogada. Trabalho contínuo por projeto | 2026-12-18 |
| [0046](0046-perfis-e-etapas-de-orquestracao.md) | Perfis e etapas extensíveis de orquestração | 2026-12-20 |
| [0047](0047-clonar-projetos-do-git.md) | Clonar projetos do Git | 2026-12-21 |
| [0048](0048-limite-de-cpu-e-memoria.md) | Limite opcional de CPU e memória para o que o daemon abre | 2026-12-17 |
| [0049](0049-continuar-com-outro-agent.md) | Continuar uma conversa com outro agent | 2026-12-18 |
| [0050](0050-dois-niveis-de-autonomia.md) | Dois níveis de autonomia: total e só leitura | 2026-12-22 |
| [0051](0051-niveis-de-modelo.md) | Níveis de modelo na delegação | 2026-12-22 |
| [0052](0052-paridade-entre-as-clis.md) | O mesmo comportamento nas quatro CLIs | 2026-12-22 |
| [0053](0053-perguntas-ao-usuario.md) | Perguntas do agent ao usuário, no Aguardando você | 2026-12-22 |
| [0054](0054-cofre-no-chaveiro-do-sistema.md) | Cofre no chaveiro do sistema | 2026-12-22 |
| [0055](0055-espaco-divide-pastas.md) | O espaço de trabalho pode dividir as pastas dos projetos | 2026-12-22 |
| [0056](0056-conversa-no-espaco-de-trabalho.md) | Conversa no espaço de trabalho | 2026-12-22 |
| [0057](0057-hub-do-antigravity.md) | Sessão viva do Antigravity pelo hub | 2026-12-22 |
| [0058](0058-matriz-de-compatibilidade.md) | A matriz de compatibilidade fica no código | 2026-12-23 |
| [0059](0059-pedidos-a-sessao-fora-de-um-turno.md) | Pedidos à sessão da CLI fora de um turno | 2026-12-23 |
| [0060](0060-limites-de-subtarefas-no-app.md) | Os limites de subtarefas mudam pelo app, e o ambiente vale mais | 2026-12-23 |
| [0061](0061-conversa-com-comando-rodando.md) | Conversar com um comando rodando | 2026-12-24 |
| [0062](0062-atualizacao-pelo-app-e-pela-cli.md) | Atualização pelo app e pela CLI | 2026-12-24 |
| [0063](0063-ver-o-comando-em-segundo-plano.md) | Ver o comando em segundo plano | 2026-12-24 |
| [0064](0064-novidades-dentro-do-app.md) | As novidades de cada versão dentro do app | 2026-12-25 |
| [0065](0065-escolha-de-execucao.md) | O daemon decide com que CLI, conta, modelo e esforço a tarefa roda | 2026-12-25 |
| [0066](0066-paineis-na-conversa.md) | Painéis na conversa: escritos no texto, conferidos pelo daemon | 2026-12-25 |
| [0068](0068-executar-comando-da-conversa.md) | Executar no terminal um comando da conversa | 2026-12-25 |
| [0069](0069-prs-e-issues-da-conversa.md) | PRs e issues da conversa, vinculados pelo daemon | 2026-12-25 |
| [0070](0070-subagentes-da-cli-pelo-historico.md) | Subagentes da CLI nas tarefas, lidos do histórico | 2026-12-25 |
| [0071](0071-provedores-por-capacidade.md) | Integrações como provedores: o core define a capacidade, o plugin atende | 2026-12-25 |
| [0072](0072-uma-tela-so-de-conversa.md) | Uma tela só para tarefa, chat e sessão | 2026-12-26 |
| [0073](0073-mensagem-entra-no-turno.md) | A mensagem entra no turno em andamento por padrão | 2026-12-26 |
| [0074](0074-integracoes-locais-como-oficiais.md) | ai-memory e Code Index como oficiais compilados, e ferramentas em todos os oficiais | 2026-12-27 |
| [0075](0075-limite-de-compactacao.md) | Limite de compactação herdado da CLI, com um só lugar para mudar | 2026-12-27 |
| [0076](0076-orquestracao-direta.md) | Orquestração direta, em um chat só | 2026-12-27 |
| [0077](0077-copia-do-banco-ao-trocar-de-versao.md) | Cópia do banco antes de abri-lo em outra versão | 2026-12-28 |
| [0078](0078-canal-beta.md) | Canal beta, por pré-releases do GitHub | 2026-12-28 |
| [0079](0079-esperas-por-tarefas-de-fora.md) | Uma conversa pode esperar uma tarefa que ela não delegou | 2026-12-28 |
| [0080](0080-uso-dos-plugins-medido-pelo-daemon.md) | O daemon mede os plugins, e eles não participam | 2026-12-29 |
| [0081](0081-avisos-modelos-e-eventos-em-plugins.md) | Webhook e benchmarks como plugins, e plugins que disparam bots | 2026-12-29 |
| [0082](0082-servicos-de-qualquer-lugar.md) | Serviços alcançados de qualquer lugar, cadastro pela conversa e aviso de queda | 2026-12-29 |
| [0083](0083-navegador-na-janela-do-app.md) | O navegador dos agents é uma webview da janela do app | 2026-12-29 |
| [0084](0084-imagem-da-tarefa-para-um-plugin.md) | A ferramenta de um plugin recebe a imagem que o agent escolheu, e não a pasta | 2026-12-30 |
| [0085](0085-interface-do-plugin-fica-no-painel.md) | A interface de um plugin fica no painel, e a conversa mostra uma linha | 2026-12-30 |
| [0086](0086-saida-do-comando-que-segura-o-agent.md) | A saída do comando que segura o agent | 2026-12-30 |
| [0087](0087-uma-aba-do-navegador-por-tarefa.md) | Cada tarefa trabalha na própria aba do navegador | 2026-12-30 |
| [0088](0088-o-que-os-agents-fazem-no-navegador.md) | O agent usa e depura a página, sem o protocolo inteiro nem o disco | 2026-12-30 |
| [0089](0089-ficha-da-revisao-e-etapas-finais.md) | Ficha da revisão e etapas finais que rodam sozinhas | 2026-12-30 |
| [0090](0090-revisao-e-ordem-nos-workflows.md) | Revisão dentro do passo e itens que esperam outros nos workflows | 2026-12-30 |
| [0091](0091-configuracao-fica-com-o-dono.md) | A configuração fica com o dono dela, e a janela se adapta à largura | 2026-12-30 |
| [0092](0092-workflows-que-rodam-sozinhos.md) | Workflows que rodam sozinhos, e a divisão que a pessoa muda | 2026-12-30 |
| [0093](0093-avisos-no-meio-do-turno.md) | Avisos, achados e resultados entram no turno de quem delegou | 2026-12-30 |
| [0094](0094-pai-e-irmas-no-meio-do-turno.md) | Quem delega muda o rumo no meio do turno, e as irmãs se avisam | 2026-12-30 |
| [0095](0095-explorador-de-arquivos-por-plugin.md) | Explorador de arquivos por plugin, com escopos só de nomes | 2026-12-30 |
| [0096](0096-grafo-do-git-por-plugin.md) | Grafo do git por plugin, só de leitura | 2026-12-30 |
| [0097](0097-pesquisa-por-plugin-e-edicao-de-arquivos.md) | Pesquisa por plugin e a volta da edição de arquivos | 2026-12-30 |
| [0098](0098-kit-de-interface-dos-plugins.md) | O app entrega o kit de interface às telas de plugin | 2026-12-30 |
| [0099](0099-loja-com-catalogo-assinado.md) | A loja é um catálogo assinado, e o que o pacote faz decide o que ela pergunta | 2026-12-30 |
| [0100](0100-plugins-pela-loja.md) | A loja entrega plugins, e o registro de sempre os instala e aprova | 2026-12-31 |
| [0101](0101-a-loja-entrega-e-o-dono-guarda.md) | Servidor MCP, skill, preset e workflow da loja ficam com quem já cuida deles | 2026-12-31 |
| [0102](0102-a-vitrine-fica-fora-do-pacote.md) | A vitrine da loja vem no catálogo, fora dos pacotes, e só informa | 2026-12-31 |
| [0103](0103-espacos-de-trabalho-nos-paineis.md) | Espaços de trabalho nos painéis de arquivos e no formato do VS Code | 2026-12-30 |
| [0104](0104-a-ajuda-e-o-assistente.md) | A Ajuda é o assistente ao lado de qualquer tela | 2026-12-31 |
| [0105](0105-avisos-ao-agent-junto-da-mensagem.md) | O que mudou em volta da conversa vai junto da mensagem do usuário | 2026-12-31 |
| [0106](0106-continuar-depois-do-limite-do-plano.md) | A conversa parada no limite do plano pode continuar sozinha | 2026-12-31 |
| [0107](0107-ci-e-workflow-tambem-acordam.md) | O CI e o fim de um workflow também acordam quem espera, e a vigia lê menos sem ninguém olhando | 2026-12-31 |
| [0108](0108-preferencias-em-toda-tarefa.md) | As preferências do usuário vão em toda tarefa nova | 2026-12-31 |
| [0109](0109-o-bot-pede-e-voce-aprova-na-caixa.md) | O bot pede o que não faz sozinho, e a aprovação é na caixa | 2026-12-31 |
| [0110](0110-problemas-e-consertos-no-core.md) | O assistente é só mais um cliente, e os problemas saem do core | 2026-12-31 |
| [0111](0111-o-assistente-opera-o-que-ja-existe.md) | O assistente opera serviços, workflows, agendamentos e perguntas | 2026-12-31 |
| [0112](0112-o-app-abre-o-daemon-num-processo-proprio.md) | O app abre o daemon num processo próprio, que pode continuar sem a janela | 2026-12-31 |
| [0113](0113-esperas-que-nao-prendem.md) | Um comando esquecido não prende quem espera (só a fase 1 aceita; 2 e 3 são proposta) | 2026-12-31 |
| [0114](0114-a-mensagem-diz-quem-a-escreveu.md) | A mensagem do assistente e do bot diz quem a escreveu | 2026-12-31 |
| [0116](0116-padrao-novo-e-oferecido-uma-vez.md) | Um preset padrão novo é oferecido uma vez, e só o que mudou é reaplicado | 2026-12-31 |
| [0117](0117-fala-como-capacidade.md) | O reconhecimento de fala é uma capacidade, e o TinyASR é só o padrão | 2027-01-01 |
| [0118](0118-segredos-que-o-plugin-declara.md) | O plugin declara os segredos de que precisa, e só ele os lê | 2027-01-01 |
| [0119](0119-o-app-traz-o-av.md) | O app traz o `av`, e o daemon mantém uma cópia dele | 2027-01-01 |
| [0120](0120-retencao-do-detalhe-das-ferramentas.md) | O detalhe das ferramentas encurta nas tarefas antigas, só se o usuário ligar | 2027-01-01 |
| [0121](0121-worktree-entregue-e-build-das-paradas.md) | A worktree entregue por um pull request se encerra, e o build das paradas é apagado | 2027-01-01 |
| [0122](0122-instalador-do-windows-em-uma-tela.md) | O instalador do Windows tem uma tela só, por cima do modelo do Tauri | 2027-01-01 |
| [0123](0123-perfil-de-linguagem.md) | O perfil de linguagem responde por tudo o que depende da linguagem do projeto | 2027-01-01 |
| [0124](0124-coveiro-triagem-das-worktrees-paradas.md) | O Coveiro diz o que já morreu na revisão, e só a pessoa descarta | 2027-01-01 |
| [0125](0125-comandos-da-conversa-e-o-que-falta-expor.md) | Comandos da conversa, e o que faltava expor aos plugins (proposta) | 2027-01-01 |
| [0126](0126-tarefas-em-outra-maquina.md) | Tarefas em outra máquina: a máquina é a dona, e o central guarda a fila e uma cópia | 2027-01-01 |
| [0127](0127-preferencias-no-daemon.md) | As preferências da interface moram no daemon, com uma cópia em cada janela | 2027-01-01 |
| [0128](0128-o-arroba-cita-issues-prs-e-itens-de-plugin.md) | O `@` cita issues, pull requests e itens de plugins (proposta) | 2027-01-02 |
| [0129](0129-a-maquina-liga-para-o-daemon-central.md) | A outra máquina liga para este daemon, com TLS e um token dela | 2027-01-01 |
| [0130](0130-passos-de-workflow-em-outra-maquina.md) | Passos de workflow em outra máquina: o motor fica no central, e os commits vão e voltam pela ligação | 2027-01-02 |
