# Visão de arquitetura

## Contexto do sistema

```mermaid
flowchart TB
    DEV([Desenvolvedor])
    subgraph Mac[macOS do desenvolvedor]
        METRO[Metro<br/>npx react-native start / npx expo start]
        PROXY[Proxy de inspeção<br/>localhost:8081/json/list]
        RASK[Rask.app]
        OTHER[React Native DevTools<br/>ou VS Code, opcionais]
    end
    subgraph Device[Simulador, emulador ou device]
        APP[App React Native<br/>Hermes]
    end

    DEV --> RASK
    DEV --> METRO
    METRO --- PROXY
    PROXY <-- CDP --> APP
    RASK -- GET /json/list --> PROXY
    RASK <-- WebSocket CDP --> PROXY
    OTHER <-- WebSocket CDP --> PROXY
```

| Componente | Responsabilidade | Tecnologia |
|---|---|---|
| **Rask.app** | Interface, modelo de domínio, descoberta pelo Metro e cliente CDP | Rust (`tokio` + `egui`), macOS |
| **Metro** | Servidor de desenvolvimento do app; o proxy de inspeção lista as páginas depuráveis e repassa o CDP a cada uma | Terceiro, não modificado |
| **Hermes** | Motor JavaScript do app; implementa os domínios CDP `Runtime`, `Network`, `Profiler` e `HeapProfiler` | Parte do React Native |
| **App React Native** | O processo inspecionado | Do usuário, não modificado |

Decisões que fundamentam este desenho: [ADR-0007](../adr/0007-rask-app-em-rust.md), [ADR-0014](../adr/0014-descoberta-pelo-metro-e-cdp-do-hermes.md) e [ADR-0005](../adr/0005-distribuicao-sem-app-sandbox.md).

## Fluxo principal: do Metro à sessão conectada

```mermaid
sequenceDiagram
    autonumber
    participant U as Desenvolvedor
    participant R as Rask.app
    participant M as Proxy do Metro
    participant H as App (Hermes)

    loop a cada 1 s
        R->>M: GET /json/list
        M-->>R: páginas (id, title, deviceName, webSocketDebuggerUrl, capabilities)
    end
    U->>H: abre o app em debug
    R->>M: WebSocket em /inspector/debug?device=..&page=.. (Origin local)
    M-->>R: upgrade
    R->>H: ReactNativeApplication.enable
    H-->>R: metadataUpdated (plataforma, versão)
    R->>H: Runtime.enable, Network.enable, Runtime.getHeapUsage...
    H-->>R: consoleAPICalled, exceptionThrown, Network.* em tempo real
    U->>H: fecha o app
    R->>M: GET /json/list (a página sumiu)
    R->>R: sessão desconectada
```

## Fronteiras de confiança

| Fronteira | Ameaça | Mitigação |
|---|---|---|
| Lista do Metro | Resposta hostil ou enorme na porta 8081 | Só `localhost`; timeout de 2 s; resposta limitada a 1 MiB; JSON inválido vira "Metro não encontrado" |
| URL do debugger | URL forjada apontando para outro host | Só aceita host de loopback (`localhost`, `127.0.0.0/8`, `::1`) |
| Canal CDP | Uma ferramenta chamar um método que pausa ou altera o app | Lista proibida verificada no próprio canal, antes de enviar ([SPEC-0002](../../specs/SPEC-0002-debug-session-attachment.md), seção 7) |
| Debugger já aberto | Conectar derrubar o React Native DevTools ou o VS Code | Só conecta sozinho a páginas com `supportsMultipleDebuggers`; nas demais, só depois da confirmação do usuário e sem reconectar sozinho ([SPEC-0041](../../specs/SPEC-0041-exclusive-connection-on-confirmation.md)) |
| Dados do app | Vazamento de corpos HTTP e logs | Nada é persistido em disco sem ação explícita do usuário; nada é enviado para fora da máquina |

## Requisitos de qualidade transversais

- **Latência:** um evento no app aparece na interface do Rask em até 500 ms, exceto onde a spec definir polling com outro intervalo.
- **Memória do Rask:** buffers de dados por sessão têm teto fixo definido em cada spec; o mais antigo é descartado primeiro.
- **Resiliência:** queda do Metro ou do app nunca derruba o Rask. Cada sessão falha de forma isolada.
- **Concorrência:** várias sessões simultâneas são suportadas; a interface mostra uma sessão ativa por vez.
