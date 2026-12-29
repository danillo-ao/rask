# SPEC-0044 — Aba Configurações e porta do Metro

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Session |
| Criada em | 2026-12-28 |
| Depende de | 0001, 0039 |
| Altera | SPEC-0001 (seções 3, 6, 7 e 8: porta fixa em 8081), SPEC-0039 (seção 8: a escolha também aparece na aba Configurações) |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Para mudar comportamento, crie uma spec nova. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

A SPEC-0001 fixou o Metro em `localhost:8081` e deixou outra porta fora de escopo. Mas o Metro roda em outra porta sempre que a 8081 está ocupada ou o desenvolvedor tem dois projetos abertos (`npx react-native start --port 8082`, `npx expo start --port 8082`), e aí o Rask não encontra nenhum app.

Além disso, o Rask não tem um lugar onde o usuário veja e mude o que ele mesmo escolheu: o modo do menu lateral (SPEC-0039) só muda pelo botão do menu e a posição dos detalhes (SPEC-0034) só na tela de Requisições.

Esta spec cria a aba "Configurações", que reúne essas escolhas, e entrega as duas do contexto Session: a porta do Metro e o modo do menu lateral. Os outros blocos da aba vêm em specs próprias: Atualizações ([SPEC-0045](SPEC-0045-update-mode.md)), Requisições ([SPEC-0046](SPEC-0046-network-preferences-in-settings.md)) e CPU ([SPEC-0047](SPEC-0047-default-sampling-period.md)).

## 2. Objetivo

Um destino "Configurações" na navegação abre uma tela com as escolhas do Rask agrupadas por assunto. Toda mudança vale na hora e continua valendo nas próximas aberturas, sem botão "Salvar". Nesta spec a tela tem a porta em que o Metro escuta (o host continua `localhost`) e o modo do menu lateral. Trocar a porta faz o Rask procurar o Metro na porta nova em até 1 s.

## 3. Fora de escopo

- Host diferente de `localhost` (Metro em outra máquina ou num IP da rede): o Rask só fala com loopback.
- Procurar em várias portas ao mesmo tempo, ou descobrir a porta sozinho.
- Conectar sem confirmação a apps sem `supportsMultipleDebuggers`: a SPEC-0041 exige a confirmação na própria sessão, e isso não vira configuração.
- Tornar configuráveis os limites internos: intervalos de leitura (1 s), timeouts, buffer do console (20 000 entradas), limites de transações (2 000) e de corpo (1 MiB), sessões encerradas guardadas (10). São parâmetros de funcionamento, não escolhas do usuário.
- Tema claro, idioma, tamanho de fonte e atalhos de teclado.
- Exportar, importar ou restaurar todas as configurações de uma vez.
- Configurações por projeto ou por app.

## 4. Termos novos

| Termo | Nome no código | Definição |
|---|---|---|
| Configurações | `Tab::Settings` | Destino da navegação que reúne as escolhas do usuário sobre o Rask, gravadas em `preferences.json`. |
| Porta do Metro | `MetroPort` | Porta TCP de `localhost` em que o Rask procura o Metro; 8081 até o usuário escolher outra. |

## 5. Modelo de domínio

**`MetroPort`** (value object, domínio do Session): inteiro de 1 a 65535, padrão 8081. Lê texto de dígitos decimais, com espaços em volta ignorados. Qualquer outra forma (vazio, `0`, `65536`, sinal, ponto, letras) não é porta.

**Descoberta** (altera a seção 6 da SPEC-0001): a lista é lida de `localhost` na porta do Metro em vigor. Invariantes:

- Em cada instante o Rask procura o Metro numa porta só.
- Quando a porta muda, todas as sessões vivas (que não estão em `Disconnected`) vão para `Disconnected` com `SessionDisconnected`, e `MetroStatus` volta a `Unknown`. Isso acontece porque dois Metros podem listar páginas com o mesmo id, e uma sessão da porta antiga não pode passar por página da porta nova.
- Confirmar a porta que já está em vigor não muda nada.

