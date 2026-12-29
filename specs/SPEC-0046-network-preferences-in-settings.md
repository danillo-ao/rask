# SPEC-0046 — Preferências de Requisições na aba Configurações

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Network |
| Criada em | 2026-12-28 |
| Depende de | 0034, 0036, 0044 |
| Altera | SPEC-0034 (seção 3: a tela geral de configurações passa a existir), SPEC-0036 (seção 8: o interruptor "Agrupar por base URL" deixa de começar sempre desligado) |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Para mudar comportamento, crie uma spec nova. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

A posição dos detalhes (SPEC-0034) já é lembrada entre aberturas, mas só muda na tela de Requisições. O interruptor "Agrupar por base URL" (SPEC-0036) começa desligado a cada abertura, e quem sempre trabalha agrupado precisa ligá-lo de novo toda vez. Com a aba Configurações ([SPEC-0044](SPEC-0044-settings-tab-and-metro-port.md)), as duas escolhas ganham um lugar fixo.

## 2. Objetivo

Configurações › Requisições mostra "Detalhes da requisição" (Embaixo ou À direita) e "Agrupar por base URL" (ligado ou desligado). Cada uma é a mesma escolha do controle que já existe na tela de Requisições: mudar num lugar muda o outro, e as duas continuam valendo nas próximas aberturas.

## 3. Fora de escopo

- Lembrar filtros, chips, busca, grupos recolhidos ou o tamanho arrastado do painel.
- Começar com a gravação de network pausada.
- Mostrar cabeçalhos sensíveis sem máscara por padrão: credenciais continuam sempre mascaradas (SPEC-0028).
- Mudar os limites de transações (2 000) e de corpo (1 MiB).

## 4. Termos novos

Nenhum.

## 5. Modelo de domínio

Nenhuma mudança no domínio do Network. "Agrupar por base URL" passa a ser uma preferência de interface com dois valores, ligado e desligado, como `DetailPlacement`.

Invariantes:

- Sem preferência gravada, ou com valor que o Rask não reconhece, "Agrupar por base URL" vale desligado.
- `DetailPlacement` continua como na SPEC-0034.
- O estado recolhido de cada grupo não é lembrado.

Nenhum evento de domínio.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Escolher a posição dos detalhes | Usuário escolhe na aba Configurações ou na tela de Requisições | Mesmo efeito da SPEC-0034, e os dois controles mostram o novo valor |
| Agrupar ou desagrupar | Usuário liga ou desliga na aba Configurações ou na barra de filtros | A tabela agrupa ou desagrupa (SPEC-0036), a escolha é gravada e os dois controles mostram o novo valor |
| Abrir o Rask | Inicialização | Lê as duas escolhas; sem elas, detalhes embaixo e sem agrupar |

## 7. Contratos externos

Só o sistema de arquivos local, no `preferences.json` das SPEC-0034 e 0044:

- `{"network": {"detail_placement": "bottom" | "right", "group_by_base_url": "on" | "off"}}`.
- Gravação e leitura com as regras da SPEC-0034 seção 7. Ausente ou desconhecido, `group_by_base_url` vale `"off"`, sem mensagem.
- Nenhum dado do app inspecionado entra no arquivo.

## 8. Interface

**Configurações, bloco "Requisições":**

- Linha "Detalhes da requisição": controle segmentado "Embaixo" | "À direita", com a explicação "Onde o painel de detalhes aparece na tela de Requisições."
- Linha "Agrupar por base URL": interruptor, com a explicação "Mostra a tabela em grupos por esquema, host e porta."

**Tela de Requisições** (altera a seção 8 da SPEC-0036): o interruptor "Agrupar por base URL" começa no valor gravado, desligado quando não há valor. O resto da SPEC-0036 não muda.

## 9. Requisitos não funcionais

Os das SPEC-0034 e 0036.

## 10. Critérios de aceite

- **CA-01** — Dado "À direita" escolhido na aba Configurações, então a tela de Requisições mostra os detalhes à direita e o arquivo é gravado como na SPEC-0034; dado "Embaixo" escolhido na tela de Requisições, então a aba mostra "Embaixo".
- **CA-02** — Dado "Agrupar por base URL" ligado na aba ou na barra de filtros, quando o Rask abre de novo, então a tabela começa agrupada e os dois controles aparecem ligados.
- **CA-03** — Dado um `preferences.json` ausente ou com `network.group_by_base_url` `"abc"`, quando o Rask abre, então o agrupamento começa desligado; com `"on"`, ligado.
- **CA-04** — Dado um arquivo com `network.detail_placement` `"right"`, quando o usuário liga o agrupamento, então o arquivo passa a ter `group_by_base_url` `"on"` e continua com `detail_placement` `"right"` e com os outros campos.
