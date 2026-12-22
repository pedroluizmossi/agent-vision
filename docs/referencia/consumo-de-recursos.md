# Consumo de memória e CPU

Como o daemon mede a memória e a CPU dele e dos serviços em `GET /api/usage`, e quando o app pede
essa medição. A implementação fica em `crates/daemon/src/usage.rs`.

## A rota

`GET /api/usage` mede na hora o daemon e os serviços com processo:

```json
{
  "daemon": { "rss_bytes": 131072000, "cpu_percent": 0.4 },
  "services": {
    "5b0c…": { "rss_bytes": 912261120, "cpu_percent": 37.2, "processes": 3 }
  },
  "sampled_at": "2026-11-27T12:00:00.123Z"
}
```

- `rss_bytes` é a memória residente. Num serviço, é a soma de **todos os processos do grupo** (o PID
  do serviço é também o grupo, então a JVM filha do Maven entra), e `processes` conta quantos são.
  `services` só traz os serviços com processo, pelo id.
- `cpu_percent` é a porcentagem de **um núcleo** (100 = um núcleo inteiro; passa de 100 com vários),
  pela diferença de tempo de CPU entre esta medição e a anterior dividida pelo tempo de relógio entre
  elas. Vem `null`:
  - na primeira medição;
  - num serviço que acabou de subir ou reiniciar;
  - em medições coladas demais (menos de 100 ms).
- A diferença é contada por processo: um filho que saiu entre duas medições não entra (a CPU nunca
  fica negativa) e um que nasceu entra com todo o tempo dele.

## Quando o daemon mede

- Não há amostragem em segundo plano: o daemon só mede quando alguém pede, e o resultado vale por
  2 s para os pedidos seguintes (refeito antes disso se um serviço subiu ou parou). Ninguém pedindo,
  nada é gasto.
- A amostra anterior fica guardada por PID, para a conta da CPU.
- No Linux, lê `/proc/<pid>/stat`. No Windows, mede a memória residente e os tempos de CPU do usuário
  e do sistema pelas APIs nativas. Para cada serviço, soma o processo principal e os descendentes vivos
  cuja relação de parentesco pôde confirmar. Um processo inacessível fica fora da amostra.
- O consumo fica fora de `/api/services` e do aviso `services_changed`: o estado de um serviço muda
  pouco e o consumo, o tempo todo.

## Quando o app pede

O app pede a rota a cada 5 s só enquanto mostra o consumo, e para com a aba do navegador em segundo
plano. Mostram o consumo:

- a janela **Serviços** aberta;
- o mural ao vivo com serviços rodando;
- a aba **Sistema** das **Configurações** (memória e CPU do daemon).

**Configurações → Serviços → Mostrar o consumo dos serviços** (ligado por padrão) desliga a memória e
a CPU na janela Serviços e no mural, e o app deixa de pedir por elas; a aba Sistema continua mostrando
a do daemon.

Ver também: [Serviços](../guias/servicos.md) e a [aba Sistema](configuracoes-do-app.md#sistema).