**`SidebarMode`**: sem mudança no modelo. A aba mostra e muda o mesmo valor que o botão da SPEC-0039.

**Aba Configurações**: cada bloco pertence ao contexto da configuração que mostra e fica na `presentation` desse contexto; a aba só empilha os blocos, como a raiz de composição já faz com a aba Sobre. Invariante: a aba mostra sempre o valor em vigor, mesmo quando a gravação falhou.

Nenhum evento novo. O contexto Session publica o `SessionDisconnected` que já existe.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Abrir Configurações | Usuário clica em "Configurações" | Mostra a tela com os valores em vigor; funciona sem sessão |
| Trocar a porta | Usuário digita uma porta válida e confirma (Enter ou tira o foco do campo) | Grava a porta, encerra as sessões vivas, `MetroStatus = Unknown`; a próxima leitura usa a porta nova |
| Recusar porta inválida | Usuário confirma um texto que não é `MetroPort` | Mostra o erro; a porta em vigor, o arquivo e as sessões não mudam |
| Desistir da edição | Usuário aperta Esc no campo | O campo volta a mostrar a porta em vigor |
| Trocar o menu lateral | Usuário escolhe "Expandido" ou "Recolhido" | Mesmo efeito do botão da SPEC-0039, com a animação |
| Abrir o Rask | Inicialização | Lê a porta gravada; sem ela, 8081 |

## 7. Contratos externos

- Lista do Metro: `GET http://localhost:<porta do Metro>/json/list`. O resto continua como na seção 7 da SPEC-0001 (HTTP/1.0, `Accept: application/json`, timeout de 2 s). O host é sempre `localhost` e não sai da configuração.
- Arquivo `~/Library/Application Support/Rask/preferences.json`, o mesmo das SPEC-0034 e 0039. A porta fica em `{"metro": {"port": "<dígitos>"}}`.
- A gravação escreve num arquivo temporário e renomeia, e os outros campos do arquivo são preservados. Arquivo ausente, ilegível, com JSON inválido ou com valor que não é `MetroPort` vale 8081, sem mensagem.
- Nenhum dado do app inspecionado entra no arquivo.

## 8. Interface

**Navegação:** novo destino "Configurações" no último grupo, logo antes de "Sobre", com um ícone de engrenagem do Hugeicons ([ADR-0008](../docs/adr/0008-icones-hugeicons.md)). Com o menu recolhido, a dica do ícone é "Configurações".

**Tela:** segue o sistema "Bancada" ([ADR-0012](../docs/adr/0012-sistema-visual-bancada.md)), na mesma coluna e com as mesmas margens da aba Sobre. O artefato de referência ainda não tem esta tela: ela segue o mesmo sistema visual e a divergência é registrada no PR ([ADR-0010](../docs/adr/0010-artefato-de-referencia-do-front-end.md)). Os blocos aparecem nesta ordem: Metro, Interface, Requisições (SPEC-0046), CPU (SPEC-0047) e Atualizações (SPEC-0045). Cada bloco tem um título e linhas. Cada linha tem um rótulo, uma frase de explicação em texto secundário e o controle à direita.

**Bloco "Metro"**, linha "Porta":

- Campo com o prefixo fixo "localhost:" e o número em `theme::mono`.
- Explicação: "Onde o Metro escuta. Use a mesma porta passada em --port, como em npx react-native start --port 8082."
- Abaixo do campo, a linha de estado do Metro, com o mesmo ponto e o mesmo texto da barra de status, para o usuário ver na hora se a porta respondeu.
- Porta inválida: "Porta inválida: use um número de 1 a 65535.", na cor de erro, abaixo do campo. O campo mantém o texto digitado até ser corrigido ou até o Esc.
- Com pelo menos uma sessão `Connected`: "Trocar a porta encerra as sessões conectadas."

