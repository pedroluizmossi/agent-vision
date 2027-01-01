# 0118. O plugin declara os segredos de que precisa, e só ele os lê

- **Status:** aceita
- **Data:** 2027-01-01

## Contexto

Para dar uma chave a um plugin, o usuário criava um segredo no Cofre, digitava o nome duas vezes, abria **Acessos e extensões** e colava um JSON que ligava o nome a
um domínio. Uma versão nova do plugin pedia aprovação e apagava tudo. O plugin, que sabe do que precisa, não tinha como dizer.

## Decisão

- **O manifesto declara** `[[secrets]]` (nome, rótulo, onde conseguir) e `[[http]]` (os sites que o daemon chama por ele e o segredo de cada um). A aprovação mostra os
  dois, e um segredo ou um site novo pede outra aprovação.
- **O usuário preenche na configuração do plugin.** Sem um obrigatório, o plugin não abre, e o cartão já mostra o campo.
- **O valor é só do plugin.** Ele fica no chaveiro em `plugin.<id>.<NOME>`, fora da gramática dos nomes do Cofre: nem outro plugin, nem uma conexão, nem um serviço
  conseguem citá-lo. O manifesto não tem campo que aponte para um segredo do Cofre, uma variável do sistema ou outro plugin.
- **O processo o recebe em `AV_PLUGIN_<NOME>`.** O valor vai pelo ambiente do bubblewrap, e não por `--setenv`, que deixaria a chave na lista de processos.
- **Atualizar não apaga o valor.** Remover o plugin, ou uma versão aprovada que não declara mais o segredo, apaga.
- **O Cofre deixa de pedir o nome de novo.** A conferência não evitava erro nenhum: o nome já vem da linha escolhida, e a troca mostra quem usa o segredo.

## Consequências

- O Cofre e **Acessos e extensões** continuam para a chave que mais de um lugar usa e para restringir por projeto. Um site liberado ali vence o do manifesto.
- Um plugin que só precisa da chave num pedido HTTPS usa `[[http]]` e não precisa ler a variável. Mesmo assim ela chega ao processo: confiar no plugin com a chave é
  o que o usuário faz ao preenchê-la.
- No Windows, sem sandbox, o plugin roda como o usuário e alcança o chaveiro inteiro. A separação ali depende da confiança dada ao ligar.

## Alternativas descartadas

- **Campo secreto no esquema das configurações.** Ele fica no banco, em texto claro, e volta para a tela.
- **Criar o segredo no Cofre por trás.** O nome ficaria ao alcance de qualquer política, e um plugin poderia pedir o do outro.
- **Só `initialize.credentials`.** Serve ao SDK, mas uma biblioteca pronta lê a chave de uma variável.
