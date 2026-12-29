# Architecture Decision Records

ADRs registram decisões de arquitetura com contexto, alternativas e consequências. Seguem a mesma regra das specs: **depois de mescladas na `main`, só o status muda.** Rever uma decisão é escrever uma ADR nova com `Substitui: ADR-NNNN` e mudar o status da antiga para `Substituída por ADR-NNNN`.

Status possíveis: `Proposta`, `Aceita`, `Rejeitada`, `Substituída por ADR-NNNN`.

Formato do arquivo: `docs/adr/NNNN-slug.md`, com as seções Contexto, Decisão, Alternativas consideradas e Consequências.

## Índice

| ADR | Título | Status |
|---|---|---|
| [0001](0001-spec-driven-development-com-specs-imutaveis.md) | Spec Driven Development com specs imutáveis | Proposta |
| [0005](0005-distribuicao-sem-app-sandbox.md) | Distribuição fora da Mac App Store, sem App Sandbox | Proposta |
| [0006](0006-clean-architecture-por-bounded-context.md) | Clean Architecture organizada por bounded context | Proposta |
| [0007](0007-rask-app-em-rust.md) | Rask.app em Rust | Aceita |
| [0008](0008-icones-hugeicons.md) | Ícones do Hugeicons | Aceita |
| [0009](0009-skills-de-design-para-front-end.md) | Skills de design obrigatórias no front-end | Aceita |
| [0010](0010-artefato-de-referencia-do-front-end.md) | Artefato de referência obrigatório no front-end | Aceita |
| [0011](0011-graficos-ao-vivo-movimento-continuo-e-fade-lateral.md) | Gráficos ao vivo: movimento contínuo e fade nas laterais | Aceita |
| [0012](0012-sistema-visual-bancada.md) | Sistema visual "Bancada" | Proposta |
| [0013](0013-atualizacao-pelas-releases-do-github.md) | Atualização automática pelas releases do GitHub | Aceita |
| [0014](0014-descoberta-pelo-metro-e-cdp-do-hermes.md) | Descoberta pelo Metro e CDP do Hermes | Aceita |
| [0015](0015-conexao-exclusiva-com-confirmacao.md) | Conexão exclusiva, com confirmação, a apps de um debugger só | Aceita |
| [0016](0016-gancho-de-xmlhttprequest.md) | Gancho de XMLHttpRequest quando o app não tem o domínio Network | Aceita |
| [0017](0017-release-so-assinada-e-notarizada.md) | Release só sai assinada e notarizada | Aceita |

Os números 0002 a 0004 eram decisões só do Flask (stack Flutter, descoberta pelo DAP e bridge do VS Code) e não existem no Rask; os demais mantêm o número que tinham lá.
