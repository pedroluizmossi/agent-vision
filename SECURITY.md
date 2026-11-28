# Segurança

O daemon do agent-vision executa processos com acesso ao disco (as CLIs dos agents, terminais, serviços e
plugins). Uma falha nele pode dar a outro processo, a uma página web ou a um plugin o poder de rodar comandos
na máquina de quem usa. O modelo de ameaças está em [docs/conceitos/seguranca.md](docs/conceitos/seguranca.md).

## Como relatar uma vulnerabilidade

**Não abra issue pública.** Use o relato privado do GitHub: aba **Security** → **Report a vulnerability**
(<https://github.com/pedroluizmossi/agent-vision/security/advisories/new>).

Ajuda incluir:

- versão (`av --version` ou a do app) e sistema operacional;
- o que um atacante consegue fazer e de onde ele parte (outro usuário da máquina, uma página aberta no
  navegador, um plugin, um repositório aberto como projeto, a saída de um agent...);
- passos para reproduzir.

A resposta inicial vem em até 7 dias. A correção sai numa versão nova, com crédito a quem relatou, se quiser.

## Versões atendidas

Só a última versão publicada em [Releases](https://github.com/pedroluizmossi/agent-vision/releases) recebe
correções de segurança.

## O que está no escopo

- Burlar as checagens do daemon (`Host`, `Origin`, token mestre, tokens com escopo, token por tarefa no MCP).
- Plugin que sai do sandbox, alcança rota fora dos escopos aprovados ou passa da autonomia aprovada.
- Conteúdo não confiável (projeto, work item, servidor MCP, resposta de plugin) que leva o daemon ou o app a
  executar algo, ler fora do permitido ou gravar nas pastas das CLIs.
- Vazamento de token ou de credencial das CLIs.

Fica de fora o que um agent faz com a autonomia que o usuário deu a ele: com autonomia de escrita, o agent roda
como o usuário.
