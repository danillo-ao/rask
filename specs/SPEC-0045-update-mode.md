# SPEC-0045 — Modo de atualização

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Update |
| Criada em | 2026-12-28 |
| Depende de | 0035, 0044 |
| Altera | SPEC-0035 (seções 3, 5, 6 e 8: a busca ao abrir e a instalação deixam de ser obrigatórias) |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Para mudar comportamento, crie uma spec nova. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

A SPEC-0035 faz o Rask buscar uma versão nova a cada abertura e instalá-la sozinho, e deixou de fora "adiar ou desligar a busca ao abrir". Há quem queira decidir quando o Rask muda de versão, por exemplo no meio de uma investigação, e há quem não queira nenhuma chamada externa sem pedir: a busca no GitHub é a única que o Rask faz. Esta spec põe essa escolha no bloco "Atualizações" da aba Configurações ([SPEC-0044](SPEC-0044-settings-tab-and-metro-port.md)).

## 2. Objetivo

Em Configurações › Atualizações, o usuário escolhe um de três modos:

- **Automática**, o comportamento de hoje: busca ao abrir e instala.
- **Perguntar antes de instalar**: busca ao abrir e, se houver versão nova, avisa na aba Sobre, sem baixar nada.
- **Só quando eu pedir**: nenhuma busca sai sem um clique em "Buscar atualizações".

Fora do modo Automática, a instalação só começa quando o usuário clica "Instalar X.Y.Z".

## 3. Fora de escopo

- Pular uma versão, ou adiar o aviso ("lembrar amanhã").
- Buscar de novo periodicamente enquanto o Rask fica aberto.
- Canais de pré-release ou beta, e voltar para uma versão anterior.
- Notas da versão.
- Esconder ou desligar o botão "Buscar atualizações".

## 4. Termos novos

| Termo | Nome no código | Definição |
|---|---|---|
| Modo de atualização | `UpdateMode` | Quando o Rask busca e instala versões novas: `Automatic` (busca ao abrir e instala), `AskFirst` (busca ao abrir e espera o usuário pedir a instalação) ou `Manual` (só busca quando o usuário pede, e espera o pedido de instalação). |

## 5. Modelo de domínio

**`UpdateMode`** (value object): `Automatic`, `AskFirst` ou `Manual`. O padrão é `Automatic`.

**`Update`** ganha um estado (altera a seção 5 da SPEC-0035):

| Estado | Significado |
|---|---|
| `Available { release }` | Uma release publicada mais nova que a versão em execução foi encontrada e nada foi baixado. |

Invariantes novas ou alteradas:

- A busca ao abrir só sai em `Automatic` e `AskFirst`. Em `Manual` o estado fica `Idle` até o usuário pedir uma busca.
- Quando uma busca termina com uma release mais nova, vale o modo em vigor nesse momento: em `Automatic` segue para a instalação, como na SPEC-0035; em `AskFirst` e `Manual` o estado vira `Available { release }`.
- Em `Available`, pedir a instalação leva a `Installing` com aquela release, com as mesmas verificações de SHA-256 e assinatura da SPEC-0035.
- Trocar o modo não inicia, não cancela e não muda nenhuma busca ou instalação: passar para `Automatic` com o estado em `Available` não instala nada.
- As demais invariantes da SPEC-0035 continuam valendo: uma busca ou instalação por vez, nenhuma busca em `Unavailable` ou `ReadyToRestart`, e só se instala uma versão estritamente maior.

Nenhum evento é publicado para outros contextos.

## 6. Casos de uso

Alteram a seção 6 da SPEC-0035:

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Buscar ao abrir | Abertura do Rask, se não `Unavailable` e o modo não é `Manual` | Mesmo efeito de "Buscar atualizações" |
| Terminar a busca | Busca encontrou versão mais nova | `Automatic`: Instalar (SPEC-0035). `AskFirst` e `Manual`: `Available { release }` |
| Instalar a versão disponível | Botão "Instalar X.Y.Z" | `Installing`, e termina em `ReadyToRestart` ou `Failed`, como na SPEC-0035 |
| Trocar o modo | Usuário escolhe um modo em Configurações › Atualizações | Grava o modo, que vale a partir da próxima busca que terminar e na próxima abertura |
| Abrir o Rask | Inicialização | Lê o modo gravado antes da busca ao abrir; sem ele, `Automatic` |

