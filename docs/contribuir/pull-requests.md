# Como escrever um pull request

Dê ao PR um título que descreva o efeito da mudança. Use o [modelo do projeto](../../.github/pull_request_template.md) como ponto de partida. Quem revisa deve conseguir decidir o que olhar primeiro e como confirmar o resultado sem ter acompanhado a conversa original.

No GitHub, edite o texto que aparece ao abrir o PR. Pela CLI, escreva a descrição em um arquivo temporário e passe o caminho a `gh pr create --body-file`. Remova as instruções, os campos vazios e as verificações que não se aplicam. Confira se imagens, comandos e saídas estão livres de credenciais e dados privados.

## Exemplo curto

**Título sugerido** — `docs: corrige o link para o guia de testes`

### Resumo

O link de testes na seção de desenvolvimento abria uma página inexistente. Corrigi o caminho relativo para que funcione tanto no GitHub quanto na cópia local.

### Validação

Abri o link a partir de `docs/contribuir/desenvolvimento.md` e confirmei que aponta para `docs/contribuir/testes.md`.

## Exemplo de mudança com impacto na atualização

Este recorte usa o [PR dos plugins](https://github.com/pedroluizmossi/agent-vision/pull/102) para mostrar como comunicar uma mudança de comportamento e os limites dos testes. Use os resultados da sua própria execução ao preencher um PR.

**Título sugerido** — `feat(plugins): torna ai-memory e Code Index opcionais no Linux`

### Resumo

O editor de presets mostrava opções de memória e busca mesmo para quem nunca instalou esses serviços. No Linux, cada integração passa a ser ativada pelo catálogo de plugins.

**Quem já usa essas ferramentas no Linux precisa instalar e aprovar o plugin correspondente após atualizar o AV.** A instalação externa, o login e os hooks existentes continuam válidos.

### Mudança de comportamento

| Cenário | Antes | Depois |
| --- | --- | --- |
| Preset novo no Linux | Exibia controles próprios para as duas integrações | Oferece as ferramentas dos plugins habilitados |
| Preset antigo com ai-memory | A opção do preset liberava a integração nativa | A seleção volta a valer após aprovação do pacote oficial |
| Windows | Usava os adaptadores nativos | Mantém esses adaptadores enquanto o sandbox depende do Linux |

### Para quem vai revisar

- **Decisão principal** — O modo automático pode trocar de transporte durante a descoberta. Se uma gravação já foi enviada e a resposta se perdeu, repeti-la pela CLI poderia duplicar a operação.
- **Ponto de atenção** — Confira em `crates/daemon/src/plugins/host.rs` se revogar o acesso após a listagem impede a próxima chamada.
- **Fora do escopo** — O modo CLI do Code Index oferece seis consultas. O painel do projeto ainda depende do servidor HTTP.

### Validação

| Ambiente | Comando ou cenário executado | Resultado observado |
| --- | --- | --- |
| Linux com sandbox obrigatório | Revogar a permissão após listar as ferramentas | A chamada seguinte foi recusada |
| ai-memory local | Consultar o estado da memória pelo servidor | O servidor respondeu à consulta de leitura |
| CLI real do Code Index | Executar a sondagem pelo plugin | O executável respondeu a `--help` |

**Cobertura pendente** — O servidor MCP do Code Index foi simulado. Não houve busca em um índice real nem execução local no Windows.

### Como reproduzir

1. Em um projeto de teste no Linux, habilite o plugin ai-memory e selecione-o em um preset.
2. Abra uma tarefa só leitura e consulte a lista de ferramentas. Deve aparecer `ai-memory__memory_query` uma única vez, sem `ai-memory__memory_write_page`.
3. Desative o plugin e tente a consulta novamente. A tarefa deve perder acesso pela ponte do AV.
