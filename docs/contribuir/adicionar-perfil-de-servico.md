# Adicionar um perfil de serviço

Como ensinar ao agent-vision uma linguagem ou framework novo: o que é um perfil de linguagem, o que cada parte faz, as
regras que ele precisa seguir e como testar. O perfil nasceu para a janela [Serviços](../guias/servicos.md) e hoje responde também
pela suíte que confere as entregas, pela limpeza do build, pelas pastas que as buscas pulam e pelos comandos da atividade ao vivo
([ADR 0123](decisoes/0123-perfil-de-linguagem.md)). O que cada um já atende está em
[Suporte por linguagem](../referencia/suporte-por-linguagem.md). O código fica em `crates/core/src/service_profiles/`.

## O que é um perfil

Tudo o que depende da linguagem de um projeto fica atrás do trait `LanguageProfile`. O core, o daemon e o app só conhecem
essa interface: um perfil novo é **um arquivo ao lado**, listado em `PROFILES`, e o núcleo e o app não
mudam.

Um perfil é **dados mais funções puras**, compilado junto com o daemon. Não é sistema de plugins:
nada de código externo.

Perfis disponíveis:

| Arquivo | `id` | O que cobre |
| ------- | ---- | ----------- |
| `rust.rs` | `cargo` | A suíte, o `target` e os comandos do Cargo. Não sugere serviços. O `id` é o nome da suíte que os projetos já guardam. |
| `spring.rs` | `java-spring` | Spring Boot com Maven (`spring-boot-maven-plugin`), Gradle (`org.springframework.boot`) e configurações de execução do IntelliJ (`.run/*.run.xml`); porta no log, URL de saúde do Actuator, stack trace e resolução do arquivo de uma classe. |
| `java.rs` | `java` | Módulos Java/Maven executáveis **sem** Spring Boot (classe com `main`, `maven-assembly-plugin`), com a escolha do JDK; pula os módulos que o `java-spring` reconhece. Define as linhas de log de Java, que o `java-spring` reusa. |
| `node.rs` | `node` | Scripts `dev`/`start` em projetos npm, pnpm e Yarn. |
| `python.rs` | `python` | Django e ASGI/Uvicorn com uv, venv ou Python do ambiente. |
| `go.rs` | `go` | Pacotes executáveis em módulos e workspaces Go. |

`jdk.rs` acha os JDKs instalados (só lendo o arquivo `release` de cada um, sem executar nada) e chega aos
perfis pelo `SuggestContext`.

## O trait

```rust
pub trait LanguageProfile: Send + Sync {
    fn id(&self) -> &'static str;
    fn label(&self) -> &'static str;
    fn manifests(&self) -> &'static [&'static str];
    fn suggest(&self, files: &ProjectFiles, ctx: &SuggestContext) -> Vec<ServiceSuggestion>;
    fn port_markers(&self) -> &'static [PortMarker] { &[] }
    fn stack_frame(&self) -> Option<StackFramePattern>;
    fn log_lines(&self) -> &'static [&'static str];
    fn source_path(&self, symbol: &str, file: &str) -> Option<SourceQuery>;
    fn test_suite(&self) -> Option<(&'static str, &'static [&'static str])>;
    fn no_tests(&self, output: &str) -> bool;
    fn build_dirs(&self) -> &'static [BuildDir];
    fn generated_dirs(&self) -> &'static [&'static str];
    fn dev_commands(&self) -> DevCommands;
}
```

