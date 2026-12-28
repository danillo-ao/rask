# SPEC-0003 — Debug console

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Console |
| Criada em | 2026-12-28 |
| Depende de | SPEC-0002 |
| Altera | — |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

O desenvolvedor precisa ver o que o JavaScript do app escreve no console (`console.log`, `console.warn`, `console.error` e afins) e as exceções não tratadas, com filtros e sem depender do terminal do Metro, que mistura tudo. Também precisa avaliar expressões no app sem pausá-lo.

## 2. Objetivo

Para a sessão ativa, o Rask mostra em tempo real as chamadas de console e as exceções não tratadas, com nível, origem, horário e stack trace. O usuário filtra por nível, origem e texto e avalia expressões JavaScript no escopo global do app.

## 3. Fora de escopo

- Logs nativos do dispositivo (logcat, os_log) e a saída do próprio Metro.
- Avaliação no contexto de um frame pausado (exige controle de execução).
- Abrir um frame no editor: não há canal com o IDE.
- Agrupamento por `console.group`: `group` vira entrada comum e `groupEnd` é ignorado.

## 4. Termos novos

| Termo | Nome no código | Definição |
|---|---|---|
| Nível de log | `LogLevel` | `Debug`, `Log`, `Info`, `Warning` ou `Error`, tirado do método de console chamado. |
| Origem do log | `LogSource` | `console` (chamada de console) ou `exception` (exceção não tratada). |

## 5. Modelo de domínio

**Value object `LogEntry`**

- Campos: `sequence` (monotônico por sessão), `timestamp` (ms), `source`, `level`, `message`, `error?`, `stackTrace: List<String>`, `details?` (SPEC-0011).
- Nível por método: `debug` → `Debug`; `log`, `table`, `trace`, `dir` e os demais → `Log`; `info` → `Info`; `warning`/`warn` → `Warning`; `error` e `assert` → `Error`. Exceção não tratada → `Error`.

**Agregado `ConsoleLog`** (um por sessão)

- Buffer circular de no máximo **20 000** entradas. Ao exceder, descarta a mais antiga e incrementa `droppedCount`.
- Invariante: entradas ordenadas por `sequence`; `sequence` nunca se repete, nem depois de limpar.
- Eventos: `LogEntryAppended`, `ConsoleCleared`.

**Entidade `Evaluation`**: `expression`, `state` ∈ {`running`, `succeeded`, `failed`}, `resultText?`, `errorText?`. Expressão vazia ou só espaços é rejeitada.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Coletar saída | `SessionConnected` | Assina os eventos do canal e chama `Runtime.enable` |
| Anexar entrada | `Runtime.consoleAPICalled` ou `Runtime.exceptionThrown` | `LogEntryAppended` |
| Filtrar | Usuário | Read model filtrado; buffer intacto |
| Limpar | Usuário | `ConsoleCleared`; buffer vazio |
| Avaliar expressão | Usuário | `Runtime.evaluate` no escopo global |

## 7. Contratos externos

**`Runtime.consoleAPICalled`** (`type`, `args`, `timestamp`, `stackTrace?`):

- `endGroup`, `clear`, `profile` e `profileEnd` não geram entrada.
- A mensagem junta os argumentos com espaço. Se o primeiro é string, aplica `%s`, `%d`, `%i`, `%f`, `%o` e `%O`; `%c` consome o argumento e não aparece; `%%` vira `%`. Especificador sem argumento fica como está.
- Cada argumento vira texto pelo `value` (strings sem aspas), pela `description` ou pelo `preview` (`{a: 1, b: "x"}`, `[1, 2]`); `undefined` e `null` aparecem como tais.
- `assert` prefixa "Assertion failed: ".
- O stack trace é guardado em `warning`, `error`, `assert` e `trace`, cada frame como `at função (url:linha:coluna)` com linha e coluna a partir de 1; função vazia vira `(anonymous)`.
- `timestamp` em ms; abaixo de 10¹² (relógio monotônico) usa a hora local.

**`Runtime.exceptionThrown`** (`exceptionDetails`): mensagem `{text} {exception.description}` sem repetir o que o texto já diz, como "Uncaught Error: boom"; o stack vem de `stackTrace.callFrames` ou, na falta, das linhas `at …` da descrição.

**Avaliação**: `Runtime.evaluate` com `expression`, `objectGroup: "rask"`, `generatePreview: true`, `silent: true`, timeout de 5 s. `result` vira texto como um argumento de console; `exceptionDetails` ou erro de protocolo viram `failed` com a descrição da exceção.

## 8. Interface

- Lista virtualizada com horário (`HH:mm:ss.SSS`), indicador de nível por cor, origem e mensagem.
- Entradas com stack trace ou objetos se expandem (SPEC-0011).
- Filtros: chips de nível (Tudo, Log, Info, Warn, Error), origens e texto (substring, sem diferenciar maiúsculas).
- "Seguir o fim" ligado por padrão; desliga sozinho quando o usuário rola para cima.
- Aviso "N entradas antigas descartadas" quando `droppedCount > 0`.
- Campo de avaliação no rodapé, com histórico por seta para cima e para baixo (até 100 itens).
- Estado vazio: "Nenhuma saída ainda."

## 9. Requisitos não funcionais

- Evento até a linha visível: p95 abaixo de 200 ms.
- Sustenta 2 000 entradas por segundo por 10 s sem travar a interface.
- Filtro sobre 20 000 entradas responde em menos de 100 ms.

## 10. Critérios de aceite

- **CA-01** — Dado `console.log("olá", 1)`, então aparece uma entrada de origem `console`, nível `Log` e mensagem `olá 1`, com o horário do evento.
- **CA-02** — Dados os métodos `debug`, `log`, `info`, `warning`, `error`, `assert`, `table` e `trace`, então os níveis são `Debug`, `Log`, `Info`, `Warning`, `Error`, `Error`, `Log` e `Log`.
- **CA-03** — Dados os argumentos `"%cuser %s is %d%%"`, `"color: red"`, `"ana"` e `42`, então a mensagem é `user ana is 42%`; e `"a"`, `42` e `undefined` dão `a 42 undefined`.
- **CA-04** — Dado um `console.warn` com dois frames, então a entrada guarda `at load (url:10:5)` e `at (anonymous)`; e `endGroup` não gera entrada.
- **CA-05** — Dada uma exceção não tratada `Error: falhou`, então aparece uma entrada de origem `exception`, nível `Error`, mensagem `Uncaught Error: falhou` e o frame dela.
- **CA-07** — Dadas 20 001 entradas, então o buffer tem 20 000, a primeira foi descartada e `droppedCount = 1`.
- **CA-08** — Dado o nível mínimo `Error`, então entradas `Log` somem da lista e voltam ao remover o filtro, com o buffer intacto.
- **CA-09** — Dada a expressão `1 + 1`, quando avaliada, então o resultado é `2` e a chamada vai com `silent: true`.
- **CA-10** — Dada a expressão `naoExiste`, então a avaliação é `failed` com a mensagem do `ReferenceError`.
- **CA-11** — Dada uma expressão vazia, então nenhuma chamada ao app é feita.
- **CA-12** — Dado "Limpar", então o buffer fica vazio e novas entradas continuam chegando.
