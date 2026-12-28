# SPEC-0004 — Inspetor de network

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Network |
| Criada em | 2026-12-28 |
| Depende de | SPEC-0002 |
| Altera | — |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

Inspecionar requisições HTTP de um app React Native hoje exige um interceptor no código, uma biblioteca no app ou um proxy com certificado. Desde o React Native 0.83, o Hermes expõe o domínio `Network` do CDP, que relata `fetch`, `XMLHttpRequest` e carregamento de imagens sem nenhuma mudança no app.

## 2. Objetivo

Com a gravação ligada, o Rask lista em tempo real as transações HTTP da sessão ativa, com método, URL, status, duração e tamanho, e mostra para cada uma cabeçalhos, corpos e a linha do tempo das fases.

## 3. Fora de escopo

- Apps abaixo do React Native 0.83 ou sem o domínio `Network`: a ferramenta fica indisponível e explica o porquê.
- Requisições feitas por código nativo (módulos que não passam pelo JavaScript).
- WebSocket, gRPC e sockets crus.
- Editar, repetir ou bloquear requisições.
- Guardar cada salto de um redirecionamento: a transação passa para a URL nova e o salto não é guardado.

## 4. Termos novos

Nenhum. Usa: Transação HTTP, Gravação de network.

## 5. Modelo de domínio

**Entidade `HttpTransaction`**

- Campos: `id` (o `requestId` do CDP), `method`, `uri`, `startTime: Micros`, `endTime?: Micros`, `status` ∈ {`pending`, `completed`, `failed`}, `statusCode?`, `requestHeaders`, `responseHeaders?`, `requestBody?: bytes`, `responseBody?: bytes`, `error?`, `events: List<(name, Micros)>`.
- Derivados: `duration = endTime - startTime`; `responseSize = responseBody.length` ou `content-length`.
- Invariantes: `endTime >= startTime`; `completed` exige `statusCode`; `failed` exige `error`.

**Agregado `NetworkCapture`** (um por sessão)

- Campos: `recording: bool`, `transactions` (ordenadas por `startTime`), `lastUpdate`.
- Limites: até **2 000** transações (descarta as mais antigas); corpos guardados até **1 MiB** cada, acima disso truncados com a marca `truncated`.
- Invariante: atualizações de uma transação existente substituem campos, nunca criam duplicata.
- Eventos: `NetworkRecordingStarted`, `NetworkRecordingPaused`, `HttpTransactionUpserted`, `NetworkCaptureCleared`.

**Classificação de corpo** (domain service `BodyClassifier`): pelo `content-type`, decide entre `json` (exibido formatado), `text`, `image` e `binary`.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Ligar a captura | `SessionConnected` | Assina os eventos e chama `Network.enable` |
| Registrar evento | Evento `Network.*` | Cria ou atualiza a transação no buffer da sessão |
| Atualizar a tabela | Timer de 1 s enquanto gravando | Lê o que mudou no buffer desde `lastUpdate` |
| Ver detalhes | Usuário seleciona uma transação | Busca o corpo da resposta e, se faltar, o da requisição |
| Pausar gravação | Usuário | Para o timer; os eventos continuam no buffer e aparecem ao retomar |
| Limpar | Usuário | Limpa a tabela e o buffer da sessão |

## 7. Contratos externos

Antes de `Network.enable`, a ferramenta assina os eventos do canal (SPEC-0002), para não perder a primeira requisição.

| Evento ou chamada | Uso |
|---|---|
| `Network.enable` | Liga os eventos. Erro de protocolo: ferramenta indisponível, sem nova tentativa na sessão |
| `Network.requestWillBeSent` | Cria a transação: `request.url`, `request.method`, `request.headers`, `request.postData`; início por `wallTime`; marca "Request sent". Repetido para o mesmo `requestId` (redirecionamento), só troca a URL |
| `Network.responseReceived` | `response.status`, `response.headers`, `content-length`; marca "Response received" |
| `Network.loadingFinished` | Fim; `completed`; marca "Finished" |
| `Network.loadingFailed` | Fim; `failed` com `errorText`, "Cancelada." se `canceled`, "Falhou." se vier vazio; marca "Failed" |
| `Network.getResponseBody` `{requestId}` | Corpo da resposta (`body`, `base64Encoded`). Erro de protocolo: só cabeçalhos |
| `Network.getRequestPostData` `{requestId}` | Corpo da requisição quando não veio no evento |

Os instantes dos eventos seguintes ao primeiro vêm do `timestamp` monotônico do CDP somado ao início da transação.

Ao desconectar, o Rask não chama `Network.disable`: outro debugger pode estar usando o domínio.

## 8. Interface

- Tabela: método, URL (host e caminho), status (cor por faixa 2xx, 3xx, 4xx, 5xx e falha), duração, tamanho e horário.
- Filtros: texto na URL, método e faixa de status.
- Painel de detalhe com abas: General, Request headers, Request body, Response headers, Response body e Timing (SPEC-0037).
- Botão de gravação (ligado ou pausado) e "Limpar".
- Estado vazio gravando: "Aguardando requisições HTTP do app."
- Indisponível: "Network indisponível para este app", com a explicação de que exige React Native 0.83 ou mais novo.

## 9. Requisitos não funcionais

- Do fim da requisição no app até a linha na tabela: até 1,5 s.
- O buffer por sessão tem o mesmo limite de 2 000 transações.
- Tabela com 2 000 linhas rola a 60 fps.

## 10. Critérios de aceite

- **CA-01** — Dada uma sessão conectada, então `Network.enable` é chamado uma vez e a ferramenta fica disponível.
- **CA-02** — Dada uma requisição `GET` vista primeiro como `pending` e depois respondida com 200, então existe uma única linha, `completed`, com `statusCode = 200` e o método certo.
- **CA-03** — Dada uma transação concluída, quando o usuário a abre, então `Network.getResponseBody` é chamado com o `requestId` e o corpo JSON aparece formatado.
- **CA-04** — Dada uma requisição que falha com `errorText` ou é cancelada, então a transação fica `failed` com esse erro ou com "Cancelada.".
- **CA-05** — Dado só `requestWillBeSent` e `responseReceived`, então a transação continua `pending` até `loadingFinished`.
- **CA-06** — Dado um corpo de 3 MiB, então é guardado 1 MiB e marcado como truncado.
- **CA-07** — Dadas 2 001 transações, então restam 2 000 e a mais antiga foi descartada.
- **CA-08** — Dado "Pausar", então a tabela não mostra requisições novas até retomar, e as feitas durante a pausa aparecem depois.
- **CA-10** — Dado um app que responde `Network.enable` com erro de protocolo, então a ferramenta mostra "Network indisponível para este app".

(CA-09 e CA-11 ficam sem uso: não há isolates nem polling no app.)
