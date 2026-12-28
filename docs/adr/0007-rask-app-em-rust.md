# ADR-0007 — Rask.app em Rust

| Campo | Valor |
|---|---|
| Status | Aceita |
| Data | 2026-12-28 |
| Substitui | — |

## Contexto

O Rask é o port do [Flask](https://github.com/danillo-ao/flask), um debugger desktop para apps Flutter escrito em Rust com `egui`, para apps React Native. É uma ferramenta de desenvolvedor que precisa ser **instalada no macOS**: um `.app` pequeno, assinado e notarizado, dentro de um `.dmg` ([ADR-0005](0005-distribuicao-sem-app-sandbox.md)). O app inspecionado é React Native, o inspetor não precisa ser; reaproveitar a base do Flask traz a arquitetura, o sistema visual e a atualização automática prontos.

## Decisão

- **Rask.app** é uma aplicação **Rust** (crate `apps/rask`), empacotada como `.app` e distribuída em `.dmg` assinado com Developer ID e notarizado.
- **Cliente CDP** próprio, em Rust (`tokio` + `tokio-tungstenite` + `serde_json`), na camada `infrastructure` do contexto Session. Ele recusa, antes de tocar no socket, todo método da lista proibida ([SPEC-0002](../../specs/SPEC-0002-debug-session-attachment.md), seção 7): um método de controle de execução não pode ser chamado por construção, e não só por convenção.
- **Interface** em **`egui`/`eframe`**, como no Flask. Como `presentation` só fala com `application`, trocar de toolkit não toca domínio nem infraestrutura.
- As specs portadas mantêm o número e o id dos critérios de aceite do Flask quando o comportamento é o mesmo (`spec_0004_ca_03_…`).

## Alternativas consideradas

| Alternativa | Por que não |
|---|---|
| App em React Native para macOS ou Electron | Um debugger de JavaScript feito em JavaScript traz o runtime inteiro para dentro de uma ferramenta que só precisa de um WebSocket e de tabelas densas |
| Plugin do React Native DevTools | Depende do frontend do Chrome DevTools e da versão do React Native; não ganha a janela própria nem o sistema visual do Flask |
| Núcleo Rust + interface SwiftUI | Duas linguagens e uma ponte FFI; fica como saída se `egui` não atender em acessibilidade ou aparência |

## Consequências

- Não existe cliente oficial do CDP em Rust: o protocolo é JSON simples, mas acompanhar as mudanças do Hermes e do React Native passa a ser nosso. Os testes de integração contra um Metro falso em processo cobrem o contrato; a verificação contra um app real é manual ([convenções](../process/conventions.md)).
- `egui` não é a UI nativa do macOS e tem suporte de acessibilidade limitado; é o principal risco da decisão.
- Correções feitas no Flask não chegam sozinhas ao Rask: os dois repositórios evoluem separados.
