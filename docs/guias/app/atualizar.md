---
id: atualizar
title_en: Update agent-vision
category: settings
order: 50
icon: Download
keywords: [atualização, nova versão, upgrade, update, release, instalar, canal, beta, estável, novidades, changelog, notas]
---

# Atualizar o agent-vision

Clique no número da versão no cabeçalho para ler as novidades. Quando houver uma versão
disponível, escolha **Atualizar**. O app só baixa e instala a atualização quando você pede.

## Novidades

A versão que você usa fica no cabeçalho, ao lado do ícone do app. Clique nela para abrir **Novidades**, que mostra:

- a versão do app, a do daemon e a última publicada;
- **Procurar atualização**, que pergunta na hora, e **Atualizar para a…**, quando há uma nova;
- as notas das últimas versões, com a sua marcada como **em uso** e as mais novas como **nova**.

O mesmo lugar abre pelo rodapé de **Configurações** e pela paleta (`Ctrl+K`), em **Novidades do agent-vision**. Um ponto no
ícone do app avisa que há versão nova, também quando você a pulou.

Na primeira abertura depois de atualizar, um aviso oferece **Ver o que mudou**. Sem internet, a janela diz que não conseguiu ler
as notas e leva à página do GitHub.

## Pelo app

1. Clique em **Atualizar**. O diálogo mostra a sua versão e o que muda na nova.
2. Clique em **Baixar**. Pode fechar o diálogo e continuar trabalhando.
3. Com o download pronto, escolha:
   - **Reiniciar e atualizar**: o app fecha, troca de versão e abre de novo;
   - **Quando as tarefas terminarem**: o app espera e faz isso sozinho assim que nada estiver rodando. Aparece quando há
     tarefas em andamento que a troca interromperia.

**Pular esta versão** esconde o botão até sair a seguinte. Ela continua disponível em **Novidades**. Se a instalação falhar, por exemplo porque você cancelou a senha, o
app continua aberto na versão atual e mostra o motivo.

| Como você instalou | O que acontece |
| --- | --- |
| Windows (`.exe` ou `.msi`) | o instalador abre com uma barra de progresso, e o app volta no fim |
| AppImage | o próprio arquivo é trocado, no mesmo lugar e com o mesmo nome |
| `.deb` ou `.rpm` | o sistema pede a senha de administrador |
| Compilado do código | o app não consegue se trocar: o diálogo abre a página da release |

### O que acontece com as tarefas

Depende de [quem abriu o daemon](../../comecar/daemon-e-app.md#o-daemon-do-app):

| Daemon | Ao atualizar o app |
| --- | --- |
| Do app, no Linux | As tarefas continuam enquanto o app reabre. O daemon troca de versão sozinho quando não há tarefa, serviço nem terminal rodando. Até lá, uma faixa no topo mostra as duas versões, com **Trocar agora**, que diz o que vai parar antes de você confirmar. |
| Do app, no Windows, ou [embutido](../../comecar/daemon-e-app.md#daemon-embutido-no-app) | As tarefas e os serviços param com a troca. O diálogo diz quantos são. |
| Separado (`av daemon`) | As tarefas continuam, e o daemon fica na versão antiga até você o [reiniciar](#pela-cli). |

Por exemplo: no Windows, com duas tarefas rodando, o diálogo diz "2 tarefas em andamento serão interrompidas". Escolha **Quando as
tarefas terminarem**, feche o diálogo e siga a conversa. As tarefas agendadas para mais tarde não seguram a espera.

A primeira versão com esse aviso é a 0.28.0. Quem usa uma anterior baixa essa pela
[página de releases](https://github.com/pedroluizmossi/agent-vision/releases/latest).

## Pela CLI

Atualizar o app atualiza também o `av` que as CLIs ligadas usam, sem ligá-las de novo. A CLI `av` que você instalou à parte se
atualiza sozinha:

```sh
av update --check     # só diz se há versão nova
av update             # baixa, confere e troca o av
av update --restart   # e reinicia o daemon
```

Se você roda o daemon à parte (`av daemon`), ele continua na versão antiga até reiniciar, o que encerra as tarefas em
andamento. Por isso o `av update` só reinicia com `--restart`, e nunca troca um
daemon mais novo que o `av` (o do app no canal beta). Com o app e esse daemon em versões diferentes,
uma faixa no topo do app diz quais são e como resolver. Num daemon
mantido pelo systemd, use `av update` e reinicie a unidade.

Se o `av` está numa pasta em que você não pode gravar, o comando para e a versão atual fica como estava.

## Canal de atualização

**Configurações → Sistema → Atualizações → Canal de atualização** diz quais versões você recebe:

| Canal | O que recebe |
| --- | --- |
| **Estável** (padrão) | só as versões prontas |
| **Beta** | também as que ainda estão em teste, e as estáveis quando saem |

As betas saem sem passar por todos os testes. A escolha vale para o app, o daemon e a `av` desta máquina. Pela CLI:

```sh
av update --channel beta      # passa a seguir as betas e já atualiza
av update --channel stable    # volta para as estáveis
```

Ao voltar para **Estável**, nada é desinstalado: você fica na versão que tem até sair uma estável mais nova. Por exemplo, na
`0.36.0-beta.4`, a próxima oferecida é a `0.36.0`.

As betas existem para Linux e Windows x86_64. O app só as instala se veio do AppImage ou do `-setup.exe`: num `.deb`, `.rpm` ou
`.msi`, **Beta** aparece desligado. Com
[`AV_UPDATE_URL`](../../referencia/ambiente.md#endereço-armazenamento-e-segurança) definida, vale o endereço dela, e o canal fica travado.

## Se precisar voltar

Na primeira vez que uma versão diferente abre o seu banco, o daemon guarda uma cópia dele como estava. Ela fica na pasta
`agent-vision.db.copies`, junto do banco, com as três últimas. Para usar uma, siga
[Restaurar o banco](../../contribuir/release.md#restaurar-o-banco). Sem espaço em disco para a cópia, o daemon não sobe e avisa o
motivo: libere espaço e abra de novo.

## Desligar

**Configurações → Sistema → Atualizações** tem **Procurar versão nova** e **Mostrar o que mudou depois de atualizar**, ligados por
padrão, e **Procurar agora**. A consulta pede um arquivo público ao GitHub e não envia nada seu nem da sua máquina. As notas vêm
da lista pública de releases, só quando você abre **Novidades**, o diálogo da atualização ou procura na hora. Para desligar no app, no daemon e na CLI de uma vez,
defina [`AV_UPDATE_URL=0`](../../referencia/ambiente.md#endereço-armazenamento-e-segurança).

## Por dentro: como sei que o arquivo é o certo?

Cada pacote é assinado na publicação com uma chave que não fica no repositório. O app e a CLI só instalam se a assinatura conferir
com a chave pública que já veio com eles, e se ela for daquele arquivo e daquela versão. Trocar o arquivo na página da release não
basta, nem oferecer uma versão antiga como se fosse nova. A decisão está na
[ADR 0062](../../contribuir/decisoes/0062-atualizacao-pelo-app-e-pela-cli.md).
