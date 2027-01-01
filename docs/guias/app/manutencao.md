---
id: manutencao
title_en: Maintenance
category: settings
order: 40
icon: Wrench
---

# Manutenção

Abra **Configurações → Manutenção** para localizar worktrees que ocupam disco ou transferir presets
e configurações. Antes de apagar o histórico, use **Contar tarefas antigas** e confira o total.
A exclusão também remove subtarefas e worktrees associadas.

## Apagar tarefas antigas

1. Escolha a idade em **Encerradas há mais de**: 7, 30, 90 ou 180 dias, contados a partir do fim da
   tarefa (padrão 30).
2. **Contar tarefas antigas** mostra quantas tarefas (e subtarefas) seriam apagadas, e de qual idade é a contagem.
3. O botão **Apagar** aparece com o total e remove as tarefas do usuário, as subtarefas, o histórico e as
   worktrees.

- Tarefas rodando nunca são tocadas. Uma tarefa com subtarefa ainda rodando é pulada.
- As que aguardam revisão só entram se você marcar **Apagar também as que aguardam revisão** (as
  worktrees são descartadas). Sem isso, uma subtarefa por revisar segura a tarefa que a criou.
- Na CLI: `av prune -d 30` (`-n` só conta). A limpeza automática do daemon é `AV_PRUNE_DAYS` (ver
  [Ambiente](../../referencia/ambiente.md)).

## Presets, bots e configurações

**Presets, bots e configurações** exporta os presets, as configurações dos projetos, os
bots, os vínculos e os agendamentos num JSON (`agent-vision-config.json`) e importa um arquivo desses em outra máquina. O que vai no arquivo e como a
importação junta com o que já existe estão em
[Presets](../presets-e-modelos.md#exportar-e-importar).

## Worktrees abertas

**Worktrees abertas** lista as worktrees que ainda existem (tarefa, branch, idade e espaço em disco),
com um botão para descartar cada uma (pede confirmação, e **Cancelar** volta atrás). Também mostra as pastas da pasta de worktrees
que não pertencem mais a nenhuma tarefa, para você apagar à mão. Ver
[Worktrees](../../conceitos/worktrees.md).
