# ADR-0005 — Distribuição fora da Mac App Store, sem App Sandbox

| Campo | Valor |
|---|---|
| Status | Proposta |
| Data | 2026-12-18 |
| Substitui | — |

## Contexto

Com App Sandbox ligado, o diretório `~/Library/Application Support` do Rask é redirecionado para `~/Library/Containers/<bundle-id>/Data/...`, e o sandbox restringe abrir conexões arbitrárias, como o WebSocket do Metro, e chamar as ferramentas do macOS que a atualização usa. Apps da Mac App Store são obrigados a usar App Sandbox.

## Decisão

- O Rask é distribuído **fora da Mac App Store**, como `.dmg` assinado com **Developer ID** e **notarizado** pela Apple.
- O entitlement `com.apple.security.app-sandbox` fica **desligado**. Hardened Runtime fica **ligado**.

## Alternativas consideradas

| Alternativa | Por que não |
|---|---|
| Mac App Store com sandbox | Quebra o arquivo de descoberta e adiciona revisão da Apple a cada versão |

## Consequências

- Gatekeeper aceita o app normalmente por causa da notarização.
- Atualizações automáticas precisam de mecanismo próprio (ex.: Sparkle), a ser decidido em ADR futura.
- O Rask roda com as permissões do usuário; a disciplina de segurança do [overview](../architecture/overview.md#fronteiras-de-confiança) é obrigatória.
