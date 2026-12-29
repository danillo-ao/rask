<p align="center">
  <img src="apps/rask/assets/app-icon.png" alt="Ícone do Rask" width="128" height="128">
</p>

<h1 align="center">RASK</h1>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/acronym-dark.svg">
    <img src="docs/images/acronym-light.svg" alt="React Analyzer & System Kit" width="283" height="35">
  </picture>
</p>

<p align="center">
  <a href="../../releases/latest"><img src="https://img.shields.io/github/v/release/danillo-ao/rask?label=vers%C3%A3o&color=f5a524" alt="Versão"></a>
  <a href="../../releases/latest"><img src="https://img.shields.io/github/release-date/danillo-ao/rask?label=lan%C3%A7ada&color=6b7280" alt="Data da release"></a>
  <a href="../../releases"><img src="https://img.shields.io/github/downloads/danillo-ao/rask/total?label=downloads&color=3b82f6" alt="Downloads"></a>
  <img src="https://img.shields.io/badge/macOS-Apple%20Silicon-000000?logo=apple" alt="macOS Apple Silicon">
  <img src="https://img.shields.io/badge/React%20Native-0.79%2B%20%2B%20Hermes-61DAFB?logo=react&logoColor=black" alt="React Native 0.79+ com Hermes">
</p>

**Rask** é um debugger desktop para apps React Native, inicialmente para **macOS**. Ele encontra sozinho cada app que o **Metro** está servindo e inspeciona o JavaScript em execução (console, requisições, CPU e memória) **sem exigir nenhuma alteração no código do app**. Fica aberto numa segunda tela e, no React Native 0.85 ou mais novo, funciona ao lado do React Native DevTools ou do VS Code, sem derrubar o debugger que você já usa.

