# SPEC-0011 — Objetos expansíveis no console

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Console |
| Criada em | 2026-12-28 |
| Depende de | SPEC-0003 |
| Altera | SPEC-0003 (seção 5) |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

O console da [SPEC-0003](SPEC-0003-debug-console.md) transforma cada argumento em texto. Um `console.log("pedido", pedido)` perde o objeto: o desenvolvedor vê só uma prévia curta e não consegue abrir os campos, como faz no React Native DevTools.

## 2. Objetivo

Argumentos que são objetos JavaScript viram detalhes estruturados na entrada. Cada objeto pode ser expandido campo a campo, sob demanda, enquanto o app ainda o mantém vivo. O usuário copia a entrada com os detalhes em JSON.

## 3. Fora de escopo

- Expandir objetos de entradas antigas depois que o app os liberou: mostra "objeto não está mais disponível".
- Editar valores.
- Mostrar o protótipo (`__proto__`) e propriedades herdadas.

## 4. Termos novos

| Termo | Nome no código | Definição |
|---|---|---|
| Valor estruturado | `StructuredValue` | Árvore de pares nome/valor: texto, objeto expansível (`objectId` e prévia) ou lista de campos. |

## 5. Modelo de domínio

Altera a SPEC-0003, seção 5:

- `LogEntry.details: StructuredValue?` existe quando algum argumento tem `objectId`. É uma lista de campos indexados por posição (`"0"`, `"1"`, …): argumentos com `objectId` viram `Object { id, preview }`; os demais, `Text`.
- Uma expansão por `objectId` e por sessão: `Loading`, `Loaded(campos)`, `Unavailable` ou `Failed(motivo)`.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Expandir objeto | Usuário abre um valor com `objectId` | `Runtime.getProperties`; guarda os campos |
| Copiar entrada | Usuário | Mensagem e detalhes em JSON na área de transferência |

## 7. Contratos externos

- `Runtime.getProperties` com `objectId`, `ownProperties: true` e `generatePreview: true`, timeout de 5 s.
- Cada item de `result` vira um campo: `__proto__` é ignorado; acessor sem `value` vira `(getter)`; o valor vira texto ou objeto expansível como na SPEC-0003.
- Erro de protocolo (objeto liberado, `Could not find object`) vira `Unavailable`; timeout ou canal fechado vira `Failed`.
- As avaliações e os objetos ficam no `objectGroup` `rask`, que o Rask nunca libera durante a sessão.

## 8. Interface

- Entrada com detalhes mostra um disclosure; ao abrir, a árvore de campos com objetos expansíveis.
- Objeto liberado mostra "objeto não está mais disponível", sem erro.
- Botão "Copiar" na entrada selecionada.

## 9. Requisitos não funcionais

- Expandir não bloqueia a interface; o resultado aparece quando chega.

## 10. Critérios de aceite

- **CA-01** — Dado `console.log("user", {id: 7, n: "x"})`, então a mensagem é `user {id: 7, n: "x"}` e o segundo campo dos detalhes é um objeto expansível com essa prévia; um log só de texto não tem detalhes.
- **CA-02** — Dadas as propriedades `a = 1`, `b` (getter) e `__proto__`, então os campos são `a: 1` e `b: (getter)`.
- **CA-03** — Dado um objeto expandido, então `Runtime.getProperties` é chamado com `ownProperties: true` e os campos aparecem.
- **CA-04** — Dado um objeto que o app já liberou, então a expansão fica `Unavailable` e o console continua funcionando.
- **CA-05** — Dado "Copiar" numa entrada com detalhes `{user: "a"}`, então o JSON copiado tem `{"user": "a"}`.
