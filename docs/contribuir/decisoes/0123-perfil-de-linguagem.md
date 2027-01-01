# 0123. O perfil de linguagem responde por tudo o que depende da linguagem do projeto

- **Estado:** aceita
- **Data:** 2027-01-01

## Contexto

O perfil de linguagem nasceu para a janela Serviços e depois passou a dar a suíte que confere as entregas. O resto decidia sozinho: a suíte
do Rust era uma constante, a limpeza do build tinha a própria tabela, três buscas pulavam pastas por três listas diferentes, e a
atividade ao vivo reconhecia os comandos de teste por uma expressão que não conhecia Go, Maven nem Gradle. Nada dizia o que faltava em cada
linguagem, e uma linguagem nova entrava só em parte.

## Decisão

1. **O que depende da linguagem é um método de `LanguageProfile`, sem implementação padrão.** O compilador cobra a resposta de cada perfil,
   nem que seja "nada".
2. **O Rust tem um perfil**, com o `id` `cargo`, o nome de suíte que os projetos já guardam. Ele não sugere serviços nem inventa porta, log ou
   stack trace.
3. **A limpeza só apaga o que uma ferramenta marcou.** O perfil diz o nome da pasta, a marca dentro dela, o manifesto ao lado e até onde
   procurar uma mudança recente. Entra o `target` do Maven, com `maven-status`. As outras proteções da
   [0121](0121-worktree-entregue-e-build-das-paradas.md) não mudam.
4. **As buscas pulam uma lista só, a soma dos perfis.** `bin` e `obj` ficam de fora dela: só a busca dos serviços os pula, porque em muitos
   projetos são código do usuário.
5. **Os comandos de teste e de build são dados** (programa e argumentos), que o app recebe por `cargo bindings`. Quem monta a expressão é o app.
6. **O que cada linguagem tem sai numa [tabela gerada](../../referencia/suporte-por-linguagem.md).** O "não" vem do código. À mão, só o motivo.

A pasta `service_profiles` e a rota `/api/service-profiles` mantêm o nome.

## Alternativas descartadas

- **Um registro novo ao lado:** seriam dois lugares para dizer o que é uma linguagem, e o dos Serviços já tinha quase todas.
- **Uma regra em cada função:** é o que havia. A linguagem nova sempre ficava faltando em alguma.
- **Plugins:** a limpeza apaga pastas e a suíte roda comandos. Essas regras ficam no código revisado, compiladas com o daemon.

## Consequências

- Uma função nova que dependa da linguagem pede uma resposta a todos os perfis.
- A suíte `cargo` deixa de valer como prova quando nenhum teste roda no workspace.
- O `build` do Gradle fica: não tem uma marca que só ele grave.
- Uma pasta que uma linguagem gera some das buscas de todos os projetos, qualquer que seja a linguagem deles.
