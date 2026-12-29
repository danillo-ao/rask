# Convenções

## Idioma

| Onde | Idioma |
|---|---|
| Specs, ADRs, docs, commits, PRs | Português do Brasil |
| Identificadores, comentários de código, mensagens de log técnico | Inglês |
| Textos da interface do Rask | Português do Brasil (internacionalização fica para spec futura) |

O [glossário](../domain/ubiquitous-language.md) liga cada termo em português ao nome usado no código. Não invente sinônimos: se o glossário diz `DebugSession`, não existe `Session`, `DebugTarget` ou `Connection` com o mesmo significado.

## Branches

| Prefixo | Uso |
|---|---|
| `spec/NNNN-slug` | Escrever uma spec nova (só arquivos em `specs/` e `docs/`) |
| `feat/NNNN-slug` | Implementar uma spec aprovada |
| `fix/slug` | Corrigir código que diverge da spec |
| `chore/slug` | Build, CI, dependências, tooling |
| `docs/slug` | Documentação fora de specs/ADRs |

## Commits

[Conventional Commits](https://www.conventionalcommits.org/pt-br/) com o escopo igual ao bounded context e a spec entre colchetes quando houver:

```
feat(network): lista transações HTTP em tempo real [SPEC-0004]
fix(session): desconecta quando a página some da lista do Metro [SPEC-0001]
spec(console): propõe filtro por origem salvo entre aberturas [SPEC-0041]
chore(ci): roda testes de integração no macOS
```

Escopos válidos: `session`, `console`, `network`, `cpu`, `memory`, `update`, `shared`, `app` (composição/shell), `ci`, `docs`.

## Pull requests

- Um PR de spec não contém código. Um PR de código não cria nem altera specs (pode mudar o `Status`).
- A descrição lista as specs e os critérios de aceite cobertos.
- O PR que torna o último CA de uma spec verde muda o status dela para `Implementada`.

## Código Rust (app)

- `cargo clippy --all-targets -- -D warnings` sem avisos e `cargo fmt` sem diferenças (`rustfmt.toml` do app). Zero warnings na `main`.
- `unsafe` proibido (`unsafe_code = "forbid"`).
- Imutabilidade por padrão: value objects e eventos são `struct`/`enum` com `Clone`, `Debug` e `PartialEq`; estado mutável só dentro de agregados e serviços de aplicação, atrás de `Mutex` que nunca atravessa um `.await`.
- Erros esperados do domínio são valores (`Result`, `Option`, `enum` de resultado). `panic!`/`expect` ficam para invariantes de programação (ex.: mutex envenenado).
- Nada de `println!` no app; a única saída é a falha de inicialização em `bootstrap::run`.
- As regras de importação entre camadas e contextos ([clean-architecture.md](../architecture/clean-architecture.md#regra-de-dependência)) são verificadas na revisão; um lint de CI fica para spec futura.

## Testes

| Camada | Tipo | Dependências |
|---|---|---|
| domain | Unitário (`#[cfg(test)]` no próprio arquivo) | Nenhuma |
| application | Integração em `tests/` | Metro falso em processo (`tests/support`), com `/json/list` e o WebSocket CDP reais; portas com fakes escritos à mão, sem framework de mock |
| infrastructure | Integração em `tests/` | Metro falso. Conferência contra um app React Native 0.85+ e um abaixo de 0.85 (conexão exclusiva) rodando de verdade (qualquer projeto, sem mudança nele) é manual, antes de cada release. No app abaixo de 0.83, a rede vem pelo gancho de XMLHttpRequest ([SPEC-0042](../../specs/SPEC-0042-network-capture-by-xhr-hook.md)): conferir requisições de `fetch` e axios, corpo JSON e binário, e que o app segue normal depois que outro debugger assume |
| presentation | Unitário das funções puras de formatação e rótulos | Nenhuma (`egui` não tem widget tests; a UI é conferida a olho) |

- O nome do teste começa com o id do critério de aceite: `fn spec_0004_ca_03_exibe_status_500_em_vermelho()`.
- Teste que depende de tempo usa intervalos curtos injetados (`discovery_interval`, `poll_interval`, `handshake_timeout`) e espera por condição (`wait_until`), nunca `sleep` fixo para sincronizar.
- O repositório não tem app React Native de exemplo. A conferência manual usa qualquer app em debug com o Metro em `localhost:8081`: abrir o Rask, ver o app aparecer, gerar logs, requisições e uma gravação de CPU, forçar um GC e fechar o app.

## Release

A release é feita localmente com `make release` (`scripts/release.sh`), sem CI:

1. Suba a versão em `apps/rask/Cargo.toml` e rode `cargo check` em `apps/rask` para atualizar o `Cargo.lock`. Faça o merge na `main`.
2. Faça a conferência manual contra um app React Native rodando de verdade (seção Testes).
3. Na `main` limpa e igual a `origin/main`, com `gh auth login` feito, rode `make release` com `RASK_SIGN_IDENTITY` e `RASK_NOTARY_PROFILE` definidos: toda release sai assinada com Developer ID e notarizada ([ADR-0005](../adr/0005-distribuicao-sem-app-sandbox.md), [ADR-0017](../adr/0017-release-so-assinada-e-notarizada.md)).

O script gera o instalável `Rask-<versão>.dmg` em `apps/rask/target/dist/`, cria e envia a tag anotada `v<versão>` e publica a release no GitHub com o `.dmg` e notas a partir dos commits. Com a release publicada, aponta o link de download do `README.md` para ela, commita e envia para a `main`. Ele para sem criar nada se faltar uma das duas variáveis, se a tag já existir ou se a árvore não estiver limpa antes ou depois da build.
