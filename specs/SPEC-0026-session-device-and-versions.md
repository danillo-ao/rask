# SPEC-0026 — Dispositivo e versões da sessão

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Session |
| Criada em | 2026-12-28 |
| Depende de | SPEC-0001, SPEC-0002 |
| Altera | SPEC-0001 (seções 5, 7.3 e 7.4), SPEC-0002 (seção 8) |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Para mudar comportamento, crie uma spec nova. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

Com dois apps iguais em dispositivos diferentes (um emulador Android e um simulador iOS, por exemplo), o usuário precisa distinguir as sessões. O Metro já informa o dispositivo e o id do app na lista; o próprio app informa plataforma e versão do React Native pelo domínio `ReactNativeApplication` do CDP.

## 2. Objetivo

Cada sessão mostra o dispositivo e a plataforma, ou o id do app quando o dispositivo falta. A barra de status mostra a versão do React Native da sessão ativa ao lado da versão do Rask.

## 3. Fora de escopo

- Versão do sistema operacional do dispositivo: nem o Metro nem o CDP a informam.
- Versão do Hermes.
- Trocar o dispositivo de uma sessão.

## 4. Termos novos

| Termo | Nome no código | Definição |
|---|---|---|
| Alvo da sessão | `SessionTarget` | Dispositivo, id do app, plataforma e versão do React Native de uma sessão. |

## 5. Modelo de domínio

**Value object `SessionTarget`**: `deviceName?`, `appId?` (bundle id ou package name), `platform?` (`android` ou `ios`), `reactNativeVersion?` (`0.85.1`, ou `0.86.0-rc.2` com pré-lançamento).

- Invariantes: cada campo é preenchido no máximo uma vez por sessão; valores vazios ou só espaços viram ausentes.
- Evento: `TargetResolved(sessionId, target)`, emitido na descoberta, quando o Metro trouxe dispositivo ou id, e de novo quando os metadados do app chegam.
- O nome da sessão é o `title` da página; vazio, vira o id da página.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Ler a lista | Descoberta (SPEC-0001) | `deviceName` e `appId` do alvo do Metro |
| Ler os metadados | Depois de `SessionConnected` | `platform` e `reactNativeVersion` do app |

## 7. Contratos externos

- `/json/list` (SPEC-0001): `deviceName`, `appId` e, na falta dele, `description`.
- `ReactNativeApplication.enable`, timeout de 5 s; o app responde com o evento `ReactNativeApplication.metadataUpdated`, do qual se lê `platform` e `reactNativeVersion`. A versão vem como texto ou como `{major, minor, patch, prerelease}`.
- Sem resposta ou com erro, os campos ficam ausentes, sem erro visível.

## 8. Interface

- Cartão da sessão: a linha de baixo é "dispositivo · plataforma" (por exemplo "Pixel 8 · android"); só o dispositivo quando falta a plataforma; o id do app quando falta o dispositivo; "—" sem nada. A dica sobre a linha mostra o id do app.
- Barra de status: "Rask X · React Native Y"; sem sessão ativa, só "Rask X"; versão desconhecida aparece como "—".

## 9. Requisitos não funcionais

- Os metadados nunca atrasam o `SessionConnected`: são pedidos depois dele.

## 10. Critérios de aceite

- **CA-01** — Dado um alvo com `deviceName` e `appId`, então a descoberta emite `TargetResolved` com os dois; um alvo sem eles e com `title` vazio não emite e usa o id da página como nome.
- **CA-02** — Dado o cartão de uma sessão, então mostra "Pixel 8 · android" com dispositivo e plataforma, o id do app sem dispositivo e "—" sem nada.
- **CA-03** — Dado `metadataUpdated` com `platform` e `reactNativeVersion`, então a sessão guarda os dois; um campo já preenchido não muda e valores vazios ficam ausentes.
- **CA-04** — Dada a sessão ativa, então a barra de status mostra "Rask 0.1.0 · React Native 0.85.0", "React Native —" sem versão e só "Rask 0.1.0" sem sessão.
- **CA-05** — Dado um app que não responde `ReactNativeApplication.enable`, então a sessão continua conectada e as versões ficam ausentes sem erro.