**Bloco "Interface"**, linha "Menu lateral": controle segmentado "Expandido" | "Recolhido", com a explicação "Recolhido mostra só os ícones." É o mesmo valor do botão da SPEC-0039: mudar num lugar muda o outro.

**Falha ao gravar:** quando a gravação de uma escolha feita nesta aba falha, o topo da tela mostra "Não foi possível gravar as configurações: <motivo>. As escolhas valem até fechar o Rask." O aviso some na próxima gravação que der certo.

**Barra de status** (altera a seção 8 da SPEC-0001): os textos usam a porta em vigor: "Procurando o Metro em localhost:<porta>", "Metro em localhost:<porta>" e "Metro não encontrado em localhost:<porta>".

O estado vazio da SPEC-0001 não muda.

## 9. Requisitos não funcionais

- Trocar a porta não bloqueia a interface, e a primeira leitura na porta nova sai em até 1 s.
- A gravação nunca deixa o `preferences.json` pela metade.
- O host da lista não é configurável: a URL é montada com `localhost` fixo e a URL do debugger continua restrita a loopback (SPEC-0002).

## 10. Critérios de aceite

- **CA-01** — Dados os textos `"8081"`, `" 19000 "`, `"1"` e `"65535"`, quando lidos como `MetroPort`, então viram portas; dados `""`, `"0"`, `"65536"`, `"-1"`, `"80a"` e `"8081.0"`, então são rejeitados.
- **CA-02** — Dado um `preferences.json` ausente, com JSON inválido, sem `metro.port` ou com `"abc"` ou `"0"`, quando o Rask abre, então a porta é 8081; com `"8082"`, a lista é pedida em `http://localhost:8082/json/list`.
- **CA-03** — Dado o Rask procurando na 8081, quando o usuário confirma 8082, então `MetroStatus` vira `Unknown`, a próxima leitura vai para `localhost:8082` e o `preferences.json` passa a ter `{"metro": {"port": "8082"}}`, com os outros campos preservados.
- **CA-04** — Dadas uma sessão `Connected` e outra em `AwaitingConsent`, quando a porta muda, então as duas vão para `Disconnected`; quando o usuário confirma a porta que já está em vigor, nenhuma sessão muda e o arquivo não é gravado.
- **CA-05** — Dados um Metro falso na 8081 e outro na 8082, que listam páginas com o mesmo id, e uma sessão conectada pela 8081, quando a porta muda para 8082, então a sessão antiga fica `Disconnected` e abre-se uma sessão nova, com outro id, para a página da 8082.
- **CA-06** — Dado um texto inválido confirmado no campo, então a aba mostra "Porta inválida: use um número de 1 a 65535." e a porta em vigor, o arquivo e as sessões não mudam; com Esc, o campo volta à porta em vigor e o erro some.
- **CA-07** — Dada ao menos uma sessão `Connected`, então o bloco Metro mostra "Trocar a porta encerra as sessões conectadas."; sem sessão conectada, o aviso não aparece.
- **CA-08** — Dada a porta 8082, então a barra de status e o bloco Metro mostram, para cada `MetroStatus`, o texto da seção 8 com `localhost:8082`.
- **CA-09** — Dado o menu expandido, quando o usuário escolhe "Recolhido" na aba, então o `SidebarMode` vira `Collapsed` e é gravado como na SPEC-0039; quando o botão do menu expande de novo, a aba passa a mostrar "Expandido".
- **CA-10** — Dado um `preferences.json` num diretório sem escrita, quando o usuário troca a porta na aba, então a porta nova vale na execução e a aba mostra o aviso de falha; quando uma gravação seguinte dá certo, o aviso some.
- **CA-11** — Dada a navegação, então "Configurações" aparece no último grupo, logo antes de "Sobre", e a aba abre sem nenhuma sessão.
