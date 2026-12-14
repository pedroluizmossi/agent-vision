---
id: atividade
title_en: Activity
category: monitoring
order: 20
icon: Activity
panels: ["activity"]
---

# Atividade

A janela **Atividade** mostra o que roda em segundo plano, num lugar só
([decisão 0017](../../contribuir/decisoes/0017-operacoes-longas-como-jobs-e-tela-de-atividade.md)).
Abra **Atividade** na barra superior e escolha **Ver atividade completa**. Também dá para
usar a paleta (**Mostrar ou ocultar a janela Atividade**) ou `Alt+6`. A janela fica à direita
por padrão e se move como as outras janelas de ferramentas.

O botão soma as tarefas em execução, os serviços com processo do recorte atual e os jobs globais.
O ícone pulsa enquanto há job rodando. O olho indica quantas tarefas aguardam revisão.

No resumo, escolha uma linha para abrir a tabela de tarefas filtrada por estado.
**Executando** inclui as esperas por subtarefas e entregas retidas. As tarefas aguardando
revisão aparecem separadas das concluídas. Só o gasto tem recorte de hoje. Clique no valor
para abrir **Uso**. Se ocultar o botão de atividade e mantiver o gasto ligado, o valor
aparece diretamente na barra.

## Onde mais os jobs aparecem

| Opção | Onde fica | Padrão |
| --- | --- | --- |
| **Botão de atividade no cabeçalho** | Configurações → Geral | ligado |
| **Jobs em segundo plano no mural Ao vivo**: uma faixa acima dos cartões, que dá para recolher | Configurações → Monitoramento | ligado |
| **Jobs em segundo plano na barra lateral**: acima dos projetos, só enquanto rodam | Configurações → Barra lateral | desligado |
| **Avisar quando um job em segundo plano terminar** | Configurações → Notificações ([Notificações](notificacoes.md#fim-de-tarefa)) | ligado |

Em todos esses lugares, o job mostra o mesmo que na janela: andamento, custo e **Cancelar**.

## O que aparece

| Seção | O quê | Ao clicar |
| --- | --- | --- |
| **Jobs** | operações longas rodando: resumo, panorama, atualização de benchmarks, varredura de sessões, recálculo do histórico de uso, configuração de serviço com IA | o nome da tarefa, sessão ou projeto abre a origem |
| **Tarefas** | as que estão rodando e as que estão na fila | abre a tarefa |
| **Próximos agendamentos** | os três [agendamentos](agendamentos.md) ligados que rodam primeiro, com o alvo, a recorrência e quanto falta | abre Agendamentos |
| **Serviços** | os que têm processo vivo (preparando, subindo, rodando, prontos ou parando) | abre a janela Serviços |
| **Terminais** | os abertos, com o agent e a pasta | abre o terminal |
| **Menções** | work items em que você foi mencionado nos últimos 30 dias, com o ícone e a cor do tipo do item, lidos pela [vigia do board](../integracoes/azure-devops.md#vigia-do-board); a menção que chegou depois de você abrir o app ganha um ponto | abre o item na janela Work items (no navegador, se nenhum projeto vê o board) |
| **Terminados há pouco** | os 10 jobs mais recentes que terminaram, falharam ou foram cancelados, com o motivo da falha | |

Cada job mostra o passo atual (no resumo, uma chamada ao modelo por trecho mais a que junta), o custo até
agora e o tempo. O quadrado ao lado do nome cancela: o job para no próximo ponto seguro (no resumo, entre
uma chamada e outra; os trechos prontos ficam guardados) e aparece como **Cancelando…** até lá. A
atualização de benchmarks, a varredura e o recálculo não aceitam cancelar.

## Fechar o app ou trocar de tela

Um job roda no daemon, não na tela que o pediu: trocar de tela ou fechar o app não o interrompe (a não ser com o
[daemon embutido](../../comecar/daemon-e-app.md#daemon-embutido-no-app), que termina com o app), e ao
voltar a tela mostra o andamento. Quando ele termina, o app relê o que mudou (o diário, os benchmarks, o
uso) e avisa pelo canal das [notificações](notificacoes.md#fim-de-tarefa), com **Avisar quando um job em
segundo plano terminar**. Reiniciar o daemon interrompe os jobs que estavam rodando.

Os jobs terminados ficam na lista por 24 horas, até 50. A API está em
[API REST](../../referencia/api-rest.md#jobs).
