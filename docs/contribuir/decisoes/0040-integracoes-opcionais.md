# 0040. Integrações externas opcionais no catálogo

- **Estado:** substituída pela [0074](0074-integracoes-locais-como-oficiais.md)

O usuário instala e administra ai-memory e Code Index fora do AV. No Linux, a instalação e aprovação dos respectivos plugins controlam a ponte do daemon. Nenhum pacote instala ferramentas ou modifica hooks. O Windows conserva os adaptadores nativos até ter sandbox.

Os plugins executam em Python dentro do sandbox. O método privado `integration/resolve` recebe a configuração efetiva e devolve a ordem dos transportes, as instruções ou o catálogo da CLI. O hospedeiro exige aprovação e compara o resumo SHA-256 da pasta com o pacote embutido antes de oferecer a ponte. Um id igual não basta. O daemon conserva as credenciais, os argumentos permitidos e a resolução do diretório. O plugin não recebe um método de shell nem acesso ao diretório pessoal.

O MCP usa a autorização de plugins da tarefa e repete a verificação na chamada. A seleção automática tenta outro transporte apenas durante a descoberta. Uma chamada pode ter gravado dados mesmo quando a resposta se perdeu. O painel do índice permanece no app e a rota do projeto exige a aprovação e a política do plugin.

Os campos antigos de presets e tarefas continuam legíveis. O daemon interpreta cada acesso anterior como seleção do pacote oficial quando disponível, sem alterar o histórico ou duplicar ferramentas. Novos presets do Linux usam `plugin_tools`.
