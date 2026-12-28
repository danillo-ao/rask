# ADR-0006 — Clean Architecture organizada por bounded context

| Campo | Valor |
|---|---|
| Status | Proposta |
| Data | 2026-12-18 |
| Substitui | — |

## Contexto

O Rask tem ferramentas quase independentes (console, network, CPU e memória) que compartilham só o ciclo de vida da sessão. O CDP do Hermes e o proxy do Metro são de terceiros e mudam entre versões do React Native; eles não podem vazar para as regras do produto.

## Decisão

- O código é dividido primeiro por **bounded context** (`contexts/<nome>/`) e, dentro de cada um, pelas camadas `domain`, `application`, `infrastructure`, `presentation`.
- A regra de dependência aponta para dentro. O domínio é Rust puro.
- Cada contexto expõe apenas `public.rs` (eventos publicados e read models). Contextos se comunicam por eventos num barramento em memória.
- Tipos do `package:vm_service` ficam em adaptadores de infraestrutura (anticorruption layer) de cada contexto.
- Detalhes em [docs/architecture/clean-architecture.md](../architecture/clean-architecture.md).

## Alternativas consideradas

| Alternativa | Por que não |
|---|---|
| Camadas globais (`lib/domain`, `lib/data`, `lib/ui`) | Junta contextos sem relação na mesma pasta e incentiva acoplamento entre eles |
| Um crate por contexto | Isolamento mais forte, mas custo de manutenção alto antes de existir código. Pode ser adotado depois com ADR nova |
| Usar os tipos do `vm_service` direto no domínio | Acopla regras de produto a um protocolo de terceiros |

## Consequências

- Uma funcionalidade nova fica quase toda dentro de um único diretório.
- Há tradução explícita entre tipos do CDP e do domínio: mais código de mapeamento, em troca de domínio testável sem app rodando.
- As regras de importação precisam de verificação automática no CI; sem isso, a arquitetura se degrada.
