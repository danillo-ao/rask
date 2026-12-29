# SPEC-0047 — Período de amostragem padrão

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | CPU Profiler |
| Criada em | 2026-12-28 |
| Depende de | 0005, 0044 |
| Altera | SPEC-0005 (seção 5: o período inicial de uma sessão deixa de ser sempre `medium`) |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Para mudar comportamento, crie uma spec nova. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

Na SPEC-0005 toda sessão começa com o período `medium` (250 µs). Quem sempre grava em Alta, para ver funções curtas, ou em Baixa, para pesar menos no app, precisa trocar o seletor a cada app ou sessão nova. Com a aba Configurações ([SPEC-0044](SPEC-0044-settings-tab-and-metro-port.md)), o período inicial vira uma escolha do usuário.

## 2. Objetivo

Configurações › CPU tem "Período de amostragem", com as três opções da SPEC-0005. Toda sessão nova começa com esse período. O seletor da tela de CPU continua trocando o período só daquela sessão, e sessões já abertas não mudam quando o padrão muda.

## 3. Fora de escopo

- Períodos fora dos três da SPEC-0005.
- Aplicar o padrão novo às sessões já abertas.
- Lembrar o período escolhido no seletor da tela de CPU.
- Mudar a duração máxima da gravação (5 min).

## 4. Termos novos

Nenhum.

## 5. Modelo de domínio

`SamplingPeriod` não muda. O período inicial da gravação de uma sessão nova passa a ser o padrão em vigor quando a sessão aparece. Sem preferência gravada, ou com valor desconhecido, o padrão é `medium`.

As invariantes da SPEC-0005 continuam valendo; o período de uma sessão só muda em `idle`, `ready` ou `failed`. Mudar o padrão não toca em nenhuma sessão existente.

Nenhum evento de domínio.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Trocar o padrão | Usuário escolhe um período em Configurações › CPU | Grava o padrão; só as sessões que aparecerem depois começam com ele |
| Sessão nova | Uma sessão aparece | Sua gravação começa em `idle` com o padrão em vigor |
| Abrir o Rask | Inicialização | Lê o padrão gravado; sem ele, `medium` |

## 7. Contratos externos

Só o sistema de arquivos local, no `preferences.json` da SPEC-0044:

- `{"cpu": {"sampling_period": "low" | "medium" | "high"}}`.
- Gravação e leitura com as regras da SPEC-0044. Ausente ou desconhecido vale `"medium"`, sem mensagem.

O CDP não muda: o período continua sendo aplicado por `Profiler.setSamplingInterval` ao gravar (SPEC-0005).

## 8. Interface

**Configurações, bloco "CPU"**, linha "Período de amostragem": controle segmentado "Baixa (1 ms)" | "Média (250 µs)" | "Alta (50 µs)", com a explicação "Período com que cada app novo começa. Um período mais curto mostra funções rápidas e pesa mais no app."

A tela de CPU não muda.

## 9. Requisitos não funcionais

Os da SPEC-0005.

## 10. Critérios de aceite

- **CA-01** — Dado um `preferences.json` ausente ou com `cpu.sampling_period` `"xyz"`, quando o Rask abre, então o padrão é `medium`; com `"high"`, é `high`.
- **CA-02** — Dado o padrão `high`, quando uma sessão nova conecta e o usuário clica Gravar sem mexer no seletor, então `Profiler.setSamplingInterval` é chamado com `interval = 50`.
- **CA-03** — Dada uma sessão aberta com `medium`, quando o padrão muda para `low`, então essa sessão continua em `medium` e uma sessão que aparece depois começa em `low`.
- **CA-04** — Dado o padrão `low`, quando o usuário troca o período de uma sessão na tela de CPU para `high`, então o padrão em Configurações continua `low` e o arquivo não muda.
