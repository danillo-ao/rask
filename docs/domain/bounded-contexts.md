# Bounded contexts

## Mapa de contextos

```mermaid
flowchart LR
    SE[Session<br/>Metro e CDP]
    CO[Console]
    NE[Network]
    CP[CPU Profiler]
    ME[Memory]
    UP[Update]
    SK[[Shared Kernel]]

    SE -- "SessionConnected<br/>TargetResolved<br/>SessionDisconnected<br/>CdpChannels" --> CO
    SE --> NE
    SE --> CP
    SE --> ME
```

Todos os contextos dependem do **Shared Kernel** (não desenhado nas setas). Update não usa sessão.

| Relação | Tipo (DDD) | Observação |
|---|---|---|
| Session → contextos de ferramenta | Open Host Service | Session publica o ciclo de vida da sessão e expõe o canal CDP de cada uma (`CdpChannels` em `public.rs`); cada ferramenta reage |
| Contextos → CDP | Anticorruption Layer | Cada contexto tem seu adaptador sobre o canal e traduz o JSON do CDP para seu modelo |
| Session → Metro | Anticorruption Layer | `MetroClient` traduz `/json/list` em `MetroTarget` |

## Shared Kernel

Pequeno de propósito. Só entra aqui o que **todos** os contextos precisam com o mesmo significado.

| Tipo | Descrição |
|---|---|
| `SessionId` | Identificador da sessão: `{id da página do Metro}#{n}` |
| `SourceLocation` | URL do script + linha + coluna, a partir de 1 |
| `Clock`, `now_ms`, `now_micros` | Relógio de parede |
| `EventBus` | Barramento em memória por onde os contextos publicam eventos |
| `AtomicFile`, `AppendFile`, `Preferences`, `data_dir` | Escrita de arquivos sem arquivo parcial, gravação contínua e `preferences.json` em `~/Library/Application Support/Rask` |
| `theme` | Cores, tipografia, ícones e componentes `egui` do sistema visual |

## Contextos

### Session

**Responsabilidade:** descobrir os apps pelo Metro e manter a conexão CDP de cada um.

- Agregado **`DebugSession`**: `SessionId`, `DebuggerUrl`, estado de conexão, alvo da sessão. Invariantes: só conecta a URLs de loopback; só conecta a páginas que aceitam vários debuggers; o Rask nunca altera o estado de execução.
- Value objects: **`MetroTarget`**, **`DebuggerUrl`**, **`SessionTarget`**.
- Eventos publicados: `Discovered`, `Connected`, `ConnectionFailed`, `TargetResolved`, `Disconnected`.
- Specs: [SPEC-0001](../../specs/SPEC-0001-metro-discovery.md), [SPEC-0002](../../specs/SPEC-0002-debug-session-attachment.md), [SPEC-0026](../../specs/SPEC-0026-session-device-and-versions.md), [SPEC-0039](../../specs/SPEC-0039-collapsible-sidebar.md), [SPEC-0040](../../specs/SPEC-0040-floating-app-picker.md).

### Console

**Responsabilidade:** chamadas de console e exceções não tratadas do JavaScript, objetos expansíveis, avaliação de expressões, exportação e gravação de logs.

- Agregado **`ConsoleLog`** (um por sessão): buffer circular de `LogEntry`, com contagem por nível.
- Entidade **`Evaluation`**: expressão avaliada e seu resultado.
- Specs: [SPEC-0003](../../specs/SPEC-0003-debug-console.md), [SPEC-0011](../../specs/SPEC-0011-expandable-console-objects.md), [SPEC-0029](../../specs/SPEC-0029-export-and-persist-logs.md), [SPEC-0030](../../specs/SPEC-0030-console-level-counts.md).

### Network

**Responsabilidade:** captura e exibição das transações HTTP relatadas pelo domínio `Network` do CDP.

- Agregado **`NetworkCapture`** (um por sessão): estado de gravação e `HttpTransaction`s.
- Specs: [SPEC-0004](../../specs/SPEC-0004-network-inspector.md), [SPEC-0027](../../specs/SPEC-0027-network-har-and-curl.md), [SPEC-0028](../../specs/SPEC-0028-network-table-summary-and-filters.md), [SPEC-0034](../../specs/SPEC-0034-network-detail-placement.md), [SPEC-0036](../../specs/SPEC-0036-network-group-by-base-url.md) a [SPEC-0038](../../specs/SPEC-0038-network-group-header-band.md).

### CPU Profiler

**Responsabilidade:** gravar um perfil do JavaScript num intervalo e apresentá-lo como árvore de chamadas, bottom-up e flame chart.

- Agregado **`CpuRecording`**: estado da gravação e período de amostragem.
- Value object **`CpuProfile`**: amostras e funções; serviço de domínio **`CallTreeBuilder`**.
- Spec: [SPEC-0005](../../specs/SPEC-0005-cpu-profiler.md).

### Memory

**Responsabilidade:** uso e capacidade do heap do JavaScript ao longo do tempo e coletas de lixo forçadas.

- Agregado **`MemoryTimeline`**: série de `MemorySample` e `GcEvent`.
- Specs: [SPEC-0006](../../specs/SPEC-0006-memory-monitor.md), [SPEC-0008](../../specs/SPEC-0008-memory-chart-inspection.md).

### Update

**Responsabilidade:** versão do Rask, busca da release publicada e troca do próprio bundle.

- Agregado **`Update`**: estado da busca e da instalação.
- Spec: [SPEC-0035](../../specs/SPEC-0035-about-and-self-update.md).
