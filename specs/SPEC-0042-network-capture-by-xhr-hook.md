# SPEC-0042 — Capturar a rede pelo XMLHttpRequest quando o app não tem o domínio Network

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Network |
| Criada em | 2026-12-28 |
| Depende de | SPEC-0004, SPEC-0041 |
| Altera | SPEC-0004 (seção 3, primeiro item; seção 6, casos "Ligar a captura" e "Ver detalhes"; seção 7, linha `Network.enable`; seção 8, estado "Indisponível"; CA-10) |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Para mudar comportamento, crie uma spec nova. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

A SPEC-0004 captura a rede pelo domínio `Network` do CDP. Abaixo do React Native 0.83, `Network.enable` responde com erro: no 0.79.6 o domínio existe, mas só com a flag `fuseboxNetworkInspectionEnabled`, desligada por padrão, e ligá-la exige mudar o app. Desde a SPEC-0041 o Rask conecta a esses apps, mas a ferramenta de network continua indisponível neles.

No React Native 0.79.6 (conferido em `node_modules/react-native` de um app real):

- `fetch` é o polyfill `whatwg-fetch`, montado sobre `XMLHttpRequest` (`Libraries/Network/fetch.js`). Ele pede a resposta como `blob`.
- O axios usa o adaptador de `XMLHttpRequest`.
- `XMLHttpRequest.prototype` tem `open`, `setRequestHeader`, `send` e `getAllResponseHeaders`. É o mesmo ponto que o inspetor de rede do próprio React Native (`src/private/inspector/XHRInterceptor.js`) intercepta.
- `Runtime.addBinding` existe (`jsinspector-modern/RuntimeAgent.cpp`). Ele cria no escopo global uma função que recebe um texto e o entrega como `Runtime.bindingCalled` à sessão que pediu a binding. A inscrição fica no estado da sessão e sobrevive ao reload do JavaScript. Sem sessão inscrita, chamar a função não faz nada.
- `Runtime.evaluate` já é usado pelo console (SPEC-0003).

Esta spec usa esses dois métodos para instalar no app um **gancho de XMLHttpRequest**: um script que observa as requisições e as relata ao Rask, sem mudar o que elas fazem. A decisão de instalar código no runtime do app está no [ADR-0016](../docs/adr/0016-gancho-de-xmlhttprequest.md).

## 2. Objetivo

Num app sem o domínio `Network`, a ferramenta de network passa a funcionar para tudo o que passa pelo `XMLHttpRequest`: `fetch`, axios e qualquer outra biblioteca montada sobre ele. Tabela, filtros, detalhes, HAR e cURL funcionam como na SPEC-0004 e nas que a alteram. Uma nota acima da tabela diz de onde vêm os dados e o que fica de fora. O gancho só trabalha enquanto o Rask está conectado; poucos segundos depois de o Rask sair, ele só repassa as chamadas.

## 3. Fora de escopo

- Imagens (`<Image>`), WebSocket e requisições de código nativo: não passam pelo `XMLHttpRequest`.
- Requisições feitas antes de o gancho ser instalado, inclusive as do começo de um reload, antes da reinstalação.
- Corpo de requisição em `Blob` ou `ArrayBuffer` e corpo de resposta com `responseType` `arraybuffer`: a transação aparece sem esse corpo.
- Remover o gancho do app. Depois que o prazo vence, ele só repassa as chamadas até o próximo reload do JavaScript.
- Apps em que `Network.enable` funciona: continuam só com o domínio `Network` (SPEC-0004), sem gancho.
- Ligar a flag `fuseboxNetworkInspectionEnabled` ou mudar qualquer coisa no código ou no build do app.

## 4. Termos novos

| Termo | Nome no código | Definição |
|---|---|---|
| Gancho de XMLHttpRequest | `XhrHook` | Script que o Rask instala no runtime do app por `Runtime.evaluate`. Ele observa as chamadas de `XMLHttpRequest` e as relata pela binding `__raskNetwork`, sem mudar o que elas fazem. |
| Origem da captura | `CaptureSource` | De onde vêm as transações de uma sessão: o domínio `Network` do CDP (`Cdp`) ou o gancho de XMLHttpRequest (`XhrHook`). |
| Prazo do gancho | `lease` | Instante, no relógio do app, até o qual o gancho captura. O Rask o renova enquanto está conectado; vencido, o gancho só repassa as chamadas. |

