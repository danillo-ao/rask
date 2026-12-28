# SPEC-0043 — Um alvo por app: só a página principal do Metro

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Session |
| Criada em | 2026-12-28 |
| Depende de | SPEC-0001, SPEC-0041 |
| Altera | SPEC-0001 (seções 5, 6 e 7 e CA-02) |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Para mudar comportamento, crie uma spec nova. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

A SPEC-0001 transforma em alvo cada página de `/json/list` que tem `webSocketDebuggerUrl`. Um app nem sempre tem uma página só. Bibliotecas que criam um segundo runtime Hermes e o registram no inspetor também aparecem na lista. É o caso do runtime "UI" do `react-native-worklets`, usado pelo `react-native-reanimated` 4. Num app em React Native 0.79.6, com um único Metro, a lista traz:

| `id` | `description` | `nativePageReloads` |
|---|---|---|
| `{dispositivo}-1` | `React Native Bridgeless [C++ connection]` | `true` |
| `{dispositivo}-2` | `UI [C++ connection]` | `false` |

As duas páginas têm o mesmo `title`, `appId` e `deviceName`. O Rask abre uma sessão para cada uma, e o mesmo app aparece duas vezes no menu lateral e no seletor (SPEC-0040). Quando o app reinicia, ficam duas sessões "Encerrada". A sessão do runtime "UI" não serve para nada: ela não tem React Native, rede nem metadados do app (SPEC-0026). Num app sem `supportsMultipleDebuggers`, confirmar a conexão nela (SPEC-0041) fecha o debugger do desenvolvedor sem ganho nenhum.

O React Native DevTools resolve isso ao abrir o debugger. `openDebuggerMiddleware`, em `@react-native/dev-middleware`, ignora toda página que não anuncia `nativePageReloads`. A exceção é a página sintética que o Metro cria para apps na arquitetura antiga. Esta spec adota a mesma regra para escolher os alvos do Rask.

## 2. Objetivo

Cada app em execução aparece no Rask como uma única sessão: a da página principal, a mesma que o React Native DevTools abriria. Runtimes secundários registrados por bibliotecas não viram sessão, não aparecem no menu nem no seletor e não deixam sessões encerradas para trás.

## 3. Fora de escopo

- Inspecionar runtimes secundários, como o runtime "UI" do `react-native-worklets`.
- Juntar ou limpar as sessões encerradas de execuções anteriores do mesmo app: a retenção continua a da SPEC-0002.
- Deixar o usuário escolher outra página do mesmo app.
- Apps sem a página sintética e sem `nativePageReloads`, como Metro anterior ao campo `reactNative`: o React Native DevTools também não os abre.

## 4. Termos novos

| Termo | Nome no código | Definição |
|---|---|---|
| Página sintética | — | Página de id `-1` e título `React Native Experimental (Improved Chrome Reloads)` que o Metro lista para apps na arquitetura antiga e que segue o app entre reloads. |

A definição de **Alvo do Metro** no glossário passa a ser: "A página principal de um app em `/json/list`, com URL de debugger: a que anuncia `nativePageReloads` ou a página sintética."

## 5. Modelo de domínio

**Value object `MetroTarget`**: campos sem mudança. Muda apenas quais páginas viram alvo:

- Vem de cada página de `/json/list` que tem `webSocketDebuggerUrl` **e** que:
  - anuncia `reactNative.capabilities.nativePageReloads = true`, **ou**
  - tem o `title` `React Native Experimental (Improved Chrome Reloads)` (página sintética).
- As demais páginas são ignoradas, como se não estivessem na lista.
- A regra é aplicada na fronteira, ao ler `/json/list` (anticorruption layer). O domínio continua recebendo só `MetroTarget`.

**Sessões por página**: sem mudança (SPEC-0001 seção 5). Uma página ignorada não abre sessão. Para a sessão de uma página que deixa de ser alvo, vale "Encerrar sessão".

Eventos: nenhum novo.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Ler a lista | Timer, a cada 1 s | `GET /json/list`; só as páginas principais viram alvo; atualiza `MetroStatus` |
| Ignorar runtime secundário | Página listada sem `nativePageReloads` e sem o título da página sintética | Nenhum alvo e nenhuma sessão |

Os demais casos de uso da SPEC-0001 e da SPEC-0041 não mudam.

## 7. Contratos externos

- `GET http://localhost:8081/json/list`: sem mudança no pedido.
- Campos lidos de cada página: os da SPEC-0001, mais `reactNative.capabilities.nativePageReloads`.
- A regra é a de `openDebuggerMiddleware` em `@react-native/dev-middleware` 0.79.6: `title === "React Native Experimental (Improved Chrome Reloads)" || reactNative.capabilities.nativePageReloads === true`.

## 8. Interface

- Um app com runtime secundário aparece uma vez no menu lateral, no menu recolhido (SPEC-0039) e no seletor (SPEC-0040), com o status da página principal.
- Num app sem `supportsMultipleDebuggers`, aparece uma única sessão "Aguardando" (SPEC-0041).
- Estado vazio: sem mudança. Uma lista que só tem páginas ignoradas mostra o estado vazio da SPEC-0001 seção 8.

## 9. Requisitos não funcionais

- Sem mudança de latência: a regra é avaliada na mesma leitura da lista.
- Nenhum WebSocket é aberto para uma página ignorada.

## 10. Critérios de aceite

- **CA-01** — Dada uma resposta com duas páginas do mesmo app, uma com `nativePageReloads = true` e outra com `nativePageReloads = false`, quando a lista é lida, então só a primeira vira alvo.
- **CA-02** — Dada uma resposta com uma página sem `reactNative`, uma com `reactNative.capabilities` sem `nativePageReloads` e a página sintética sem capabilities, quando a lista é lida, então só a página sintética vira alvo.
- **CA-03** — Dado o Metro listando a página principal de um app sem `supportsMultipleDebuggers` e a página "UI" do mesmo app, quando a lista é lida quatro vezes, então existe uma única sessão, a da página principal, em `AwaitingConsent`, e nenhum WebSocket foi aberto.
- **CA-04** — Dado o Metro listando a página principal de um app com `supportsMultipleDebuggers` e a página "UI" do mesmo app, quando a lista é lida, então só a sessão da página principal conecta, e nenhum WebSocket é aberto para a página "UI".
- **CA-05** (substitui a SPEC-0001 CA-02) — Dada uma resposta com três páginas com `nativePageReloads = true`, uma completa, uma sem `appId` e sem `supportsMultipleDebuggers` e uma sem URL de debugger, então viram dois alvos, o segundo com o `appId` tirado de `description` e `multipleDebuggers = false`, e a terceira é ignorada.
