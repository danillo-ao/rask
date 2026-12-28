# SPEC-0030 — Contagem por nível no console

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Console |
| Criada em | 2026-12-28 |
| Depende de | SPEC-0003 |
| Altera | SPEC-0003 (seção 8) |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Para mudar comportamento, crie uma spec nova. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

O console da [SPEC-0003](SPEC-0003-debug-console.md) filtra por nível mínimo. Sem contagens, o usuário não sabe se há avisos ou erros sem rolar a lista.

## 2. Objetivo

A barra do console mostra um chip por nível com quantas entradas a sessão tem nele; clicar num chip define o nível mínimo. A barra de status do console diz quantas entradas e quantos erros existem.

## 3. Fora de escopo

- Contagem por origem ou por texto.
- Agrupar a lista por qualquer campo.

## 4. Termos novos

Nenhum. Usa: Nível de log, Entrada de log.

## 5. Modelo de domínio

Altera o agregado `ConsoleLog` da SPEC-0003:

- `levelCount(level)`: quantas entradas retidas têm aquele nível.
- Invariantes: a soma das contagens é igual ao número de entradas retidas; uma entrada descartada pelo limite sai da contagem do nível dela; limpar zera todas as contagens.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Contar | `LogEntryAppended`, descarte ou `ConsoleCleared` | Contagens atualizadas no mesmo passo |
| Escolher nível | Usuário clica num chip | Define o nível mínimo do filtro |

## 7. Contratos externos

Nenhum.

## 8. Interface

- Barra: chips "Tudo", "Log N", "Info N", "Warn N" e "Error N"; o chip do nível mínimo atual fica marcado. Warn e Error usam as cores de aviso e erro do tema.
- Barra de status do console: "N entradas · M erros", com separador de milhar.

## 9. Requisitos não funcionais

- Contar não percorre o buffer: as contagens são mantidas a cada entrada.

## 10. Critérios de aceite

- **CA-01** — Dadas entradas `Debug`, `Log`, `Log`, `Error` e `Warning`, então as contagens são Debug 1, Log 2, Info 0, Warning 1 e Error 1.
- **CA-02** — Dado um buffer cheio, quando uma entrada `Error` é descartada, então a contagem de `Error` cai e a soma continua igual ao total retido.
- **CA-03** — Dado "Limpar", então todas as contagens ficam em zero.
- **CA-04** — Dada a sessão ativa, então a visão do console traz a contagem de cada nível.
- **CA-05** — Dadas 1 204 entradas, 9 delas de erro, então a barra de status mostra "1.204 entradas · 9 erros".
