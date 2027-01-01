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
Abra pelo botão **Atividade** na faixa da direita. Também dá para
usar a paleta (**Mostrar ou ocultar a janela Atividade**) ou `Alt+6`. A janela fica à direita
por padrão e se move como as outras janelas de ferramentas.

O botão soma as tarefas em execução do recorte atual e os jobs globais; os serviços contam no botão deles.
Com as faixas desligadas, o botão fica no cabeçalho, soma também os serviços e abre um resumo com o atalho
**Ver atividade completa**.

No resumo, no alto da janela, escolha uma linha para abrir a tabela de tarefas filtrada por estado.
**Executando** inclui as esperas por subtarefas e entregas retidas. As tarefas aguardando
revisão aparecem separadas das concluídas. Só o gasto tem recorte de hoje. Clique no valor
para abrir **Uso**. Se ocultar o botão de atividade e mantiver o gasto ligado, o valor
aparece diretamente na barra.

## Onde mais os jobs aparecem

| Opção | Onde fica | Padrão |
| --- | --- | --- |
| **Botão de atividade no cabeçalho** | Configurações → Geral | ligado |
| **Jobs em segundo plano no mural Ao vivo**: um painel com o andamento e o botão de cancelar | Configurações → Trabalho → Acompanhamento | ligado |
| **Jobs em segundo plano na barra lateral**: acima dos projetos, só enquanto rodam | Configurações → Barra lateral | desligado |
| **Avisar quando um job em segundo plano terminar** | Configurações → Notificações ([Notificações](notificacoes.md#o-que-avisar)) | ligado |

Em todos esses lugares, o job mostra o mesmo que na janela: andamento, custo e **Cancelar**.

## O que aparece

| Seção | O quê | Ao clicar |
| --- | --- | --- |
| **Jobs** | operações longas rodando: atualização de benchmarks, varredura de sessões, recálculo do histórico de uso, configuração de serviço com IA | andamento e cancelamento quando disponível |
| **Tarefas** | as que estão rodando e as que estão na fila | abre a tarefa |
| **Próximos agendamentos** | os três [agendamentos](agendamentos.md) ligados que rodam primeiro, com o alvo, a recorrência e quanto falta | abre Agendamentos |
| **Serviços** | os que têm processo vivo (preparando, subindo, rodando, prontos ou parando) | abre a janela Serviços |
| **Terminais** | os abertos, com o agent e a pasta | abre o terminal |
| **Menções** | work items em que você foi mencionado nos últimos 30 dias, com o ícone e a cor do tipo do item, lidos pela [vigia do board](../integracoes/azure-devops.md#vigia-do-board); a menção que chegou depois de você abrir o app ganha um ponto | abre o item na janela Work items (no navegador, se nenhum projeto vê o board) |
| **Terminados há pouco** | os 10 jobs mais recentes que terminaram, falharam ou foram cancelados, com o motivo da falha | |

Cada job mostra a etapa, o custo e o tempo. Ao cancelar, o job para no próximo ponto seguro. A
atualização de benchmarks, a varredura e o recálculo não aceitam cancelar.

## Fechar o app ou trocar de tela

Um job roda no daemon, não na tela que o pediu: trocar de tela não o interrompe, e ao voltar a tela mostra o
andamento. Fechar o app só o interrompe se o daemon parar junto
([Ao fechar a janela](../../comecar/daemon-e-app.md#ao-fechar-a-janela)). Quando ele termina, o app relê o que mudou (os benchmarks, o
uso) e avisa pelo canal das [notificações](notificacoes.md#o-que-avisar), com **Avisar quando um job em
segundo plano terminar**. Reiniciar o daemon interrompe os jobs que estavam rodando.

Os jobs terminados ficam na lista por 24 horas, até 50. A API está em
[API REST](../../referencia/api-rest.md#jobs).
