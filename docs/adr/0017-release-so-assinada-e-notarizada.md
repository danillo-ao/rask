# ADR-0017 — Release só sai assinada e notarizada

| Campo | Valor |
|---|---|
| Status | Aceita |
| Data | 2026-12-28 |
| Substitui | — |
| Altera | [ADR-0013](0013-atualizacao-pelas-releases-do-github.md) (frase "O `make release` continua como está" do primeiro item da Decisão) |

## Contexto

O [ADR-0013](0013-atualizacao-pelas-releases-do-github.md) manteve o `make release` como era: o `.dmg` sai assinado e notarizado só quando `RASK_SIGN_IDENTITY` e `RASK_NOTARY_PROFILE` estão definidos, e o `scripts/release.sh` só avisa quando `RASK_SIGN_IDENTITY` está vazio.

A v0.1.1 foi a primeira release assinada com Developer ID (Team ID `FD26BM259S`) e notarizada. Pela regra de assinatura do ADR-0013 ([SPEC-0035](../../specs/SPEC-0035-about-and-self-update.md), CA-09), um Rask assinado só aceita um bundle novo assinado com o mesmo Team ID. Uma release publicada sem assinatura agora deixaria todo usuário da 0.1.1 em diante sem atualização, com "a assinatura da versão nova não confere", até sair outra release assinada.

O aviso já passou despercebido: um `make dmg` rodado num terminal sem as variáveis gerou um `.dmg` sem assinatura e terminou sem erro. Sem notarização, o Gatekeeper bloqueia a primeira abertura de quem baixa o `.dmg` pelo navegador ([ADR-0005](0005-distribuicao-sem-app-sandbox.md)).

## Decisão

- O `make release` (`scripts/release.sh`) para antes de buildar, criar a tag ou publicar qualquer coisa se `RASK_SIGN_IDENTITY` ou `RASK_NOTARY_PROFILE` estiver vazio.
- O `make dmg` continua assinando só quando as variáveis estão definidas, para builds locais sem certificado.
- O resto do ADR-0013 vale como está.

## Alternativas consideradas

| Alternativa | Por que não |
|---|---|
| Manter só o aviso | Uma release sem assinatura quebra a atualização de todos os usuários de versões assinadas, e o aviso já foi ignorado uma vez |
| Exigir assinatura também no `make dmg` | Obrigaria ter o certificado Developer ID para qualquer build local |

## Consequências

- Publicar uma release exige o certificado "Developer ID Application" do time `FD26BM259S` no Keychain e o perfil do `notarytool` salvo, além de rede para o serviço de notarização da Apple.
- A frase do ADR-0013 sobre o Rask não assinado ("vale só o SHA-256") continua valendo para quem ainda tem a 0.1.0.
