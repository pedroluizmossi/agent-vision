# 0117. O reconhecimento de fala é uma capacidade, e o TinyASR é só o padrão

- **Status:** aceita
- **Data:** 2027-01-01

## Contexto

O ditado nasceu preso ao TinyASR, que roda no webview, não manda o áudio a ninguém e conhece quatro idiomas. Quem quer outro modelo, local ou de um serviço,
não tinha por onde. Os serviços também diferem: uns acompanham a fala, outros só aceitam o arquivo pronto.

## Decisão

- **A fala é a capacidade `speech`** ([0071](0071-provedores-por-capacidade.md)). O usuário escolhe o modelo numa preferência, e a tela lista os dos plugins ligados, sem
  conhecer nenhum pelo nome.
- **O TinyASR continua no app, e é o padrão.** Ele precisa de WASM e de um worker, que um plugin não tem. No app, os dois ficam atrás da mesma interface
  (`lib/voice/recognizer.ts`), e o microfone, a prévia e o rascunho não sabem qual está em uso.
- **Só `speech/finish` é obrigatório.** O daemon junta a gravação e a entrega inteira por referência. Quem acompanha a fala declara `streaming` e recebe também os
  pedaços. Um plugin de serviço por arquivo fica com um método só.
- **O áudio não passa pelo plugin quando não precisa.** `http/request` ganhou `form`: o daemon monta o `multipart/form-data` com o arquivo e a credencial.
- **Nenhuma troca silenciosa.** Com o plugin desligado, o ditado falha com o motivo. Cair para outro modelo mudaria para onde vai a voz do usuário.

## Consequências

- Quem escolhe um plugin manda a ele a voz, o vocabulário e os nomes do projeto e da branch. A tela diz isso ao lado da escolha.
- Os idiomas da preferência são os do TinyASR. Um modelo com mais idiomas os alcança no **Automático**.
- Um ditado por plugin vai até 10 minutos, para a gravação caber no limite comum dos serviços (25 MB).

## Alternativas descartadas

- **Um plugin oficial para o TinyASR.** Os oficiais rodam numa thread do daemon: o modelo teria de ser portado para lá, sem ganho para o usuário.
- **Só áudio aos pedaços.** Todo plugin de serviço por arquivo teria de juntar, montar o WAV e passar do limite de 1 MiB por mensagem.
- **Chamar os serviços direto do app.** A chave ficaria no webview, e cada serviço novo pediria uma versão do app.
