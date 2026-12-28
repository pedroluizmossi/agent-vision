# 0078. Canal beta do Linux, por pré-releases do GitHub

- **Estado:** aceita
- **Data:** 2026-12-28
- **Complementa:** [0062](0062-atualizacao-pelo-app-e-pela-cli.md)

## Contexto

Testar uma mudança no app instalado exigia uma release: commit de versão, CI e uns 15 minutos, quase todos do instalador do Windows.

## Decisão

- **Um workflow à parte (`beta.yml`)**, manual, em qualquer branch. Compila só o AppImage e a `av` do Linux, sem esperar o CI.
- **O canal é um endereço.** Uma pré-release fixa de tag `beta` guarda só o `latest.json`, e quem quer seguir aponta o
  `AV_UPDATE_URL` para ele. Não há seletor na tela. Quem não mexe nisso lê `releases/latest`, que ignora pré-releases.
- **A versão é `X.Y.Z-beta.N`**, carimbada na execução. `N` é o número da execução do workflow, e `X.Y.Z` é a próxima estável
  possível: o beta fica entre a última e qualquer próxima.
- **O canal é recalculado, não empurrado.** Cada atualização escolhe a maior versão entre as releases publicadas. Execuções fora de
  ordem, repetidas ou canceladas na fila chegam ao mesmo resultado, e a `release.yml` usa o mesmo caminho para levar a estável
  a quem está no beta.
- **A assinatura é a mesma da estável, num job que não roda nada da branch.** Os scripts e as dependências dele vêm da `master`.

## Alternativas descartadas

- **Ensaio da `release.yml`.** Já existia, mas compila também para o Windows e o app instalado não se atualiza por ele.
- **Chave própria para o beta.** O app só conhece uma chave pública: a volta à estável deixaria de funcionar.
- **Grupo de concorrência no workflow inteiro.** O GitHub guarda uma espera só e cancela a anterior: um beta sumiria.

## Consequências

- A regra "o código da branch não alcança a chave" vale para as dependências e os scripts, não para quem pode editar o `beta.yml`
  numa branch: o GitHub usa o workflow da própria branch. Quem tem permissão de escrita no repositório segue sendo de confiança.
- O beta não passa pelo CI. A [cópia do banco](0077-copia-do-banco-ao-trocar-de-versao.md) é a rede de proteção.
- Um beta de uma versão maior (`0.35.0-beta.N`) segura o canal até sair uma estável ou outro beta acima dele.
