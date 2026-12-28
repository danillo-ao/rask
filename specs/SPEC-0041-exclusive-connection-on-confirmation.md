# SPEC-0041 — Conexão exclusiva, com confirmação, a apps que aceitam um debugger por vez

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Session |
| Criada em | 2026-12-28 |
| Depende de | SPEC-0001, SPEC-0002, SPEC-0040 |
| Altera | SPEC-0001 (seção 5, caso de uso "Abrir sessão" e CA-07), SPEC-0002 (seções 3, 5 e 8) |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Para mudar comportamento, crie uma spec nova. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

Hoje uma página do Metro sem `reactNative.capabilities.supportsMultipleDebuggers` vai direto para `Failed` com "Exige React Native 0.85 ou mais novo…" (SPEC-0001 CA-07). Em projetos com React Native abaixo de 0.85, como um app em 0.79.6, o Rask não serve para nada.

No React Native 0.79.6, o proxy do Metro (`Device.handleDebuggerConnection`, em `@react-native/dev-middleware`) aceita um debugger por página. Quando outro conecta, ele fecha o anterior. Conectar o Rask, então, fecha o React Native DevTools ou o VS Code que estiver aberto. Abrir um deles depois desconecta o Rask. O proxy não informa se já existe um debugger conectado.

Esta spec deixa o usuário escolher conectar mesmo assim, ciente dessa troca. O Rask nunca faz isso sozinho, por dois motivos:

1. Fecharia o debugger do desenvolvedor sem aviso.
2. Quando o socket cai e a página continua listada, a SPEC-0001 abre uma sessão nova. Se essa sessão conectasse sozinha, o Rask e o React Native DevTools ficariam derrubando um ao outro a cada leitura da lista (1 s).

## 2. Objetivo

Um app que aceita um debugger por vez aparece com o status "Aguardando", uma explicação curta e o botão "Conectar mesmo assim". Nada é aberto antes do clique. Depois do clique, a sessão conecta como qualquer outra, e console, CPU e memória funcionam. Se outro debugger assumir o app, a sessão termina e o app volta a aparecer como "Aguardando", sem reconectar sozinho.

## 3. Fora de escopo

- Conectar sem confirmação a páginas sem `supportsMultipleDebuggers`.
- Lembrar a confirmação entre sessões, por app ou entre execuções do Rask. A confirmação vale para uma sessão.
- Descobrir se já existe um debugger conectado: o proxy não expõe isso.
- Explicar na sessão encerrada por que o socket caiu (outro debugger, Metro parado ou app fechado).
- Mudar as páginas com `supportsMultipleDebuggers`: continuam conectando sozinhas (SPEC-0001 CA-01).
- A ferramenta de network nesses apps. Abaixo do React Native 0.83, `Network.enable` responde com erro e a ferramenta mostra "Network indisponível para este app" (SPEC-0004 CA-10), sem mudança.

## 4. Termos novos

| Termo | Nome no código | Definição |
|---|---|---|
| Conexão exclusiva | `exclusive` | Conexão a uma página sem `supportsMultipleDebuggers`: fecha o debugger que estiver aberto e é fechada pelo próximo que conectar. Só acontece depois da confirmação do usuário. |
| Aguardando confirmação | `AwaitingConsent` | Estado da sessão de uma página sem `supportsMultipleDebuggers`, antes de o usuário confirmar a conexão exclusiva. |

## 5. Modelo de domínio

**Value object `MetroTarget`**: sem mudança. `multipleDebuggers` continua vindo de `reactNative.capabilities.supportsMultipleDebuggers`, ausente vale `false`.

**Agregado `DebugSession`**: ganha o estado `AwaitingConsent`. A transição `Discovered → Failed` por alvo sem vários debuggers deixa de existir:

```mermaid
stateDiagram-v2
    [*] --> Discovered: alvo listado
    Discovered --> Connecting: URL válida e alvo com vários debuggers
    Discovered --> AwaitingConsent: URL válida e alvo sem vários debuggers
    Discovered --> Failed: URL inválida
    AwaitingConsent --> Connecting: usuário confirma
    AwaitingConsent --> Disconnected: alvo some
    Connecting --> Connected: WebSocket aberto
    Connecting --> Failed: erro ou timeout de 10 s
    Connected --> Disconnected: alvo some ou socket fecha
    Failed --> Disconnected: alvo some
    Disconnected --> [*]
```

