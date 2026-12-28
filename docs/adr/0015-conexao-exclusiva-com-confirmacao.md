# ADR-0015 — Conexão exclusiva, com confirmação, a apps de um debugger só

| Campo | Valor |
|---|---|
| Status | Aceita |
| Data | 2026-12-28 |
| Substitui | — |
| Altera | [ADR-0014](0014-descoberta-pelo-metro-e-cdp-do-hermes.md) (terceiro item da Decisão e a alternativa "Conectar também a páginas sem multi-debugger") |

## Contexto

O [ADR-0014](0014-descoberta-pelo-metro-e-cdp-do-hermes.md) decidiu que o Rask só se conecta a páginas com `supportsMultipleDebuggers`, o que na prática exige React Native 0.85 ou mais novo. Projetos em versões anteriores, como um app em 0.79.6, ficam sem o Rask.

No 0.79.6, o proxy do Metro aceita um debugger por página e fecha o anterior quando outro conecta (`Device.handleDebuggerConnection` em `@react-native/dev-middleware`). Ele não informa se já há um debugger conectado. Os domínios que o Rask usa existem nessa versão: `Runtime`, `Profiler`, `HeapProfiler.collectGarbage` e `ReactNativeApplication`. `Network` existe, mas fica desligado sem a flag `fuseboxNetworkInspectionEnabled`, o que o ADR-0014 já previa.

## Decisão

- Páginas com `supportsMultipleDebuggers` continuam conectando sozinhas.
- Páginas sem a capability não falham mais. Elas aguardam o usuário confirmar uma **conexão exclusiva**, que fecha o debugger aberto e é fechada pelo próximo que conectar ([SPEC-0041](../../specs/SPEC-0041-exclusive-connection-on-confirmation.md)).
- A confirmação vale para uma sessão. Depois que o socket cai, o Rask não reconecta sozinho, para não ficar disputando o app com o React Native DevTools.
- O resto do ADR-0014 vale como está, inclusive a lista proibida de métodos CDP.

A invariante do `CLAUDE.md` passa a ser: "O Rask só conecta sozinho a alvos que anunciam `supportsMultipleDebuggers`. Nos demais, só conecta depois que o usuário confirma, na própria sessão, que isso fecha o debugger aberto, e nunca reconecta sozinho."

## Alternativas consideradas

| Alternativa | Por que não |
|---|---|
| Manter a exigência de 0.85 | Deixa de fora projetos que não podem atualizar o React Native agora |
| Conectar sozinho a qualquer página | Fecharia o debugger do desenvolvedor sem aviso, e a reconexão automática disputaria o app com o React Native DevTools a cada segundo |
| Lembrar a confirmação por app | Mesmo problema de disputa: depois que o DevTools assume, o Rask reconectaria sozinho |
| Detectar se já há debugger conectado antes de conectar | O proxy não expõe isso |

## Consequências

- O Rask passa a funcionar com React Native abaixo de 0.85 (conferido no código do 0.79.6), com Hermes e o inspetor moderno. Console, CPU e memória funcionam; network continua indisponível abaixo de 0.83.
- Nesses apps, o Rask e o React Native DevTools (ou o VS Code) não ficam abertos ao mesmo tempo: quem conecta por último fica com o app.
- README, visão do produto e convenções de teste, que citam "0.85+", são atualizados junto com a implementação.
