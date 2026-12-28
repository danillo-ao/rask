# SPEC-0005 — CPU profiler

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | CPU Profiler |
| Criada em | 2026-12-28 |
| Depende de | SPEC-0002 |
| Altera | — |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

Para achar JavaScript lento, o desenvolvedor precisa gravar um intervalo de execução e ver onde o tempo foi gasto. O Hermes tem um profiler por amostragem exposto pelo domínio `Profiler` do CDP; falta gravá-lo num intervalo controlado e apresentá-lo de forma navegável.

## 2. Objetivo

O usuário inicia e para uma gravação de CPU na sessão ativa. O Rask mostra o perfil do JavaScript como árvore de chamadas (top-down), bottom-up e flame chart, com tempo próprio e tempo total por função.

## 3. Fora de escopo

- Código nativo (Java, Kotlin, Objective-C, C++) e a thread de UI do app.
- Exportar ou importar perfis.
- Comparar duas gravações.
- Separar o código do app do de `node_modules`: ambos vêm da mesma URL de bundle e exigiriam os source maps do Metro.
- Abrir a função no editor: não há canal com o IDE.

## 4. Termos novos

Nenhum. Usa: Amostra de CPU, Período de amostragem, Gravação de CPU, Perfil de CPU, Árvore de chamadas, Bottom-up, Tempo próprio, Tempo total.

## 5. Modelo de domínio

**Value object `SamplingPeriod`**: `low = 1000 µs`, `medium = 250 µs` (padrão), `high = 50 µs`.

**Agregado `CpuRecording`** (um por sessão)

- Estados: `idle` → `recording` → `processing` → `ready` (ou `failed`). De `ready` ou `failed` volta a `recording` ao iniciar outra gravação.
- Campos: `period`, `startedAt: Micros?`, `stoppedAt: Micros?`, `profile?: CpuProfile`, `failure?`.
- Invariantes: só uma gravação por sessão por vez; `stoppedAt > startedAt` (relógio em µs); o período só muda em `idle`, `ready` ou `failed`.
- Eventos: `CpuRecordingStarted`, `CpuRecordingStopped`, `CpuProfileReady`, `CpuRecordingFailed`.

**Value object `CpuProfile`**

- `functions: List<ProfileFunction>` (nome, `resolvedUrl`, `SourceLocation?`), uma por `callFrame` distinto (nome, URL, linha e coluna). Função sem nome vira `(anonymous)`.
- `samples: List<CpuSample>` (`timestamp`, `stack: List<int>` com índices em `functions`, **posição 0 = frame do topo**). O nó `(root)` não entra nos stacks.
- `samplePeriod`: a média dos `timeDeltas` positivos; sem nenhum, o período pedido.
- `timeOrigin = startTime`, `timeExtent = endTime - startTime`.

**Domain service `CallTreeBuilder`** (puro, sem I/O)

- `topDown(profile) → CallTree`: raiz sintética; cada amostra percorre o stack da base para o topo, criando ou incrementando nós por caminho.
- `bottomUp(profile) → BottomUpTree`: raízes são as funções no topo de cada amostra; filhos são os chamadores.
- `nó.totalTime = amostras que passam pelo nó × samplePeriod`; `nó.selfTime = amostras em que o nó é o topo × samplePeriod`.
- Recursão: no bottom-up, o tempo total de uma função conta cada amostra no máximo uma vez.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Iniciar gravação | Usuário | Liga o profiler, aplica o período, começa a amostrar, marca `startedAt` |
| Parar gravação | Usuário ou limite de 5 min | Para, recebe o perfil, marca `stoppedAt` e monta as árvores |
| Trocar visão | Usuário | Top-down, bottom-up ou flame chart do mesmo perfil |
| Buscar função | Usuário | Destaca nós cujo nome contém o texto |
| Abortar por desconexão | `SessionDisconnected` durante a gravação | `CpuRecordingFailed` com "sessão desconectada" |

## 7. Contratos externos

1. Iniciar, nesta ordem: `Profiler.enable`; `Profiler.setSamplingInterval {interval: <µs>}` (erro de protocolo é ignorado: o motor amostra no próprio ritmo); `Profiler.start`.
2. Parar: `Profiler.stop` → `profile` com `nodes` (`id`, `callFrame {functionName, url, lineNumber, columnNumber}`, `children`), `samples`, `timeDeltas`, `startTime` e `endTime`.
3. Linha e coluna do CDP começam em 0; a `SourceLocation` soma 1.
4. A resposta de `Profiler.stop` pode passar de 16 MiB; o canal aceita mensagens até o limite dele (SPEC-0002) e a montagem roda fora da thread de UI.

## 8. Interface

- Botões Gravar e Parar, seletor de período e cronômetro durante a gravação.
- Antes da primeira gravação: "Grave um intervalo para ver onde o tempo foi gasto."
- Estado `processing`: "Montando perfil…". Estado `failed`: "A gravação falhou" com o motivo.
- Visões em abas: Árvore de chamadas, Bottom-up e Flame chart.
- Colunas nas árvores: função, tempo total (ms e %), tempo próprio (ms e %) e arquivo.
- Flame chart: eixo X é o tempo da gravação; cor estável por origem: JavaScript do bundle, função nativa (sem URL) e pseudo-frames do motor (`(program)`, `(garbage collector)`, `(idle)`, sem URL).
- Gravação sem amostras: "Nenhuma amostra. O app estava ocioso?"
- Aviso fixo: "Tempos medidos num build de desenvolvimento, com o Metro: não representam produção."

## 9. Requisitos não funcionais

- Montar árvores de 100 000 amostras em menos de 1 s, fora da thread de UI.
- Gravar com período `high` não bloqueia a interface do Rask.

## 10. Critérios de aceite

- **CA-01** — Dado um perfil com amostras `[A←main]`, `[A←main]`, `[B←main]` (topo à esquerda) e período 250 µs, então no top-down `main.total = 750 µs`, `main.self = 0`, `A.total = 500 µs`, `A.self = 500 µs` e `B.total = 250 µs`.
- **CA-02** — Dado o mesmo perfil, então no bottom-up as raízes são `A (500 µs)` e `B (250 µs)` e cada uma tem `main` como filho.
- **CA-03** — Dada uma amostra `[f←f←main]`, então no bottom-up o tempo total de `f` conta a amostra uma única vez.
- **CA-04** — Dado "Gravar" com período `high`, então são chamados `Profiler.enable`, `Profiler.setSamplingInterval` com `interval = 50` e `Profiler.start`, nessa ordem.
- **CA-05** — Dado "Parar", então `Profiler.stop` é chamado uma vez e o perfil vira árvores com os tempos dos `timeDeltas`, incluindo a função `(anonymous)`.
- **CA-06** — Dado um perfil de mais de 16 MiB, então a gravação termina em `ready` e a sessão continua conectada.
- **CA-07** — Dada uma gravação em curso, quando o usuário tenta trocar o período, então a troca é recusada e o período não muda.
- **CA-08** — Dada uma gravação em curso, quando a sessão desconecta, então a gravação vai para `failed` com "sessão desconectada".
- **CA-09** — Dada uma gravação que atinge o limite, então ela para sozinha e o perfil fica pronto.
- **CA-10** — Dado um motor que recusa `Profiler.setSamplingInterval`, então a gravação acontece mesmo assim.