| Método | Para que serve | Quem usa |
| ------ | -------------- | -------- |
| `id` | Identificador estável, usado nas rotas (`java-spring`). | `resolve-source`, `GET /api/service-profiles` |
| `label` | Nome para mostrar. | o app |
| `manifests` | Nomes de manifestos que ativam o perfil. | A busca compartilhada do core. |
| `suggest` | Reconhece o projeto pelos arquivos de build e devolve os serviços sugeridos, com o comando montado pelo próprio perfil. | `GET /api/projects/{id}/services/suggestions`, o diálogo de serviço |
| `port_markers` | Trechos de log seguidos da porta (`Tomcat started on port`). | o `LogScanner` do daemon, que mostra a porta do serviço |
| `stack_frame` | Expressão regular de uma linha de stack trace, com os prefixos das bibliotecas conhecidas. | o app, que transforma o frame em link e apaga os de biblioteca |
| `log_lines` | Expressões regulares dos formatos de linha de log. | o app, para colorir e compactar o log |
| `source_path` | Onde procurar o arquivo de um símbolo de stack trace (fim do caminho e pastas preferidas). | `resolve_source`, `GET /api/projects/{id}/resolve-source` |
| `test_suite` | A suíte de testes da linguagem: programa do `PATH` e argumentos fixos, nunca um executável da pasta do projeto. O nome da suíte é o `id` do perfil. | a verificação das entregas ([0044](decisoes/0044-verificacao-por-execucao-e-desfechos.md)), `check_suites` de `GET /api/system` |
| `no_tests` | Se a saída da suíte mostra que nenhum teste rodou; essa rodada não vale como prova. | a verificação das entregas |
| `build_dirs` | As pastas de build que podem ser apagadas: o nome, a marca que a ferramenta grava dentro, o manifesto ao lado e até quantos níveis abaixo procurar uma mudança recente. | a [limpeza do build](../guias/app/manutencao.md#limpar-o-build-das-worktrees-paradas) |
| `generated_dirs` | Nomes de pastas de build e de dependências, que não são código do usuário. | as buscas: serviços, `@arquivo` fora de um repositório e projetos dentro de uma pasta |
| `dev_commands` | Os comandos de teste e de build: os programas e os argumentos depois deles. | a atividade ao vivo do app, por `app/src/bindings/dev-commands.json` |

Um método sem nada a dizer devolve vazio, `None` ou `false`. Os métodos novos não têm implementação padrão, para nenhum perfil ficar
sem resposta.

### `build_dirs`

**O que entra aqui é apagado.** A marca precisa ser algo que só aquela ferramenta grava (`CACHEDIR.TAG`, `maven-status`). Um nome comum, como
`build` ou `dist`, não basta: sem marca, devolva vazio e registre o motivo na tabela de suporte. Em `depth`, use dois níveis se todo build
muda algo perto da raiz, ou `usize::MAX` se ele pode trocar só um arquivo no fundo.

### `generated_dirs`

A lista vale para projetos de todas as linguagens. Não inclua um nome que outra linguagem use para código, como `bin`.

### `suggest`

Recebe um `ProjectFiles` (a única forma de ler a pasta do projeto) e um `SuggestContext` (o que a
sugestão sabe da máquina, como os JDKs). Devolve `ServiceSuggestion`s:

- `input`: o que iria para o formulário (`ServiceInput`: nome, comando, pasta relativa, variáveis,
  arquivo `.env`, URL de saúde e preparação);
- `profile`: o `id` do perfil;
- `source`: o arquivo de onde a sugestão veio, relativo ao projeto;
- `warning`: um `SuggestionWarning` quando a sugestão sabe que não vai funcionar como está (por exemplo,
  `JdkMissing`: nenhum JDK da versão que o projeto pede). O app traduz o aviso pelo `kind`; um aviso
  novo é uma variante nova do enum, com o texto em `en` e `pt` no app.

Uma sugestão pode trazer uma **preparação** (`ServicePrepare`): um comando que roda antes do principal,
no mesmo PTY e com o mesmo ambiente (como `mvn -q generate-sources`, o "Before launch" do IntelliJ); se
falhar, o principal não roda.

`suggestions_with` junta as sugestões de todos os perfis, na ordem de `PROFILES`, descarta as inválidas
(nome vazio ou maior que `MAX_NAME`, comando vazio ou maior que `MAX_COMMAND`, URL de saúde que não seja
local) e tira as que repetem comando e pasta.

### Padrões de log e de stack trace

Os padrões são **dados**, no dialeto de expressões regulares do **JavaScript**: quem aplica é o app
(`app/src/lib/log-format.ts` e `app/src/lib/stack-trace.ts`); o core não tem motor de regex.

- `log_lines`: ancorados no começo da linha (`^`), com até `MAX_LOG_PATTERN` (1000) caracteres e grupos
  nomeados entre `level`, `context`, `thread`, `logger`, `message`, `time` e `pid`; `level` e `message`
  são obrigatórios. O app colore cada grupo e, no modo compacto, tira a thread e o contexto vazio.
- `stack_frame`: com a flag `g`, grupos nomeados `symbol`, `file` e, opcional, `line`. `library` lista os
  prefixos de `symbol` das bibliotecas (`org.springframework.`), cujos frames ficam mais apagados no log.

O app aplica os padrões de **todos** os perfis em todo log; não repita num perfil o que outro já cobre
(o `java` devolve `None` em `stack_frame` e `source_path` porque o `java-spring` já tem os de Java).

## Regras

O conteúdo do projeto **não é confiável**: os agents editam essas pastas. Por isso:

- **Toda leitura passa por `ProjectFiles`:** só dentro da pasta, sem seguir links, arquivos regulares de
  até `MAX_FILE_BYTES` (256 KiB), no máximo `MAX_READS` (200) leituras e `MAX_ENTRIES` (20 mil) entradas
  de pasta por consulta, profundidade limitada. Use `read`, `is_file`, `is_dir`, `list`, `find` e
  `find_ext`; as buscas pulam as pastas ocultas, as de `generated_dirs` de todos os perfis, `bin` e `obj`.
- **O comando é sempre montado pelo perfil** a partir de formas conhecidas (`./mvnw spring-boot:run`,
  `<gradlew|gradle> bootRun`). Texto lido de arquivo só entra depois de passar por um conjunto de
  caracteres restrito, e nunca como comando.
- **Sugestão não é configuração.** Nada no perfil salva nem executa: a rota só devolve sugestões, e o
  usuário revisa o comando inteiro no diálogo antes de salvar.
- **Saúde só local:** a URL sugerida passa por `local_health_url` (`http(s)://` com host `localhost`,
  `127.0.0.1` ou `[::1]`, sem usuário nem senha). O core valida ao salvar e o daemon de novo antes de
  cada consulta.
- **Contexto de fora do projeto** vem só do `SuggestContext`, nunca do cliente nem do repositório.
- **Uma sugestão por módulo:** dois perfis não sugerem o mesmo módulo. Se o seu perfil cobre algo que
  outro já reconhece, pule esses módulos (como o `java` faz com `spring::is_boot_module`).
- **Porta:** o `LogScanner` procura as marcas de todos os perfis linha a linha, tirando as sequências
  ANSI e juntando linhas partidas entre leituras do PTY. `PortMarker` indica se a porta vem como
  número, URL ou endereço após a marca.

## Passo a passo

1. Crie `crates/core/src/service_profiles/<linguagem>.rs` com um `//!` no topo explicando as regras do
   perfil (o que reconhece, que comandos monta, limites), como `spring.rs` e `java.rs`.
2. Implemente `LanguageProfile`. Use o perfil Node.js como exemplo de descoberta estática e
   geração de sugestão. `source_path` pode devolver um caminho informado pelo runtime
   (`SourceQuery::Reported`) ou um sufixo para buscar no projeto (`SourceQuery::Suffix`).
3. Declare o módulo em `service_profiles/mod.rs` (`mod <linguagem>;`) e acrescente o perfil a `PROFILES`.
   A ordem é a prioridade das sugestões.
4. Se a sugestão puder vir com um aviso novo, acrescente a variante em `SuggestionWarning`, rode
   `cargo bindings` e trate o `kind` no app (`ServiceDialog.tsx`, textos em `en` e
   `pt`).
5. Se a sugestão depender de algo da máquina (como o JDK), leve a informação pelo `SuggestContext`, que
   os testes montam com pastas temporárias.
6. Em `support.rs`, dê ao perfil um projeto de exemplo, as saídas da suíte e o motivo de cada "não". Regere a
   [tabela](../referencia/suporte-por-linguagem.md) com `UPDATE_REFERENCE_DOCS=1 cargo test -p av-core suporte_em_dia`.
7. Rode `cargo bindings`, para o app receber os comandos de `dev_commands`, e cubra-os em `app/src/lib/live.test.ts`.
8. Documente o perfil em [Serviços](../guias/servicos.md), se ele sugere serviços.

## Testes

Os testes ficam no fim de cada arquivo de perfil e no de `mod.rs`. Monte projetos em pastas temporárias
(`tempfile::tempdir()`) e confira:

- as sugestões para os layouts que o perfil reconhece (multi-módulo, wrapper, preparação), e que ele
  ignora o que não é dele;
- os limites de leitura e a recusa a links (`leitura_limitada_e_sem_links`);
- as marcas de porta, inclusive com ANSI e linha partida (`porta_com_ansi_e_linha_partida_entre_leituras`);
- a resolução do arquivo, se houver (`resolve_classe_dentro_do_projeto`);
- os padrões de log (`padroes_de_linha_de_log_sao_dados_validos`).

### Os mesmos padrões no core e no app

Como quem executa as expressões é o app, os padrões precisam ser testados lá também.
`padroes_de_linha_de_log_sao_dados_validos` (em `mod.rs`) confere, para todos os perfis, que cada linha de
log começa com `^`, cabe em `MAX_LOG_PATTERN`, tem `level` e `message` e só usa grupos conhecidos. Para o
perfil `java`, ele também lê `app/src/lib/log-format.test.ts` e falha se algum padrão não aparecer ali,
com a mensagem "log-format.test.ts desatualizado".

O lado do app (`log-format.test.ts`) copia os padrões como constantes (`LOG4J_CONTEXT`, `TTCC`,
`SPRING_BOOT`, `FRAME`) e os exercita com linhas de log reais. Ao criar um perfil com `log_lines`:

1. copie os padrões, com o mesmo texto, para constantes em `app/src/lib/log-format.test.ts` e escreva os
   testes com linhas reais;
2. acrescente o seu perfil à conferência do teste do core, como o `java`, para que uma mudança de um
   lado sem o outro quebre o `cargo test`.

Rode só os testes relacionados:

```sh
cargo test -p av-core service_profiles
cd app && pnpm vitest run src/lib/log-format.test.ts src/lib/stack-trace.test.ts src/lib/live.test.ts
```

Mais sobre testes em [Testes](testes.md).