É o port para React Native do [Flask](https://github.com/danillo-ao/flask), o debugger de apps Flutter.

![Rask com o Debug console aberto: logs por nível, exceção não tratada e uma expressão avaliada no app](docs/images/screenshots/console.png)

## Download

Baixe a versão mais recente na [página de Releases](../../releases/latest).

| Arquivo | O que é | Versão mais recente |
| --- | --- | --- |
| `Rask-<versão>.dmg` | O app Rask para macOS 12 ou mais novo, em Apple Silicon | [Rask-0.2.0.dmg](../../releases/download/v0.2.0/Rask-0.2.0.dmg) |

1. Abra o `.dmg` e arraste o **Rask** para **Aplicações**.
2. Se o macOS disser que o Rask não pode ser aberto porque o desenvolvedor não foi verificado (release sem assinatura), abra **Ajustes do Sistema → Privacidade e Segurança** e clique em **Abrir mesmo assim**.

Não há extensão nem pacote para instalar no projeto.

## Como funciona

```mermaid
flowchart LR
    METRO[Metro<br/>localhost:8081]
    APP[App React Native<br/>Hermes, em debug]
    RASK[Rask.app<br/>macOS]
    DEVTOOLS[React Native DevTools<br/>ou VS Code, opcionais]

    APP <-- CDP --> METRO
    RASK -- GET /json/list --> METRO
    RASK <-- WebSocket CDP --> METRO
    DEVTOOLS <-- WebSocket CDP --> METRO
```

1. O desenvolvedor roda o app como sempre (`npx react-native start`, `npx expo start`).
2. O Rask lê a cada segundo a lista de apps depuráveis do proxy de inspeção do Metro (`localhost:8081/json/list`).
3. Cada app da lista vira uma sessão, que se conecta ao Hermes pelo Chrome DevTools Protocol, o mesmo que o React Native DevTools usa.
4. Quando o app fecha, a sessão termina sozinha.

O app não importa nenhum pacote do Rask, não é recompilado e não sabe que o Rask existe.

## Primeiros passos

1. Abra o Rask. A barra de status mostra **Metro em localhost:8081** quando encontra o Metro.
2. Rode o app em debug num simulador, emulador ou device.
3. A sessão aparece em **Apps**, no menu lateral, com o dispositivo, a plataforma e a versão do React Native. A partir daí todas as abas mostram dados desse app.

Com mais de um app aberto, você escolhe qual deles as abas mostram. Quando o app fecha, ele fica marcado como **Encerrada** até você removê-lo.

![Lista de apps no menu lateral: um app conectado, um encerrado e um abaixo do React Native 0.85 aguardando confirmação para conectar](docs/images/screenshots/apps.png)

## Funcionalidades

### Debug console

- Recebe `console.log`, `info`, `warn`, `error`, `debug`, `assert`, `trace` e as exceções não tratadas, com horário e stack trace.
- Filtra por nível (Log, Info, Warn, Error), por origem e por texto, com a contagem de cada nível.
- Expande objetos passados ao console campo a campo e avalia expressões JavaScript no app.
- Exporta o que está visível para `.log` ou JSONL, ou grava tudo em disco enquanto a sessão durar.

### Requisições

- Mostra o tráfego de `fetch`, `XMLHttpRequest` e imagens: método, URL, status, tipo, tamanho, tempo e horário.
- Filtra por método, por faixa de status, só erros, só lentas (mais de 1 s) e por URL, com o resumo de tempo e bytes transferidos.
- Abre cabeçalhos e corpos de cada requisição, com as credenciais mascaradas, e agrupa por base URL.
- Exporta a sessão como HAR e copia uma requisição como cURL.

![Aba Requisições: tabela com método, status, tipo, tamanho e tempo, e o corpo JSON da resposta selecionada](docs/images/screenshots/requisicoes.png)

### CPU

- Grava um intervalo do JavaScript com três taxas de amostragem.
- Mostra árvore de chamadas, bottom-up e flame chart, com tempo próprio e total por função.

![Aba CPU: flame chart de uma gravação, com as pilhas de render do app](docs/images/screenshots/cpu.png)

### Memória

- Gráfico ao vivo do uso e da capacidade do heap do JavaScript. Passe o mouse ou clique para inspecionar um ponto.
- Força uma coleta de lixo quando você pede, marcada no gráfico.

![Aba Memória: uso e capacidade do heap ao longo do último minuto, com uma coleta de lixo forçada marcada](docs/images/screenshots/memoria.png)

### Sobre

Versão do Rask e atualizações.

## Atualizações

O Rask consulta a release mais recente deste repositório ao abrir. Na aba **Sobre**, **Buscar atualizações** baixa o `.dmg` novo, confere o SHA-256 publicado pelo GitHub (e o Team ID, quando o app é assinado), troca o app no lugar e pede para reiniciar.

A atualização não funciona com o Rask aberto direto do `.dmg` ou instalado numa pasta sem permissão de escrita. A aba Sobre diz o motivo.

## Princípios

| Princípio | Significado |
|---|---|
| Zero instrumentação | Nada é adicionado ao código ou às dependências do app inspecionado. |
| Observador não intrusivo | O Rask nunca pausa, retoma, faz step, recarrega nem gerencia breakpoints. O controle de execução é do seu debugger. |
| Tempo real | Apps aparecem e somem no Rask conforme o Metro os lista. |
| Local | Nenhum dado do app sai da máquina. Não há telemetria nem servidor remoto. A única chamada externa é a busca de atualizações no GitHub. |
| Spec antes de código | Todo comportamento nasce de uma spec aprovada. Specs são imutáveis. |

## Limitações conhecidas

- Exige **Hermes**. Abaixo do React Native 0.85 (conferido no 0.79.6), o Metro aceita um único debugger por app: o app aparece como "Aguardando" e só conecta quando você clica em **Conectar mesmo assim**, o que fecha o React Native DevTools ou o VS Code aberto. Abrir um deles depois desconecta o Rask, que não reconecta sozinho.
- A aba Requisições exige React Native 0.83 ou mais novo e só vê o tráfego que passa pelo JavaScript; requisições feitas por código nativo não aparecem.
- O Metro precisa estar em `localhost:8081`.
- Sem árvore de componentes, call stack, heap snapshot nem performance de frames: o CDP do Hermes não os expõe sem pausar ou congelar o app.
- Só macOS em Apple Silicon por enquanto.

## Desenvolvimento

O app é escrito em Rust (`egui`). Você precisa do Rust estável e, para a conferência manual, de um projeto React Native 0.85+ (e um abaixo de 0.85 para a conexão exclusiva).

```bash
make setup
```

| Comando | O que faz |
| --- | --- |
| `make run` | Roda o Rask a partir do código |
| `make test` | Testes do app (unitários e de integração contra um Metro falso) |
| `make check` | `clippy` e testes |
| `make dmg` | Gera `apps/rask/target/dist/Rask-<versão>.dmg` (assina se `RASK_SIGN_IDENTITY` estiver definido) |
| `make release` | Gera o `.dmg` assinado e notarizado (exige `RASK_SIGN_IDENTITY` e `RASK_NOTARY_PROFILE`), cria a tag `v<versão>` e publica a release com o `gh` |

`make help` lista todos os comandos.

## Documentação

| Documento | Conteúdo |
|---|---|
| [docs/product/vision.md](docs/product/vision.md) | Problema, público, escopo e roadmap |
| [docs/architecture/overview.md](docs/architecture/overview.md) | Visão de sistema, componentes e fluxos |
| [docs/architecture/clean-architecture.md](docs/architecture/clean-architecture.md) | Camadas, regra de dependência e estrutura de pastas |
| [docs/domain/bounded-contexts.md](docs/domain/bounded-contexts.md) | Bounded contexts e mapa de contextos |
| [docs/domain/ubiquitous-language.md](docs/domain/ubiquitous-language.md) | Glossário da linguagem ubíqua |
| [docs/process/spec-driven-development.md](docs/process/spec-driven-development.md) | Processo de specs e regra de imutabilidade |
| [docs/process/conventions.md](docs/process/conventions.md) | Convenções de código, testes, commits e branches |
| [docs/adr/](docs/adr/README.md) | Registro de decisões de arquitetura |
| [specs/](specs/README.md) | Índice e status das specs |

## Estrutura do repositório

```
rask/
├── apps/rask/   # app desktop em Rust (macOS), empacotado em .dmg
├── specs/       # specs (fonte da verdade do comportamento)
├── docs/        # produto, arquitetura, domínio, processo e ADRs
└── scripts/     # release
```

## Contribuindo

Leia [docs/process/spec-driven-development.md](docs/process/spec-driven-development.md) antes de abrir qualquer PR. Nenhuma mudança de comportamento entra sem uma spec aprovada.