## 5. Modelo de domínio

**Agregado `NetworkCapture`**: sem mudança. As transações do gancho entram pelas mesmas operações das do domínio `Network`, com os mesmos limites (2 000 transações, corpos de até 1 MiB) e a mesma invariante de não duplicar.

**Value object `CaptureSource`**: `Cdp` ou `XhrHook`.

- É decidida uma vez por sessão, na conexão, e não muda até a sessão acabar. Um reload do JavaScript reinstala o gancho, mas não muda a origem.
- `Cdp` quando `Network.enable` responde com sucesso. `XhrHook` quando ele responde com erro de protocolo e a instalação do gancho dá certo. Sem nenhuma das duas, a ferramenta fica indisponível, como na SPEC-0004.

**Value object `HttpBody`**: sem mudança. Um corpo que o gancho cortou em 1 MiB chega com o tamanho do corpo inteiro e fica `truncated`, com esse `full_length`.

Eventos: nenhum novo.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Ligar a captura | `SessionConnected` | Assina os eventos e chama `Network.enable`. Sucesso: origem `Cdp`. Erro de protocolo: instala o gancho; deu certo, origem `XhrHook`; senão, indisponível. Sem nova tentativa na sessão |
| Registrar relato do gancho | `Runtime.bindingCalled` com `name` `__raskNetwork` | Converte o relato no evento `Network.*` equivalente e o aplica como na SPEC-0004 |
| Renovar o prazo | Timer de 2 s enquanto a sessão está conectada e a origem é `XhrHook`, com a gravação ligada ou pausada | `Runtime.evaluate` que leva o prazo a agora + 6 s no relógio do app |
| Reinstalar após reload | `Runtime.executionContextCreated` com origem `XhrHook` | Repete `Runtime.addBinding` e a avaliação do script; as transações já capturadas ficam |
| Ver detalhes | Usuário seleciona uma transação com origem `XhrHook` | Mostra os corpos que vieram nos relatos, sem chamada ao app |

Pausar e Limpar funcionam como na SPEC-0004.

## 7. Contratos externos

### Instalação

Depois do erro de protocolo de `Network.enable`, em ordem, parando no primeiro erro:

| Chamada | Uso |
|---|---|
| `Runtime.enable` | Garante os eventos `Runtime.executionContextCreated`. Pode já ter sido chamado pelo console (SPEC-0003) |
| `Runtime.addBinding` `{name: "__raskNetwork"}` | Cria a função global que entrega os relatos |
| `Runtime.evaluate` `{expression: <script do gancho>, returnByValue: true}` | Instala o gancho e leva o prazo a agora + 6 s. Resultado `"installed"` ou `"renewed"` (já instalado por uma sessão anterior): origem `XhrHook`. `"no-xhr"`, exceção (`exceptionDetails`) ou erro de protocolo: indisponível |

Renovação: `Runtime.evaluate` `{expression: "globalThis.__raskNetworkHook && globalThis.__raskNetworkHook.renew(6000)", returnByValue: true}`, com tempo limite de 1 s. Falha ou tempo esgotado são ignorados; a próxima renovação sai no horário.

O Rask não chama `Runtime.removeBinding` ao desconectar, pelo mesmo motivo de não chamar `Network.disable` (SPEC-0004 seção 7).

### O script do gancho

