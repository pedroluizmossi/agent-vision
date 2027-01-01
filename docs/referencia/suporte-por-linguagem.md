---
id: suporte-por-linguagem
title: Suporte por linguagem
title_en: Language support
category: reference
order: 95
icon: Braces
keywords: [linguagens, rust, java, maven, gradle, spring, node, python, go, languages, tests, build, support]
---

# Suporte por linguagem

Procure a linguagem do seu projeto na coluna e veja o que o agent-vision já faz com ela. Os números levam ao que falta.

A tabela sai dos perfis de linguagem (`crates/core/src/service_profiles/`), e um teste confere se está em dia. Para mudá-la, edite o
perfil e rode `UPDATE_REFERENCE_DOCS=1 cargo test -p av-core suporte_em_dia`. Para acrescentar uma linguagem, veja
[Adicionar um perfil](../contribuir/adicionar-perfil-de-servico.md).

<!-- suporte -->

| Função | Rust | Java / Spring Boot | Java / Maven | Node.js | Python | Go |
| --- | --- | --- | --- | --- | --- | --- |
| Sugerir serviços | não (1) | sim | parcial (2) | sim | parcial (3) | sim |
| Porta no log | não (4) | sim | não (5) | parcial (6) | sim | parcial (7) |
| Link no stack trace | não (8) | sim | sim | sim | sim | sim |
| Formato do log | não (9) | sim | sim | não (10) | parcial (11) | parcial (12) |
| Testes para verificar a entrega | sim | parcial (13) | sim | parcial (14) | parcial (15) | sim |
| Perceber que nenhum teste rodou | sim | parcial (16) | sim | sim | sim | sim |
| Limpar o build | sim | parcial (17) | sim | não (18) | não (19) | não (20) |
| Reconhecer teste e build na atividade ao vivo | sim | sim | sim | sim | parcial (21) | sim |

1. **Rust: Sugerir serviços.** Nada no `Cargo.toml` diz qual binário é um servidor.
2. **Java / Maven: Sugerir serviços.** No `cmd` do Windows, não sugere.
3. **Python: Sugerir serviços.** Só Django e ASGI (FastAPI e Starlette).
4. **Rust: Porta no log.** Nenhum formato foi conferido ainda.
5. **Java / Maven: Porta no log.** Um servidor Java genérico não anuncia a porta num formato conhecido.
6. **Node.js: Porta no log.** Só quando o servidor anuncia a URL com `Local:` ou `Server listening at`.
7. **Go: Porta no log.** Só o anúncio do Gin e o do Echo.
8. **Rust: Link no stack trace.** Nenhum formato foi conferido ainda.
9. **Rust: Formato do log.** Nenhum formato foi conferido ainda. Vale só o realce comum a todas as linguagens, de data e nível.
10. **Node.js: Formato do log.** Vale só o realce comum a todas as linguagens, de data e nível.
11. **Python: Formato do log.** Só `NÍVEL: mensagem`, o formato do Uvicorn.
12. **Go: Formato do log.** Só o formato de texto do `slog`.
13. **Java / Spring Boot: Testes para verificar a entrega.** Com Maven, pela suíte `java`. O Gradle não tem suíte.
14. **Node.js: Testes para verificar a entrega.** Só o `node --test`. Para Vitest, Jest e outros, use **Outro comando**.
15. **Python: Testes para verificar a entrega.** Só o `unittest`. Para o pytest, use **Outro comando**.
16. **Java / Spring Boot: Perceber que nenhum teste rodou.** Com Maven, pela suíte `java`. O Gradle não tem suíte.
17. **Java / Spring Boot: Limpar o build.** Só o `target` do Maven. O `build` do Gradle não tem uma marca que só ele grave, e o nome é comum em código do usuário.
18. **Node.js: Limpar o build.** O `node_modules` ocupa pouco e precisa de rede para voltar. `dist` e `build` não têm marca.
19. **Python: Limpar o build.** O ambiente virtual precisa de rede para voltar, e o resto ocupa pouco.
20. **Go: Limpar o build.** O build fica no cache do Go, fora da worktree.
21. **Python: Reconhecer teste e build na atividade ao vivo.** Só os testes: nenhum comando de build é reconhecido.

<!-- /suporte -->

## O que é cada função

- **Sugerir serviços**, **Porta no log**, **Link no stack trace** e **Formato do log**: a janela
  [Serviços](../guias/servicos.md#perfis-de-linguagem).
- **Testes para verificar a entrega** e **Perceber que nenhum teste rodou**: a suíte que
  [confere cada entrega](../guias/app/backlog.md#verificação-da-entrega). **Outro comando** roda qualquer suíte, mas só o código de
  saída conta.
- **Limpar o build**: o [build das worktrees paradas](../guias/app/manutencao.md#limpar-o-build-das-worktrees-paradas).
- **Reconhecer teste e build na atividade ao vivo**: no Mural ao vivo, o painel de uma sessão do terminal diz **Executando testes**
  ou **Compilando projeto** no lugar de **Executando comando**.
