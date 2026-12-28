# SPEC-0002 — Anexação à sessão de debug

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Session |
| Criada em | 2026-12-28 |
| Depende de | SPEC-0001 |
| Altera | — |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

Cada alvo do Metro (SPEC-0001) tem uma URL de WebSocket que fala CDP com o Hermes. O Rask precisa se conectar a ela, manter a conexão compartilhada entre as ferramentas e garantir que nada do que ele envia interfira no debugger que o desenvolvedor já tenha aberto (React Native DevTools ou VS Code).

## 2. Objetivo

Cada alvo vira uma **sessão de debug** que conecta sozinha, compartilha um único canal CDP com console, rede, CPU e memória e termina quando o alvo some ou o socket cai. O usuário escolhe a sessão ativa quando há mais de uma. O Rask nunca pausa, retoma, avança nem altera o código do app.

## 3. Fora de escopo

- Controle de execução (pause, resume, step, breakpoints, reload): proibido no Rask.
- Ligar o domínio `Debugger`: `Debugger.enable` faz o Hermes parar em `debugger;`, então fica na lista proibida.
- Conectar a URL digitada à mão.
- Alvos que não aceitam vários debuggers ao mesmo tempo: falham com motivo (SPEC-0001 CA-07).

## 4. Termos novos

| Termo | Nome no código | Definição |
|---|---|---|
| CDP | `CdpChannel` | Chrome DevTools Protocol: JSON sobre WebSocket, com chamadas `{id, method, params}` e eventos `{method, params}`. |
| URL do debugger | `DebuggerUrl` | O `webSocketDebuggerUrl` de um alvo, normalizado e restrito a host local. |

## 5. Modelo de domínio

**Value object `DebuggerUrl`**

- Aceita `ws`, `wss`, `http` e `https`; normaliza para `ws(s)://host[:porta]/caminho?query`, mantendo caminho e query e tirando o fragmento.
- Invariante: o host é `localhost`, `127.0.0.0/8` ou `::1`. Qualquer outro host falha com "host não local".

**Agregado `DebugSession`**

- Campos: `sessionId`, `name` (o `title` do alvo), `state`, `url?`, `failureReason?`, `target` (SPEC-0026).
- Estados:

```mermaid
stateDiagram-v2
    [*] --> Discovered: alvo listado
    Discovered --> Connecting: URL válida
    Discovered --> Failed: URL inválida ou alvo sem vários debuggers
    Connecting --> Connected: WebSocket aberto
    Connecting --> Failed: erro ou timeout de 10 s
    Connected --> Disconnected: alvo some ou socket fecha
    Failed --> Disconnected: alvo some
    Disconnected --> [*]
```

- `Disconnected` é terminal. Uma transição ilegal não muda nada e não emite evento.
- Eventos: `SessionDiscovered`, `SessionConnected(sessionId)`, `SessionConnectionFailed(sessionId, reason)`, `TargetResolved` (SPEC-0026), `SessionDisconnected`.

**Sessão ativa** (estado da aplicação): no máximo uma; a primeira que conecta vira ativa; quando a ativa desconecta, a mais recente ainda conectada assume.

**Retenção:** sessões `Disconnected` continuam listadas, com os dados das ferramentas, até o usuário removê-las ou até passarem de 10 (sai a mais antiga).

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Conectar | Alvo listado (SPEC-0001) | Valida a URL e abre o WebSocket com timeout de 10 s |
| Compartilhar canal | Ferramenta pede o canal da sessão | Recebe o mesmo `CdpChannel`: chamadas com id próprio e assinatura dos eventos |
| Desconectar | Alvo some da lista ou socket fecha | Fecha a conexão, `SessionDisconnected` |
| Selecionar sessão ativa | Usuário | As ferramentas passam a mostrar a sessão escolhida |
| Remover sessão | Usuário, em sessão desconectada | A sessão e os dados dela saem da memória |

## 7. Contratos externos

Porta `MetroGateway` (aplicação), implementada por `MetroClient` na infraestrutura: `list()` e `connect(url)`.

- O WebSocket abre com o header `Origin` igual ao host e à porta da própria URL (`http://localhost:8081`), que o proxy do Metro exige de debuggers.
- Cada chamada CDP recebe um id crescente; a resposta é casada pelo id. Os eventos vão para um broadcast que cada ferramenta assina.
- Antes de enviar qualquer chamada, o canal recusa com `CdpCallError::Forbidden`, sem tocar no socket, estes métodos:

`Debugger.enable`, `Debugger.pause`, `Debugger.resume`, `Debugger.stepInto`, `Debugger.stepOut`, `Debugger.stepOver`, `Debugger.continueToLocation`, `Debugger.restartFrame`, `Debugger.setBreakpoint`, `Debugger.setBreakpointByUrl`, `Debugger.setBreakpointOnFunctionCall`, `Debugger.setInstrumentationBreakpoint`, `Debugger.removeBreakpoint`, `Debugger.setBreakpointsActive`, `Debugger.setPauseOnExceptions`, `Debugger.setSkipAllPauses`, `Debugger.setScriptSource`, `Runtime.terminateExecution`, `Runtime.runIfWaitingForDebugger`, `Page.reload`, `HeapProfiler.takeHeapSnapshot`.

## 8. Interface

- Menu lateral com a lista de sessões: nome, dispositivo, plataforma e versão, e um status pill (`Conectando`, `Conectada`, `Falhou`, `Encerrada`).
- Sessão com falha mostra o motivo e não oferece "tentar de novo": ela volta sozinha quando o app reinicia e a página reaparece.
- Estado vazio: SPEC-0001 seção 8.

## 9. Requisitos não funcionais

- Do alvo listado ao `SessionConnected`: abaixo de 1 s com Metro e app locais.
- Timeout de conexão: 10 s.
- A queda de uma sessão não afeta as outras.
- Nenhuma chamada da lista proibida chega ao socket (verificado no próprio canal).

## 10. Critérios de aceite

- **CA-01** — Dada a URL `ws://192.168.0.10:8081/inspector/debug?device=d&page=1`, então a criação falha com "host não local".
- **CA-02** — Dada `http://localhost:8081/inspector/debug?device=d&page=1#x`, então ela normaliza para `ws://localhost:8081/inspector/debug?device=d&page=1`.
- **CA-03** — Dado um alvo listado, quando o Rask conecta, então o WebSocket abre com um `Origin` local.
- **CA-05** — Dado um alvo cujo WebSocket não completa o upgrade, então após o timeout a sessão vai para `Failed`.
- **CA-08** — Dada uma sessão conectada, quando o Metro fecha o socket, então a sessão vai para `Disconnected`.
- **CA-09** — Dado qualquer método da lista proibida, então o canal recusa com `Forbidden` sem enviar nada.
- **CA-10** — Dado um ciclo completo de sessão (conectar, ler os metadados, desconectar), então nenhum método da lista proibida foi recebido pelo app nem passou pelo canal.
- **CA-11** — Dadas duas sessões conectadas, quando a ativa desconecta, então a outra vira ativa.
- **CA-12** — Dadas 11 sessões desconectadas, então só as 10 mais recentes continuam listadas.

(CA-04, CA-06 e CA-07 ficam sem uso: o CDP do Hermes não expõe modo de build nem isolates.)
