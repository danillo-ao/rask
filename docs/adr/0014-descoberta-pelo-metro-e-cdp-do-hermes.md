# ADR-0014 — Descoberta pelo Metro e CDP do Hermes

| Campo | Valor |
|---|---|
| Status | Aceita |
| Data | 2026-12-28 |
| Substitui | — |

## Contexto

O Flask encontra o app pela extensão do VS Code, que repassa a URI do VM Service do Flutter por uma bridge local. No React Native não existe um VM Service: o JavaScript roda no Hermes, e o Metro, servidor de desenvolvimento que todo app em debug já usa, expõe um proxy de inspeção. `GET /json/list` lista as páginas depuráveis e cada uma tem um WebSocket que fala o Chrome DevTools Protocol (CDP). É o mesmo caminho que o React Native DevTools usa.

Até o React Native 0.84, o proxy aceita um único debugger por página: conectar o Rask derrubaria o React Native DevTools ou o VS Code já abertos. A partir do 0.85, a página anuncia `reactNative.capabilities.supportsMultipleDebuggers` e aceita vários.

## Decisão

- O Rask descobre os apps lendo `http://localhost:8081/json/list` a cada 1 s, sem extensão de IDE e sem bridge ([SPEC-0001](../../specs/SPEC-0001-metro-discovery.md)).
- Cada página vira uma sessão que conecta direto ao `webSocketDebuggerUrl`, com `Origin` local ([SPEC-0002](../../specs/SPEC-0002-debug-session-attachment.md)).
- Só se conecta a páginas com `supportsMultipleDebuggers`; as demais falham com motivo, sem abrir socket. Na prática o Rask exige React Native 0.85 ou mais novo com Hermes.
- As ferramentas usam só domínios que não alteram a execução: `Runtime` (console, avaliação, heap), `Network`, `Profiler`, `HeapProfiler.collectGarbage` e `ReactNativeApplication`. `Debugger` nunca é ligado, porque `Debugger.enable` faz o app parar em `debugger;`.

## Alternativas consideradas

| Alternativa | Por que não |
|---|---|
| Manter a bridge do VS Code | Nem todo projeto React Native depura pelo VS Code; o Metro está sempre presente em debug |
| Conectar também a páginas sem multi-debugger | Derrubaria o debugger que o desenvolvedor já tem aberto |
| Protocolo do React DevTools (árvore de componentes) | É interno, muda a cada versão do React e exige o backend do DevTools no app |
| Ler `adb logcat` e `os_log` | Depende da plataforma, mistura logs nativos e não traz objetos expansíveis nem rede |

## Consequências

- Metro em outra porta não é encontrado; a porta é fixa em 8081 até uma spec própria.
- Apps sem Hermes (JSC) não aparecem.
- A rede depende do domínio `Network`, que só existe a partir do React Native 0.83; abaixo disso a ferramenta fica indisponível.
- Sem `Debugger.enable`, não há call stack nem scripts carregados; os stack traces vêm dos próprios eventos de console e exceção.
- Sem `HeapProfiler.takeHeapSnapshot`, a memória mostra só o heap total, sem perfis por classe.
