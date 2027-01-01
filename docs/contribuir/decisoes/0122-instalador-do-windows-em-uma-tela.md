# 0122. O instalador do Windows tem uma tela só, por cima do modelo do Tauri

- **Status:** aceita
- **Data:** 2027-01-01

## Contexto

O `-setup.exe` era o assistente padrão do NSIS: em inglês, com a arte antiga e quatro cliques até abrir o app. Com o agent-vision já instalado, ele ainda
perguntava se era para desinstalar antes, com essa opção marcada.

O Tauri gera o instalador a partir de um modelo próprio (`installer.nsi`), que cuida de arquivos, registro, atalhos, atualização pelo app e desinstalação.
As opções dele trocam imagens e textos, não as páginas.

## Decisão

1. **Uma janela, um clique.** O botão diz **Instalar**, **Atualizar** ou **Reinstalar**, conforme o que há no computador. A pasta e o atalho ficam em
   **Opções**. A barra corre na mesma janela, o app abre e ela se fecha.
2. **Sem cópia do modelo.** `app/src-tauri/installer/tela.nsh` entra pelo `installerHooks`, que o Tauri inclui antes das páginas, e troca as macros do MUI2 que
   desenham cada uma. O resto continua sendo do Tauri e chega com as atualizações dele.
3. **Instalar por cima não desinstala antes**, como o atualizador do app já fazia. A exceção é o `.msi`: ele sai primeiro, pelo desinstalador do Windows.
4. **Com o app aberto, a pergunta vem antes da cópia.** Recusar volta para a primeira tela.
5. **Uma mudança no modelo para a compilação.** O gancho confere se cada macro foi usada e trata variável desconhecida como erro. No CI,
   `scripts/windows-installer-e2e.py` empacota um app de mentira e percorre a janela.

## Alternativas descartadas

- **Copiar o modelo para o repositório (`nsis.template`):** umas 700 linhas para comparar a cada versão do Tauri, e uma correção dele poderia ficar de fora.
- **Só trocar imagens e textos:** melhora a aparência, mas mantém os quatro cliques e a pergunta sobre desinstalar.
- **Um programa próprio que chama o instalador:** dá animações e liberdade total, ao custo de mais um executável para compilar, assinar e testar.

## Consequências

- O `.msi` continua com o assistente padrão, em inglês, para quem distribui o app em várias máquinas.
- A desinstalação passa a ter português e o ícone do app, com as páginas do MUI2.
- **Desinstalar** deixa de ser oferecido ao abrir de novo a mesma versão: fica nas Configurações do Windows.
- O gancho depende dos nomes das macros do MUI2, das variáveis do Tauri e da ordem das páginas. Os dois primeiros param a compilação; a ordem, o teste.
- O mesmo gancho põe o `av` no `PATH` do usuário (`installer/path.nsh`, [ADR 0119](0119-o-app-traz-o-av.md)).
- O aviso do SmartScreen não muda: o instalador continua sem assinatura.
