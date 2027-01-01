---
id: manutencao
title_en: Maintenance
category: settings
order: 40
icon: Wrench
keywords: [disco, espaço, worktree, target, build, cargo, maven, disk, cleanup]
---

# Manutenção

Abra **Configurações → Sistema → Custo e manutenção** para liberar o disco das worktrees ou transferir presets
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

## Encurtar o detalhe das tarefas antigas

Para diminuir o banco sem perder conversas, use **Detalhe das ferramentas nas tarefas antigas**. Cada saída de ferramenta e cada arquivo
escrito pelo agent ficam com os primeiros 2.000 caracteres. Mensagens, respostas, perguntas, plano, diffs, imagens, custo e busca ficam como estão, e a
conversa continua dizendo o tamanho original. Os arquivos do projeto não mudam, mas o de uma worktree descartada ou de uma pasta temporária
pode só existir no histórico. **Não tem volta.**

- **Encurtar sozinho** nasce desligado. Com 30, 90 ou 180 dias, o daemon encurta as tarefas paradas há mais que isso ao subir e depois uma vez por
  dia. Ao ligar, a primeira passada vem até um dia depois, ou quando o daemon reiniciar.
- **Encurtar agora** faz na hora: escolha a idade, clique em **Contar** e confira quantas tarefas e quanto espaço. Só o botão **Encurtar** muda algo.

Vale também para as tarefas que aguardam revisão, porque o trabalho delas está na worktree. As que estão na fila, rodando ou abertas no terminal nunca são
tocadas.

## Encerrar quando o PR é mesclado

**Encerrar a tarefa quando o PR for mesclado** nasce ligado. Um dia depois de achar o último commit da worktree num pull request mesclado, sem nada
fora dele, o daemon apaga a worktree e a branch dela, e a tarefa vai para concluída. A conversa fica para leitura, mas não continua. Até lá, a tarefa
avisa que vai se encerrar, e uma mensagem nova recomeça o prazo.

Com um commit ou um arquivo novo, a worktree continua aberta, e a lista de [Worktrees abertas](#worktrees-abertas) diz o que há fora do PR.
Todas as condições estão em [Quando o pull request é mesclado](../../conceitos/worktrees.md#quando-o-pull-request-é-mesclado).

## Limpar o build das worktrees paradas

**Build das worktrees paradas** apaga a pasta `target` do Cargo e a do Maven nas worktrees das tarefas paradas. O código e o histórico não mudam.
**O próximo build recomeça do zero.**

- **Limpar sozinho** nasce em 7 dias. Escolha 1, 3, 7 ou 30 dias, ou desligue. O daemon passa de hora em hora.
- **Limpar agora** faz na hora: escolha o prazo ou **Todas as paradas**, clique em **Contar** e confira quantas tarefas e quanto espaço. Só o botão
  **Apagar o build** muda algo. O espaço volta a cada tarefa limpa.

A tarefa precisa estar parada nesse prazo, também sem mensagem na fila, pergunta aberta, subtarefa, serviço ou terminal na pasta, e o `target` não pode
ter mudado nele. Com **Todas as paradas**, ele precisa estar quieto há 10 minutos. As que ficam por isso aparecem como puladas.

Só sai o `target` que a própria ferramenta marcou, ignorado pelo Git e sem arquivo versionado:

- **Cargo:** com `CACHEDIR.TAG` dentro e um `Cargo.toml` ao lado.
- **Maven:** com a pasta `maven-status` dentro e um `pom.xml` ao lado.

O `build` do Gradle, o `node_modules`, links simbólicos e a pasta do projeto nunca são tocados. O motivo de cada linguagem está em
[Suporte por linguagem](../../referencia/suporte-por-linguagem.md). O tamanho soma os arquivos, e os que o Cargo liga em dois lugares contam duas vezes.

## Presets, bots e configurações

**Presets, bots e configurações** exporta os presets, as configurações dos projetos, os
bots, os vínculos e os agendamentos num JSON (`agent-vision-config.json`) e importa um arquivo desses em outra máquina. O que vai no arquivo e como a
importação junta com o que já existe estão em
[Presets](../presets-e-modelos.md#exportar-e-importar).

## Worktrees abertas

**Worktrees abertas** lista as worktrees que ainda existem (tarefa, branch, idade e espaço em disco),
com um botão para descartar cada uma (pede confirmação, e **Cancelar** volta atrás). Para saber antes o que cada uma ainda tem e descartar
várias com cópia, use o [Coveiro](revisao.md#coveiro-o-que-já-morreu). Também mostra as pastas da pasta de worktrees
que não pertencem mais a nenhuma tarefa, para você apagar à mão. Ver
[Worktrees](../../conceitos/worktrees.md).
