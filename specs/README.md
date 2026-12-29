# Specs

Fonte da verdade do comportamento do Rask. Antes de ler ou escrever uma spec, leia [o processo](../docs/process/spec-driven-development.md).

- Specs mescladas na `main` são **imutáveis**: só a linha `Status` muda.
- Mudança de comportamento = spec nova com `Altera:` ou `Substitui:`.
- O comportamento vigente de uma funcionalidade é a spec original mais as que a alteram (coluna "Alterada por").
- Nova spec: copie [_template.md](_template.md) com o próximo número livre.

Este índice **não** é imutável: atualize-o no mesmo PR que cria uma spec ou muda um status.

O Rask nasceu como port do [Flask](https://github.com/danillo-ao/flask) para React Native. As specs portadas mantêm o número que tinham lá; os números que faltam são de funcionalidades que não existem no React Native (performance de frames, inspector de widgets, acessibilidade, call stack, tamanho do app, deep links, bridge com o VS Code). Por isso o próximo número livre é o **SPEC-0048**.

## Índice

| Spec | Título | Contexto | Status | Depende de | Alterada por |
|---|---|---|---|---|---|
| [SPEC-0001](SPEC-0001-metro-discovery.md) | Descoberta do app pelo Metro | Session | Implementada | — | 0026, 0041, 0043, 0044 |
| [SPEC-0002](SPEC-0002-debug-session-attachment.md) | Anexação à sessão de debug | Session | Implementada | 0001 | 0026, 0039, 0040, 0041 |
| [SPEC-0003](SPEC-0003-debug-console.md) | Debug console | Console | Implementada | 0002 | 0011, 0029, 0030 |
| [SPEC-0004](SPEC-0004-network-inspector.md) | Inspetor de network | Network | Implementada | 0002 | 0027, 0028, 0034, 0036, 0037, 0042 |
| [SPEC-0005](SPEC-0005-cpu-profiler.md) | CPU profiler | CPU Profiler | Implementada | 0002 | 0047 |
| [SPEC-0006](SPEC-0006-memory-monitor.md) | Monitor de memória | Memory | Implementada | 0002 | 0008 |
| [SPEC-0008](SPEC-0008-memory-chart-inspection.md) | Inspeção do gráfico de memória por hover e clique | Memory | Implementada | 0006 | — |
| [SPEC-0011](SPEC-0011-expandable-console-objects.md) | Objetos expansíveis no console | Console | Implementada | 0003 | 0029 |
| [SPEC-0026](SPEC-0026-session-device-and-versions.md) | Dispositivo e versões da sessão | Session | Implementada | 0001, 0002 | — |
| [SPEC-0027](SPEC-0027-network-har-and-curl.md) | Exportar HAR e copiar requisição como cURL | Network | Implementada | 0004 | — |
| [SPEC-0028](SPEC-0028-network-table-summary-and-filters.md) | Resumo, filtros de erro e lentidão, tipo e credenciais mascaradas | Network | Implementada | 0004 | — |
| [SPEC-0029](SPEC-0029-export-and-persist-logs.md) | Exportar logs e gravá-los em disco | Console | Implementada | 0003, 0011 | — |
| [SPEC-0030](SPEC-0030-console-level-counts.md) | Contagem por nível no console | Console | Implementada | 0003 | — |
| [SPEC-0034](SPEC-0034-network-detail-placement.md) | Posição do painel de detalhes das requisições | Network | Implementada | 0004 | 0046 |
| [SPEC-0035](SPEC-0035-about-and-self-update.md) | Aba Sobre e atualização automática | Update | Implementada | — | 0045 |
| [SPEC-0036](SPEC-0036-network-group-by-base-url.md) | Agrupar requisições por base URL | Network | Implementada | 0004 | 0038, 0046 |
| [SPEC-0037](SPEC-0037-network-detail-tabs-in-english.md) | Nomes das abas do detalhe da requisição em inglês | Network | Implementada | 0004 | — |
| [SPEC-0038](SPEC-0038-network-group-header-band.md) | Cabeçalho de grupo destacado na tabela de requisições | Network | Implementada | 0036 | — |
| [SPEC-0039](SPEC-0039-collapsible-sidebar.md) | Recolher o menu lateral até os ícones | Session | Implementada | 0002, 0035 | 0040, 0044 |
| [SPEC-0040](SPEC-0040-floating-app-picker.md) | Seletor flutuante de apps | Session | Implementada | 0002, 0026, 0039 | — |
| [SPEC-0041](SPEC-0041-exclusive-connection-on-confirmation.md) | Conexão exclusiva, com confirmação, a apps que aceitam um debugger por vez | Session | Implementada | 0001, 0002, 0040 | — |
| [SPEC-0042](SPEC-0042-network-capture-by-xhr-hook.md) | Capturar a rede pelo XMLHttpRequest quando o app não tem o domínio Network | Network | Implementada | 0004, 0041 | — |
| [SPEC-0043](SPEC-0043-main-runtime-page-only.md) | Um alvo por app: só a página principal do Metro | Session | Implementada | 0001, 0041 | — |
| [SPEC-0044](SPEC-0044-settings-tab-and-metro-port.md) | Aba Configurações e porta do Metro | Session | Implementada | 0001, 0039 | — |
| [SPEC-0045](SPEC-0045-update-mode.md) | Modo de atualização | Update | Implementada | 0035, 0044 | — |
| [SPEC-0046](SPEC-0046-network-preferences-in-settings.md) | Preferências de Requisições na aba Configurações | Network | Implementada | 0034, 0036, 0044 | — |
| [SPEC-0047](SPEC-0047-default-sampling-period.md) | Período de amostragem padrão | CPU Profiler | Implementada | 0005, 0044 | — |

## Fora do Rask, e por quê

| Funcionalidade do Flask | Motivo |
|---|---|
| Bridge e extensão do VS Code | O Metro já lista os apps depuráveis (SPEC-0001). |
| Inspector de widgets | O protocolo do React DevTools é interno e muda a cada versão. |
| Performance de frames | O React Native não expõe frames de build e raster pelo CDP. |
| Auditoria de acessibilidade | Não há árvore de semântica no CDP do Hermes. |
| Call stack | Exige `Debugger.enable`, que faz o app parar em `debugger;`. |
| Tamanho do app e deep links | Análise estática do projeto, não depuração. |
| Perfis de alocação e caminho de retenção | Exigem heap snapshot, que congela o app. |
