# 0078. Canal beta, por pré-releases do GitHub

- **Estado:** aceita
- **Data:** 2026-12-28, com o seletor acrescentado no mesmo dia e o Windows em 2027-01-01
- **Complementa:** [0062](0062-atualizacao-pelo-app-e-pela-cli.md)

## Contexto

Testar uma mudança no app instalado exigia uma release: commit de versão, CI e uns 15 minutos, quase todos do instalador do Windows.

## Decisão

- **Um workflow à parte (`beta.yml`)**, manual, em qualquer branch. Compila só o AppImage, o `-setup.exe` e a `av` dos dois
  sistemas, sem esperar o CI. A primeira versão era só do Linux, porque o instalador do Windows respondia por quase todo o tempo.
- **O canal é um endereço.** Uma pré-release fixa de tag `beta` guarda só o `latest.json`. Quem está na estável, o padrão, lê
  `releases/latest`, que ignora pré-releases.
- **O usuário escolhe o canal**, em **Configurações → Sistema → Atualizações** ou com `av update --channel`. A primeira versão desta
  decisão não tinha seletor, só o `AV_UPDATE_URL`: exigia editar o atalho do app, o shell e o ambiente do daemon, um por um. A
  variável continua valendo e ganha da escolha, para espelhos e para desligar a procura.
- **A escolha é um arquivo, `update-channel`, ao lado do banco**, e vale para o app, o daemon e a `av`. O `av update` precisa dela com
  o daemon parado, e só o daemon abre o banco. Um conteúdo estranho conta como estável.
- **Só se oferece o beta a quem pode instalá-lo.** Fora do Linux e do Windows x86_64 a opção fica desligada, e num app instalado
  por `.deb`, `.rpm` ou `.msi` também. O `.msi` não aceita `-beta.N` na versão.
- **A versão é `X.Y.Z-beta.N`**, carimbada na execução. `N` é o número da execução do workflow, e `X.Y.Z` é a próxima estável
  possível: o beta fica entre a última e qualquer próxima.
- **O canal é recalculado, não empurrado.** Cada atualização escolhe a maior versão entre as releases publicadas. Execuções fora de
  ordem, repetidas ou canceladas na fila chegam ao mesmo resultado, e a `release.yml` usa o mesmo caminho para levar a estável
  a quem está no beta.
- **A assinatura é a mesma da estável, num job que não roda nada da branch.** Os scripts e as dependências dele vêm da `master`.

## Alternativas descartadas

- **Ensaio da `release.yml`.** Já existia, mas gera todos os pacotes e o app instalado não se atualiza por ele.
- **Chave própria para o beta.** O app só conhece uma chave pública: a volta à estável deixaria de funcionar.
- **Grupo de concorrência no workflow inteiro.** O GitHub guarda uma espera só e cancela a anterior: um beta sumiria.
- **O canal como preferência do app (`localStorage`).** A `av` e o daemon não a leem, e cada navegador teria a sua.
- **O canal no banco.** A `av` dependeria do daemon no ar para se atualizar.

## Consequências

- O beta só sai com os dois sistemas prontos: ele espera o pacote mais lento, e uma falha no Windows segura também o do Linux.
  Publicar um sem o outro deixaria o canal sem pacote para quem o segue no outro sistema.
- O beta fica ao alcance de qualquer usuário, e não só de quem testa uma branch: a tela avisa que ele não passa por todos os
  testes. Publicar um beta passa a chegar a essas pessoas.
- Voltar para a estável não instala nada: a pessoa segue no beta até sair uma estável maior que ele.
- A regra "o código da branch não alcança a chave" vale para as dependências e os scripts, não para quem pode editar o `beta.yml`
  numa branch: o GitHub usa o workflow da própria branch. Quem tem permissão de escrita no repositório segue sendo de confiança.
- O beta não passa pelo CI. A [cópia do banco](0077-copia-do-banco-ao-trocar-de-versao.md) é a rede de proteção.
- Um beta de uma versão maior (`0.35.0-beta.N`) segura o canal até sair uma estável ou outro beta acima dele.
