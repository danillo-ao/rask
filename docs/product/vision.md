# Visão do produto

## Problema

O desenvolvedor React Native tem hoje estas opções para inspecionar o app em execução:

1. O **React Native DevTools**, que abre numa janela do Chrome, some quando o app recarrega e mistura a depuração passo a passo com a observação.
2. Ferramentas que exigem **instrumentar o app** (um pacote, um interceptor de rede, um plugin no bundler), o que suja o código de produção e não funciona em projetos de terceiros ou em branches antigas.
3. O **terminal do Metro**, que mistura logs de todos os apps e não tem filtros, objetos nem rede.

Falta uma ferramenta **nativa de desktop**, sempre aberta numa segunda tela, que encontre sozinha cada app que o Metro serve, sem tocar no código do app.

## Proposta

O Rask (React Analyzer & System Kit) é um app macOS que:

- Encontra em tempo real, pelo proxy de inspeção do Metro, cada app React Native com Hermes aberto em debug.
- Conecta ao app pelo Chrome DevTools Protocol, sem instrumentação e sem derrubar o debugger que o desenvolvedor já tenha aberto.
- Mostra console, requisições, CPU e memória numa interface nativa, persistente e independente do editor.

## Público

Desenvolvedores React Native em macOS, com Hermes. No React Native 0.85 ou mais novo, o Rask roda ao lado do debugger do desenvolvedor; abaixo disso, com a confirmação dele, toma o lugar desse debugger (SPEC-0041). O IDE não importa.

## Princípios de produto

1. **Zero instrumentação.** Se uma funcionalidade só é possível alterando o app, ela fica fora do Rask.
2. **Não intrusivo.** O Rask observa. Controle de execução (breakpoints, pause, step, reload) é do debugger do desenvolvedor. Ações que mudam o app (forçar GC) só acontecem por comando explícito do usuário.
3. **Abrir e esquecer.** Nenhuma configuração por projeto. Rodou o Metro, abriu o Rask, funcionou.
4. **Local e privado.** Sem conta, sem telemetria, sem rede além de `localhost` e da busca de atualização no GitHub.

## Escopo atual

| Funcionalidade | Spec |
|---|---|
| Descoberta pelo Metro | [SPEC-0001](../../specs/SPEC-0001-metro-discovery.md) |
| Anexação à sessão de debug | [SPEC-0002](../../specs/SPEC-0002-debug-session-attachment.md) |
| Debug console | [SPEC-0003](../../specs/SPEC-0003-debug-console.md), [SPEC-0011](../../specs/SPEC-0011-expandable-console-objects.md), [SPEC-0029](../../specs/SPEC-0029-export-and-persist-logs.md), [SPEC-0030](../../specs/SPEC-0030-console-level-counts.md) |
| Inspetor de network | [SPEC-0004](../../specs/SPEC-0004-network-inspector.md) e alterações |
| CPU profiler | [SPEC-0005](../../specs/SPEC-0005-cpu-profiler.md) |
| Monitor de memória | [SPEC-0006](../../specs/SPEC-0006-memory-monitor.md), [SPEC-0008](../../specs/SPEC-0008-memory-chart-inspection.md) |
| Sobre e atualização | [SPEC-0035](../../specs/SPEC-0035-about-and-self-update.md) |

## Fora do escopo atual (candidatos a specs futuras)

- Árvore de componentes React: exige o protocolo interno do React DevTools.
- Metro em outra porta ou em outra máquina.
- Separar o código do app do de `node_modules` no CPU profiler, com os source maps do Metro.
- Abrir no editor o arquivo e a linha de um frame de stack.
- Outros sistemas (Windows, Linux).

## Métricas de sucesso

- Do app aberto em debug até a sessão aparecer conectada no Rask: menos de 2 segundos.
- Nenhuma configuração manual por projeto.
- O app inspecionado não perde fluidez perceptível com o Rask conectado e sem gravação de CPU ativa.
