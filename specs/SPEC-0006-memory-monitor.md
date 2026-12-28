# SPEC-0006 — Monitor de memória

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Memory |
| Criada em | 2026-12-28 |
| Depende de | SPEC-0002 |
| Altera | — |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

Vazamentos e picos de memória no JavaScript de um app React Native aparecem como crescimento contínuo do heap do Hermes. O desenvolvedor precisa ver essa curva em tempo real e saber quando forçou uma coleta de lixo, sem instalar nada no app.

## 2. Objetivo

Para a sessão ativa, o Rask mostra um gráfico contínuo do uso de heap e da capacidade de heap do JavaScript, e permite forçar uma coleta de lixo, marcada no gráfico.

## 3. Fora de escopo

- Heap snapshot, perfis de alocação por classe e caminhos de retenção: exigem `HeapProfiler.takeHeapSnapshot`, que congela o app e fica na lista proibida (SPEC-0002).
- Memória nativa (Java, Objective-C, imagens) e RSS do processo: o CDP do Hermes não a expõe.
- Coletas de lixo que o próprio motor faz: o CDP não as anuncia; só as forçadas pelo usuário são marcadas.

## 4. Termos novos

Nenhum. Usa: Uso de heap, Capacidade de heap, Amostra de memória, Evento de GC.

## 5. Modelo de domínio

**Value object `MemorySample`**: `timestamp`, `heapUsage`, `heapCapacity` (bytes).

**Value object `GcEvent`**: `timestamp`, `reason?` (`manual` quando forçada pelo usuário).

**Agregado `MemoryTimeline`** (um por sessão)

- Janela de retenção: últimos **10 minutos** de amostras e eventos de GC; o que é mais antigo sai.
- Invariante: amostras em ordem crescente de `timestamp`; amostra com `timestamp` menor ou igual à última é descartada.
- Eventos: `MemorySampled`, `GcObserved`.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Amostrar memória | Timer de 1 s enquanto a sessão está conectada | `MemorySampled` |
| Forçar GC | Usuário | Coleta completa no app, `GcObserved` com `manual` e nova amostra imediata |
| Pausar gráfico | Usuário | Para de rolar a visualização; a amostragem continua |
| Parar de amostrar | `SessionDisconnected` | O timer para; o gráfico fica com o que já tinha |

## 7. Contratos externos

| Chamada | Uso |
|---|---|
| `Runtime.getHeapUsage` | `usedSize` vira `heapUsage`; `totalSize` vira `heapCapacity` |
| `HeapProfiler.collectGarbage` | "Forçar GC" |

O polling de 1 s não sobrepõe chamadas: o próximo ciclo só começa depois do anterior. Uma leitura que falha é pulada, sem amostra, e o ciclo seguinte tenta de novo. Nenhum outro método de `HeapProfiler` é chamado.

## 8. Interface

- Gráfico com as séries Heap e Capacidade, eixo Y em MB e janelas de 1, 5 e 10 min. Marcadores verticais vermelhos nos GCs, com a dica "GC às HH:MM:SS".
- Valores atuais acima do gráfico e o total de coletas forçadas.
- Botões: Forçar GC (desabilitado durante a coleta), Pausar e Retomar.
- Sem amostras: "Aguardando amostras…".

## 9. Requisitos não funcionais

- 10 minutos de amostras a 1 Hz ocupam menos de 1 MB no Rask.
- O gráfico redesenha a 60 fps com a janela de 10 min.

## 10. Critérios de aceite

- **CA-01** — Dada uma sessão conectada, então a cada ciclo há uma nova `MemorySample` com uso e capacidade de heap.
- **CA-02** — Dada uma amostra com `timestamp` igual ou anterior ao da última, então ela é descartada.
- **CA-03** — Dadas amostras por 11 minutos, então só restam as dos últimos 10.
- **CA-04** — Dada uma leitura de heap que falha, então o ciclo não gera amostra e o seguinte tenta de novo.
- **CA-05** — Dado "Forçar GC", então `HeapProfiler.collectGarbage` é chamado, um `GcEvent` `manual` aparece e uma amostra é lida logo em seguida.
- **CA-06** — Dado um ciclo completo de uso da ferramenta, então nenhum método de `HeapProfiler` além de `collectGarbage` é chamado.
- **CA-07** — Dada uma sessão que desconecta, então a amostragem para.
