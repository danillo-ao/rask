# SPEC-0001 — Descoberta do app pelo Metro

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Session |
| Criada em | 2026-12-28 |
| Depende de | — |
| Altera | — |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

Um app React Native em desenvolvimento é servido pelo Metro, que expõe na máquina do desenvolvedor um proxy de inspeção: `GET /json/list` lista as páginas depuráveis (uma por app em execução com Hermes) e cada uma tem uma URL de WebSocket que fala o Chrome DevTools Protocol (CDP). O Rask precisa encontrar esses apps sozinho, sem extensão de IDE e sem mudança no app, e acompanhar quando eles aparecem e somem.

## 2. Objetivo

Com o Metro rodando em `localhost:8081`, cada app que ele lista aparece no Rask como uma sessão e se conecta sozinho, sem nenhuma ação do usuário. Quando o app fecha (a página sai da lista), a sessão termina. Quando o Metro não responde, o Rask avisa na barra de status e não mexe nas sessões que já existem.

## 3. Fora de escopo

- Metro em outra porta ou em outra máquina: a porta é fixa em 8081 nesta spec.
- Iniciar o Metro ou o app pelo Rask.
- Apps sem Hermes (JSC) ou de arquitetura antiga: o Metro não os lista como páginas CDP.
- Reconectar a mesma sessão: uma página que volta abre uma sessão nova (CA-06).

## 4. Termos novos

| Termo | Nome no código | Definição |
|---|---|---|
| Metro | `MetroClient` | Servidor de desenvolvimento do React Native; o Rask só usa o proxy de inspeção dele. |
| Alvo do Metro | `MetroTarget` | Uma página de `/json/list` com URL de debugger: um app JavaScript depurável. |
| Estado do Metro | `MetroStatus` | `Unknown` antes da primeira leitura, `Reachable` quando a lista respondeu, `Unreachable` quando não. |

## 5. Modelo de domínio

**Value object `MetroTarget`**: `id`, `title`, `appId?`, `deviceName?`, `debuggerUrl`, `multipleDebuggers`.

- Vem de cada página de `/json/list` que tem `webSocketDebuggerUrl`; as demais são ignoradas.
- `appId` vem de `appId` e, na falta dele, de `description`.
- `multipleDebuggers` vem de `reactNative.capabilities.supportsMultipleDebuggers`; ausente vale `false`.

**Sessões por página**: o id da sessão é `{id da página}#{n}`, com `n` crescente a cada sessão aberta. Enquanto a página está listada, existe no máximo uma sessão viva (não `Disconnected`) para ela, mesmo que tenha falhado: uma sessão em `Failed` não é retentada.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Ler a lista | Timer, a cada 1 s | `GET /json/list`; atualiza `MetroStatus` |
| Abrir sessão | Página listada sem sessão viva | Cria `DebugSession` (SPEC-0002) e conecta |
| Encerrar sessão | Página viva sai da lista | `SessionDisconnected` |
| Ignorar falha da lista | Lista não responde ou não é JSON | `MetroStatus = Unreachable`; sessões intactas |

## 7. Contratos externos

- `GET http://localhost:8081/json/list`, HTTP/1.0, `Accept: application/json`, timeout de 2 s, resposta de até 1 MiB.
- Campos lidos de cada página: `id`, `title`, `description`, `appId`, `deviceName`, `webSocketDebuggerUrl`, `reactNative.capabilities.supportsMultipleDebuggers`.

## 8. Interface

- Barra de status, com um ponto na cor do estado: "Procurando o Metro em localhost:8081" antes da primeira leitura, "Metro em localhost:8081" quando a lista respondeu e "Metro não encontrado em localhost:8081" quando não.
- Estado vazio, sem nenhuma sessão: título "Nenhum app React Native em execução" e o texto "Nenhum app em execução. Inicie o Metro (npx react-native start ou npx expo start) e abra o app em debug."

## 9. Requisitos não funcionais

- Um app que entra na lista vira sessão em até 1 s mais o tempo de conexão.
- A leitura da lista nunca bloqueia a interface.
- Só fala com `localhost`; nenhum dado sai da máquina.

## 10. Critérios de aceite

- **CA-01** — Dada uma página listada com suporte a vários debuggers, quando a lista é lida, então a sessão conecta e vira a ativa.
- **CA-02** — Dada uma resposta com três páginas, uma completa, uma sem `appId` e sem a capability e uma sem URL de debugger, então viram dois alvos, o segundo com o `appId` tirado de `description` e `multipleDebuggers = false`, e a terceira é ignorada.
- **CA-03** — Dada uma sessão conectada, quando a lista para de responder, então `MetroStatus` vira `Unreachable` e a sessão continua conectada.
- **CA-04** — Dada uma sessão conectada, quando a página sai da lista, então a sessão vai para `Disconnected`.
- **CA-05** — Dado cada `MetroStatus`, então a barra de status mostra o texto da seção 8.
- **CA-06** — Dada uma página que saiu e voltou à lista, então abre-se uma sessão nova, com outro id, e a antiga continua `Disconnected`.
- **CA-07** — Dada uma página sem `supportsMultipleDebuggers`, então a sessão vai para `Failed` com o motivo de versão e nenhum WebSocket é aberto.