- **Uma instância por runtime**, em `globalThis.__raskNetworkHook`. Avaliar o script com o gancho já instalado só renova o prazo e devolve `"renewed"`: nunca envolve os métodos duas vezes. Sem `XMLHttpRequest` global, não instala nada e devolve `"no-xhr"`.
- **Envolve** `open`, `setRequestHeader` e `send` de `XMLHttpRequest.prototype`, guardando o que estava lá na instalação, inclusive envoltórios de outras ferramentas. Cada envoltório chama o original com os mesmos argumentos, o mesmo `this` e devolve o mesmo resultado. Se o original lança, a exceção chega ao app sem mudança e nada é relatado.
- **Só captura dentro do prazo** (`Date.now()` menor que o prazo). Fora dele, o envoltório só compara o relógio e repassa.
- **Nunca afeta o app**: todo trabalho do gancho fica em `try/catch` e um erro dele só descarta o relato. Ele não escreve no console, não troca `onreadystatechange` nem `onload` (usa `addEventListener`) e não lê `responseText` quando o `responseType` não permite.
- **Relatos**: `__raskNetwork(JSON.stringify({method, params}))`, com os mesmos campos que a SPEC-0004 seção 7 lê. O `requestId` é `rask-<n>`, crescente por runtime. Os tempos são `Date.now() / 1000` em `timestamp` e, no primeiro relato, também em `wallTime`.

| `method` | Quando | `params` |
|---|---|---|
| `Network.requestWillBeSent` | `send` | `requestId`, `wallTime`, `timestamp`, `request` com `url` (a de `open`), `method`, `headers` (os de `setRequestHeader`) e `postData` |
| `Network.responseReceived` | `readyState` 2 | `requestId`, `timestamp`, `response` com `status` e `headers` (de `getAllResponseHeaders()`) |
| `Network.loadingFinished` | evento `load` | `requestId`, `timestamp`, `body`, `base64Encoded` e `bodySize` |
| `Network.loadingFailed` | evento `error`, `abort` ou `timeout` | `requestId`, `timestamp`; `canceled: true` no `abort`; `errorText` "Tempo esgotado." no `timeout` e vazio no `error` |

- **`postData`**: texto, até 1 MiB. `FormData`: uma linha por parte, `nome=valor` para texto e `nome=<arquivo: nome, tipo>` para arquivo. `Blob` e `ArrayBuffer`: ausente.
- **Corpo da resposta**, pelo `responseType`:
  - `""` ou `"text"`: `responseText`.
  - `"json"`: `JSON.stringify(response)`.
  - `"blob"` (o `fetch`): lido com `FileReader` a partir de `blob.slice(0, 1 MiB)`. `readAsText` quando o `Content-Type` é JSON, `text/*`, XML, JavaScript ou `x-www-form-urlencoded`; senão `readAsDataURL`, sem o prefixo, com `base64Encoded: true`. O `loadingFinished` sai depois da leitura.
  - `"arraybuffer"`: sem `body`.
  - Texto maior que 1 MiB é cortado em 1 MiB. `bodySize` é sempre o tamanho em bytes do corpo inteiro (`blob.size`; para texto, o comprimento em UTF-8).

### Conversão no Rask

A camada de infraestrutura lê `Runtime.bindingCalled` com `name` `__raskNetwork`, faz o parse do `payload` e entrega `{method, params}` ao mesmo acumulador dos eventos `Network.*`. Payload que não é JSON, `method` fora da tabela acima ou sem `requestId`: descartado. Bindings com outro nome: ignoradas. O corpo de `loadingFinished` vira o `responseBody` da transação, `truncated` quando `bodySize` passa do tamanho recebido.

Com origem `XhrHook`, "Ver detalhes" não chama `Network.getResponseBody` nem `Network.getRequestPostData`.

## 8. Interface

- Origem `XhrHook`, com transações: logo acima da tabela, na linha do resumo (SPEC-0028), depois dele, em texto secundário: "Capturado pelo XMLHttpRequest: fetch e axios aparecem; imagens e requisições nativas, não."
- Origem `XhrHook`, gravando e sem transações: o título de sempre, "Aguardando requisições HTTP do app.", com a mesma nota como explicação.
- Origem `Cdp`: sem mudança.
- Indisponível (sem `Network` e sem gancho): "Network indisponível para este app", com a explicação "Este app não expõe o domínio Network do CDP (React Native 0.83 ou mais novo) e não aceitou o gancho de XMLHttpRequest."
- Verificando (entre a conexão e o fim da instalação): como hoje.

