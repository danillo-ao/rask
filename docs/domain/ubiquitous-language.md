# Linguagem ubíqua

Glossário único do projeto. Docs, specs, código, interface e conversas usam estes termos com estes significados. Termo novo entra aqui **pela spec que o introduz** (este arquivo não é uma spec e pode ser atualizado).

| Termo | Nome no código | Contexto | Definição |
|---|---|---|---|
| App alvo | — | Session | O app React Native em execução que está sendo inspecionado. |
| Metro | `MetroClient` | Session | Servidor de desenvolvimento do React Native; o Rask só usa o proxy de inspeção dele em `localhost:8081` ([SPEC-0001](../../specs/SPEC-0001-metro-discovery.md)). |
| Alvo do Metro | `MetroTarget` | Session | A página principal de um app em `/json/list`, com URL de debugger: a que anuncia `nativePageReloads` ou a página sintética ([SPEC-0043](../../specs/SPEC-0043-main-runtime-page-only.md)). |
| Página sintética | — | Session | Página de id `-1` e título `React Native Experimental (Improved Chrome Reloads)` que o Metro lista para apps na arquitetura antiga e que segue o app entre reloads. |
| Estado do Metro | `MetroStatus` | Session | `Unknown` antes da primeira leitura, `Reachable` quando a lista respondeu, `Unreachable` quando não. |
| CDP | `CdpChannel` | Session | Chrome DevTools Protocol: JSON sobre WebSocket, com chamadas `{id, method, params}` e eventos `{method, params}`. |
| URL do debugger | `DebuggerUrl` | Session | O `webSocketDebuggerUrl` de um alvo, normalizado e restrito a host local ([SPEC-0002](../../specs/SPEC-0002-debug-session-attachment.md)). |
| Hermes | — | Session | Motor JavaScript do React Native; implementa os domínios CDP que o Rask usa. |
| Sessão de debug | `DebugSession` | Session | Vínculo do Rask com um alvo do Metro. Identificada pelo `SessionId` (`{id da página}#{n}`). |
| Sessão ativa | `active_id` | Session | A sessão que a interface está mostrando no momento. |
| Alvo da sessão | `SessionTarget` | Session | Dispositivo, id do app, plataforma e versão do React Native de uma sessão ([SPEC-0026](../../specs/SPEC-0026-session-device-and-versions.md)). |
| Vários debuggers | `multiple_debuggers` | Session | Capability `supportsMultipleDebuggers` da página: o Rask pode conectar sem derrubar outro debugger. |
| Conexão exclusiva | `exclusive` | Session | Conexão a uma página sem `supportsMultipleDebuggers`: fecha o debugger que estiver aberto e é fechada pelo próximo que conectar. Só acontece depois da confirmação do usuário ([SPEC-0041](../../specs/SPEC-0041-exclusive-connection-on-confirmation.md)). |
| Aguardando confirmação | `AwaitingConsent` | Session | Estado da sessão de uma página sem `supportsMultipleDebuggers`, antes de o usuário confirmar a conexão exclusiva. |
| Localização de código | `SourceLocation` | Shared Kernel | URL do script, linha e coluna, a partir de 1. |
| Entrada de log | `LogEntry` | Console | Uma chamada de console ou exceção não tratada do app alvo, com origem, nível e horário. |
| Nível de log | `LogLevel` | Console | `Debug`, `Log`, `Info`, `Warning` ou `Error`, tirado do método de console chamado ([SPEC-0003](../../specs/SPEC-0003-debug-console.md)). |
| Origem do log | `LogSource` | Console | `console` (chamada de console) ou `exception` (exceção não tratada). |
| Valor estruturado | `StructuredValue` | Console | Árvore de pares nome/valor: texto, objeto expansível (`objectId` e prévia) ou lista de campos ([SPEC-0011](../../specs/SPEC-0011-expandable-console-objects.md)). |
| Avaliação | `Evaluation` | Console | Expressão JavaScript avaliada no escopo global do app e seu resultado. |
| Gravação de log em disco | `LogFileSink` | Console | Arquivo local, ligado pelo usuário para uma sessão, que recebe cada entrada nova do console. |
| Transação HTTP | `HttpTransaction` | Network | Uma requisição HTTP e sua resposta, com tempos, cabeçalhos e corpos. |
| Gravação de network | `NetworkCapture` | Network | Coleta de transações de uma sessão, ligada ou pausada pelo usuário. |
| Requisição com erro | `isError` | Network | Transação `failed` ou `completed` com `statusCode ≥ 400`. |
| Cabeçalho sensível | `isSensitiveHeader` | Network | `Authorization`, `Proxy-Authorization`, `Cookie`, `Set-Cookie` ou `X-Api-Key`, sem diferenciar maiúsculas. |
| Posição dos detalhes | `DetailPlacement` | Network | Onde o painel de detalhes da transação aparece: embaixo da tabela (`Bottom`) ou à direita dela (`Right`). |
| Base URL | `base_url` | Network | Esquema, host e porta da URL de uma transação, sem caminho, query, fragmento nem credenciais; a porta só aparece quando não é a padrão do esquema (SPEC-0036). |
| Gancho de XMLHttpRequest | `XhrHook` | Network | Script que o Rask instala no runtime do app por `Runtime.evaluate` quando falta o domínio `Network`. Observa as chamadas de `XMLHttpRequest` e as relata pela binding `__raskNetwork`, sem mudar o que elas fazem ([SPEC-0042](../../specs/SPEC-0042-network-capture-by-xhr-hook.md)). |
| Origem da captura | `CaptureSource` | Network | De onde vêm as transações de uma sessão: o domínio `Network` do CDP (`Cdp`) ou o gancho de XMLHttpRequest (`XhrHook`). |
| Prazo do gancho | `lease` | Network | Instante, no relógio do app, até o qual o gancho captura. O Rask o renova enquanto está conectado; vencido, o gancho só repassa as chamadas. |
| Amostra de CPU | `CpuSample` | CPU Profiler | Stack capturado num instante pelo profiler do Hermes. |
| Período de amostragem | `SamplingPeriod` | CPU Profiler | Intervalo entre amostras, em microssegundos. |
| Gravação de CPU | `CpuRecording` | CPU Profiler | Intervalo marcado pelo usuário cujas amostras formam um perfil. |
| Perfil de CPU | `CpuProfile` | CPU Profiler | Conjunto de amostras e funções de uma gravação. |
| Árvore de chamadas | `CallTree` | CPU Profiler | Visão top-down: de quem chama para quem é chamado. |
| Bottom-up | `BottomUpTree` | CPU Profiler | Visão invertida: das funções onde o tempo foi gasto para seus chamadores. |
| Tempo próprio | `selfTime` | CPU Profiler | Tempo em que a função estava no topo do stack. |
| Tempo total | `totalTime` | CPU Profiler | Tempo em que a função estava em qualquer posição do stack. |
| Uso de heap | `heapUsage` | Memory | Bytes ocupados por objetos JavaScript no heap do Hermes (`usedSize`). |
| Capacidade de heap | `heapCapacity` | Memory | Bytes reservados para o heap (`totalSize`). |
| Amostra de memória | `MemorySample` | Memory | Uso e capacidade de heap num instante. |
| Evento de GC | `GcEvent` | Memory | Uma coleta de lixo forçada pelo usuário. |
| Modo do menu lateral | `SidebarMode` | Session | Se o menu lateral mostra rótulos e cartões dos apps (`Expanded`) ou só ícones (`Collapsed`) ([SPEC-0039](../../specs/SPEC-0039-collapsible-sidebar.md)). |
| Seletor de apps | `AppPicker` | Session | Lista flutuante, aberta pelo cartão do app ativo no rodapé do menu lateral, onde o usuário escolhe a sessão ativa ou remove uma sessão encerrada ([SPEC-0040](../../specs/SPEC-0040-floating-app-picker.md)). |
| Configurações | `Tab::Settings` | Session | Destino da navegação que reúne as escolhas do usuário sobre o Rask, gravadas em `preferences.json` ([SPEC-0044](../../specs/SPEC-0044-settings-tab-and-metro-port.md)). |
| Porta do Metro | `MetroPort` | Session | Porta TCP de `localhost` em que o Rask procura o Metro; 8081 até o usuário escolher outra ([SPEC-0044](../../specs/SPEC-0044-settings-tab-and-metro-port.md)). |
| Versão do Rask | `AppVersion` | Update | Versão `MAJOR.MINOR.PATCH` do Rask, igual à do `Cargo.toml` e à tag `v<versão>` da release ([SPEC-0035](../../specs/SPEC-0035-about-and-self-update.md)). |
| Release publicada | `PublishedRelease` | Update | A release mais recente do repositório do Rask no GitHub: versão, URL do `Rask-<versão>.dmg` e o SHA-256 desse anexo. |
| Atualização | `Update` | Update | Estado da busca e da instalação de uma versão nova durante uma execução do Rask. |
| Modo de atualização | `UpdateMode` | Update | Quando o Rask busca e instala versões novas: `Automatic`, `AskFirst` ou `Manual` ([SPEC-0045](../../specs/SPEC-0045-update-mode.md)). |
| Controle de execução | — | Session | Pause, resume, step, breakpoints e reload. **Exclusivo do debugger do desenvolvedor.** O Rask nunca o exerce. |