- A URL é validada antes de aguardar: um alvo sem vários debuggers e com host não local vai para `Failed` com "host não local" (SPEC-0002 CA-01).
- Só o usuário leva uma sessão de `AwaitingConsent` para `Connecting`. Confirmar numa sessão em outro estado não muda nada e não emite evento.
- Uma sessão em `AwaitingConsent` não tem `failureReason` e não abre WebSocket.
- Eventos: nenhum novo. Como `Discovered → Connecting`, as transições para `AwaitingConsent` e dele para `Connecting` não emitem evento; a saída para `Disconnected` emite `SessionDisconnected`.
- A confirmação não passa para a sessão seguinte da mesma página. Quando o socket de uma sessão confirmada fecha e a página continua listada, a sessão nova (SPEC-0001 seção 5) começa em `AwaitingConsent`.
- **Sessão ativa**: sem mudança. Uma sessão em `AwaitingConsent` só vira ativa se o usuário a escolher (SPEC-0040), e conta como conectada só depois de `SessionConnected`.

O motivo "Exige React Native 0.85 ou mais novo…" deixa de existir.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Aguardar confirmação | Página listada sem vários debuggers e sem sessão viva | Cria a sessão em `AwaitingConsent`; nenhum WebSocket é aberto |
| Conectar mesmo assim | Usuário, em sessão `AwaitingConsent` | `Connecting` e o mesmo handshake da SPEC-0002 (`Origin` local, timeout de 10 s) |
| Perder o app para outro debugger | Socket da sessão confirmada fecha | `SessionDisconnected` (SPEC-0002 CA-08); a sessão nova da página fica em `AwaitingConsent` |
| Encerrar sem conectar | Página em `AwaitingConsent` sai da lista | `SessionDisconnected` |

## 7. Contratos externos

- Porta `MetroGateway`: sem mudança (`list()` e `connect(url)`).
- O handshake, o `Origin` e a lista proibida de métodos CDP são os da SPEC-0002 seção 7, também na conexão exclusiva.
- No React Native 0.79.6, `ReactNativeApplication.enable` existe, então plataforma e versão aparecem (SPEC-0026). `Network.enable` só funciona com a flag `fuseboxNetworkInspectionEnabled`, desligada por padrão; sem ela, vale a seção 3.

## 8. Interface

- Status pill da sessão em `AwaitingConsent`: "Aguardando", na cor de aviso do tema.
- Onde hoje aparece o motivo da falha (detalhes do app ativo no rodapé e linha do app no seletor da SPEC-0040), a sessão em `AwaitingConsent` mostra, na cor de texto secundário:
  "Este app aceita um debugger por vez (React Native abaixo de 0.85). Conectar fecha o React Native DevTools ou o VS Code, se estiver aberto. Abrir um deles depois desconecta o Rask."
- Logo abaixo, o botão "Conectar mesmo assim". Clicar leva a sessão para `Connecting` ("Conectando"), e o texto e o botão somem.
- Menu recolhido (SPEC-0039): a dica do ícone é "{nome} · Aguardando". O botão fica no seletor, que abre nos dois modos.
- O botão não aparece em nenhum outro estado.
- Estado vazio: sem mudança.

## 9. Requisitos não funcionais

- Nenhum WebSocket é aberto para uma página sem `supportsMultipleDebuggers` antes do clique.
- Do clique ao `SessionConnected`: abaixo de 1 s com Metro e app locais.
- Depois que outro debugger fecha o socket, o Rask não abre nenhuma conexão nova àquela página sem outro clique.

## 10. Critérios de aceite

- **CA-01** — Dada uma página sem `supportsMultipleDebuggers` e com URL local, quando a lista é lida, então a sessão vai para `AwaitingConsent`, sem `failureReason`, e nenhum WebSocket é aberto.
- **CA-02** — Dada uma página sem `supportsMultipleDebuggers` e com URL de host não local, quando a lista é lida, então a sessão vai para `Failed` com "host não local".
- **CA-03** — Dada uma sessão em `AwaitingConsent`, quando o usuário confirma, então o WebSocket abre com `Origin` local e a sessão vai para `Connected`.
- **CA-04** — Dada uma sessão conectada por confirmação, quando o Metro fecha o socket e a página continua listada, então ela vai para `Disconnected`, a sessão nova da página fica em `AwaitingConsent` e, depois de mais três leituras da lista, nenhum WebSocket novo foi aberto.
- **CA-05** — Dada uma sessão em `AwaitingConsent`, quando a página sai da lista, então ela vai para `Disconnected`.
- **CA-06** — Dada uma sessão em `Connecting`, `Connected`, `Failed` ou `Disconnected`, quando chega a confirmação, então o estado não muda e nenhum evento é emitido.
- **CA-07** — Dada uma sessão em `AwaitingConsent`, então o pill mostra "Aguardando" e aparecem o texto da seção 8 e o botão "Conectar mesmo assim"; dada uma sessão em qualquer outro estado, então o botão não aparece.
- **CA-08** — Dado um ciclo completo de uma sessão confirmada (confirmar, conectar, ler os metadados, desconectar), então nenhum método da lista proibida da SPEC-0002 foi recebido pelo app nem passou pelo canal.