## 7. Contratos externos

- Arquivo `~/Library/Application Support/Rask/preferences.json`, com as regras de gravação da SPEC-0044. O modo fica em `{"update": {"mode": "automatic" | "ask_first" | "manual"}}`. Arquivo ausente, ilegível, com JSON inválido ou com valor desconhecido vale `"automatic"`, sem mensagem.
- `ReleaseFeed` e `Installer` não mudam. Em `Manual` nenhuma requisição ao GitHub sai sem o clique do usuário.

## 8. Interface

**Configurações, bloco "Atualizações":** uma lista de três opções, cada uma com rótulo e explicação, e só uma escolhida:

| Opção | Explicação |
|---|---|
| "Automática" | "Busca ao abrir o Rask e instala a versão nova. Ela vale quando você reiniciar." |
| "Perguntar antes de instalar" | "Busca ao abrir e avisa na aba Sobre. Nada é baixado sem você pedir." |
| "Só quando eu pedir" | "O Rask só consulta o GitHub quando você clica em Buscar atualizações, na aba Sobre." |

**Aba Sobre** (altera a tabela da seção 8 da SPEC-0035), uma linha nova:

| Estado | Linha de estado | Botão |
|---|---|---|
| `Available` | "Versão X.Y.Z disponível." | "Instalar X.Y.Z" (ação principal) |

**Navegação:** em `Available`, o item "Sobre" mostra o mesmo ponto âmbar de `ReadyToRestart`. A descrição falada do item é "Sobre, versão nova disponível". Em `ReadyToRestart`, continua "Sobre, versão nova instalada".

Os outros estados e textos da SPEC-0035 não mudam.

## 9. Requisitos não funcionais

Os da SPEC-0035. Em `Manual`, abrir o Rask não faz nenhuma chamada de rede para fora da máquina.

## 10. Critérios de aceite

- **CA-01** — Dado um `preferences.json` ausente ou com `update.mode` `"xyz"`, quando o Rask abre, então o modo é `Automatic`; com `"ask_first"`, `AskFirst`; com `"manual"`, `Manual`.
- **CA-02** — Dado o modo `Manual` e um Rask instalável, quando ele abre, então o `ReleaseFeed` não é chamado e o estado é `Idle`.
- **CA-03** — Dado o modo `AskFirst`, a versão em execução 0.1.0 e uma release publicada 0.2.0, quando o Rask abre, então o `ReleaseFeed` é chamado uma vez, o estado é `Available { 0.2.0 }`, o `Installer` não é chamado, a aba Sobre mostra "Versão 0.2.0 disponível." e "Instalar 0.2.0" e o item "Sobre" mostra o ponto âmbar.
- **CA-04** — Dado o modo `Manual` e uma release publicada 0.2.0, quando o usuário clica "Buscar atualizações", então o estado é `Available { 0.2.0 }` e o `Installer` não é chamado.
- **CA-05** — Dado o estado `Available { 0.2.0 }`, quando o usuário clica "Instalar 0.2.0", então o `Installer` recebe essa release e, ao concluir, o estado é `ReadyToRestart { 0.2.0 }`; se a instalação falha, o estado é `Failed`, como na SPEC-0035.
- **CA-06** — Dado o modo `Automatic` e uma release publicada 0.2.0, quando o Rask abre, então o `Installer` recebe a release sem ação do usuário, como nos CA-05 e CA-07 da SPEC-0035.
- **CA-07** — Dado o modo `AskFirst` e o estado `Checking`, quando o usuário troca para `Automatic` antes de a busca terminar e ela encontra 0.2.0, então o `Installer` é chamado; dado o estado `Available { 0.2.0 }`, quando o usuário troca para `Automatic`, então o estado continua `Available` e o `Installer` não é chamado.
- **CA-08** — Dada a troca de modo em Configurações, então o `preferences.json` passa a ter `{"update": {"mode": "<valor>"}}`, com os outros campos preservados.