## 9. Requisitos não funcionais

- Do fim da requisição no app até a linha na tabela: até 1,5 s, como na SPEC-0004.
- Depois que a sessão do Rask termina, o gancho para de capturar em até 6 s. Daí em diante, o custo por chamada de `XMLHttpRequest` é uma comparação de relógio.
- Um relato carrega no máximo 1 MiB de corpo (cerca de 1,4 MiB em base64).
- O intervalo de renovação (2 s), a validade (6 s) e o tempo limite da renovação (1 s) são injetáveis nos testes.
- O comportamento do script dentro do app (repassar sem mudança, não instalar duas vezes, parar quando o prazo vence, ler `blob` sem consumir o corpo) é conferido manualmente contra um app React Native 0.79.6 com axios e `fetch`, antes da release ([convenções](../docs/process/conventions.md)).

## 10. Critérios de aceite

- **CA-01** — Dado um app que responde `Network.enable` com erro de protocolo e aceita `Runtime.addBinding` e `Runtime.evaluate`, quando a sessão conecta, então o Rask chama `Runtime.addBinding` com `name` `__raskNetwork`, avalia o script do gancho e a ferramenta fica disponível com origem `XhrHook`.
- **CA-02** — Dado um app que responde `Network.enable` com sucesso, quando a sessão conecta, então a origem é `Cdp` e nem `Runtime.addBinding` nem o script do gancho são enviados.
- **CA-03** — Dado um app que responde `Network.enable` com erro de protocolo, quando `Runtime.addBinding` ou `Runtime.evaluate` responde com erro, ou a avaliação devolve `"no-xhr"` ou `exceptionDetails`, então a ferramenta fica indisponível e nenhuma nova tentativa é feita na sessão.
- **CA-04** — Dada a origem `XhrHook`, quando chegam `Runtime.bindingCalled` `__raskNetwork` com `requestWillBeSent` de um `GET`, `responseReceived` com status 200 e `loadingFinished`, então existe uma única transação, `completed`, com `statusCode = 200`, o método, a URL e os cabeçalhos dos relatos.
- **CA-05** — Dada a origem `XhrHook`, quando chega `loadingFailed` com `canceled: true`, então a transação fica `failed` com "Cancelada."; com `errorText` "Tempo esgotado.", fica `failed` com esse texto.
- **CA-06** — Dada a origem `XhrHook` e uma transação concluída com corpo JSON, quando o usuário a abre, então o corpo aparece formatado e nenhuma chamada `Network.getResponseBody` ou `Network.getRequestPostData` chega ao app.
- **CA-07** — Dado um `loadingFinished` com 1 MiB de corpo e `bodySize` de 3 MiB, então o corpo guardado tem 1 MiB, está marcado como truncado e o tamanho total é 3 MiB.
- **CA-08** — Dado um `Runtime.bindingCalled` com outro `name`, ou com `payload` que não é JSON, com `method` fora da tabela da seção 7 ou sem `requestId`, então a gravação não muda.
- **CA-09** — Dada a origem `XhrHook`, então a renovação do prazo é enviada a cada intervalo, com a gravação ligada e também pausada; depois que a sessão desconecta, nenhuma renovação é enviada.
- **CA-10** — Dada a origem `XhrHook` com transações capturadas, quando chega `Runtime.executionContextCreated`, então o Rask chama de novo `Runtime.addBinding` e avalia o script, e as transações continuam na tabela.
- **CA-11** — Dado um ciclo completo com origem `XhrHook` (conectar, capturar, abrir o detalhe, renovar, desconectar), então nenhum método da lista proibida da SPEC-0002 chegou ao app nem passou pelo canal.
- **CA-12** — Dada a origem `XhrHook`, então a nota da seção 8 aparece na linha do resumo e no estado vazio; dada a origem `Cdp`, ela não aparece.
- **CA-13** — Dado um app sem `Network` e sem gancho, então a ferramenta mostra "Network indisponível para este app" com a explicação da seção 8. (Altera a SPEC-0004 CA-10, que passa a valer só quando o gancho também falha.)
