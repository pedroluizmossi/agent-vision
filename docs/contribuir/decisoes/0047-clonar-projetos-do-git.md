# 0047. Clonar projetos do Git

- **Data:** 2026-12-21
- **Estado:** aceita

## Contexto

Um projeto era sempre uma pasta que já existia na máquina do daemon. Quem começa num repositório novo tinha de
clonar pelo terminal antes, e um sistema externo que fala com o daemon por token não tinha como trazer código:
sem a pasta, não há onde rodar uma tarefa.

Duas decisões anteriores limitam a solução. O daemon não chama o binário `git`
([0004](0004-libgit2-em-vez-do-binario-git.md)), porque ele executa comandos da configuração do repositório, e
os agents editam essas pastas. E a libgit2 foi compilada sem rede ([0005](0005-core-sem-rede.md)): não fala
https nem SSH e não conhece o login que o usuário já tem (credential helpers, `gh`, chaves).

## Decisão

1. **Duas cópias.** O binário `git` clona e busca num **espelho** (`<dados>/git/<id do projeto>.git`, um
   repositório `--bare`), que nenhum agent recebe. A pasta do projeto nasce do espelho, e dali em diante só a
   libgit2 mexe nela, inclusive para trazer as novidades do espelho. É a única exceção à 0004, e mora num módulo
   só (`git_remote.rs`).
2. **O login é o da máquina.** O daemon não pede, não recebe e não guarda credencial. Um endereço com senha é
   recusado, e o usuário de um endereço `https` é descartado: pode ser um token. Nada pergunta: sem login, o clone
   falha com o motivo.
3. **O endereço não é confiável.** Só `https`, SSH e `http` da própria máquina. Caminho local, `file://` e os
   transportes que executam comandos (`ext::`) são recusados, e o git recebe a lista de protocolos liberados.
   Submódulos e arquivos do LFS não são baixados.
4. **Tokens têm escopo próprio** (`projects:clone`), separado do `projects:write`: clonar usa o login do usuário.
   Um token só alcança os servidores de `AV_CLONE_HOSTS`, vazia por padrão, e não escolhe a pasta de destino.
5. **Clonar e buscar são jobs** ([0017](0017-operacoes-longas-como-jobs-e-tela-de-atividade.md)). O clone acontece numa pasta temporária e só
   vira projeto no fim; falha e cancelamento não deixam nada.
6. **Buscar nunca perde trabalho.** `origin/*` e as tags são sempre atualizadas. A branch atual só avança em
   fast-forward, sem mudança local e sem tarefa trabalhando na pasta. As worktrees das tarefas não são tocadas.
7. **Apagar os arquivos é opcional, só do mestre e só do que o agent-vision clonou**, e é recusado se houver
   mudança, stash ou commit que o remoto não tem, worktree aberta ou tarefa em andamento.

## Alternativas

- **libgit2 com rede:** traria OpenSSL e libssh2 para o build dos dois sistemas e ainda não usaria os credential
  helpers nem o `~/.ssh/config`.
- **`git` direto na pasta do projeto:** um agent que mudasse o `.git/config` faria o daemon executar o que ele
  quisesse na próxima busca.
- **Clonar pela API do GitHub com o `gh`:** só serve a um provedor.

## Consequências

- O espelho ocupa espaço além da pasta do projeto. Ele some com o projeto.
- Clonar exige o `git` instalado; o resto do daemon continua sem precisar dele.
- **Histórico recente** traz 50 commits por branch. A libgit2 apaga o limite do histórico (`.git/shallow`) ao buscar
  de um repositório local, e o daemon o regrava depois de cada busca.
- Buscar só vale para o que o agent-vision clonou: outras pastas não têm espelho.
- O espelho separa a configuração, não os privilégios: um agent com autonomia de escrita roda como o usuário e
  alcança o espelho se quiser ([Segurança](../../conceitos/seguranca.md)).
