# ADR-0016 — Gancho de XMLHttpRequest quando o app não tem o domínio Network

| Campo | Valor |
|---|---|
| Status | Aceita |
| Data | 2026-12-28 |
| Substitui | — |
| Altera | [ADR-0014](0014-descoberta-pelo-metro-e-cdp-do-hermes.md) (quarto item da Decisão e a consequência "A rede depende do domínio `Network`") |

## Contexto

O [ADR-0014](0014-descoberta-pelo-metro-e-cdp-do-hermes.md) aceitou que, abaixo do React Native 0.83, a ferramenta de network fica indisponível. Com o [ADR-0015](0015-conexao-exclusiva-com-confirmacao.md), o Rask passou a conectar a esses apps, e a ausência de rede virou a maior falta neles.

Até aqui o Rask só lê o app: eventos, avaliações pedidas pelo usuário no console, perfis e uso de heap. Capturar a rede sem o domínio `Network` exige o contrário: instalar código no runtime do app. No React Native 0.79.6, `fetch` e axios passam pelo `XMLHttpRequest`; o CDP aceita `Runtime.evaluate` e `Runtime.addBinding`, e a binding entrega texto do app ao Rask como `Runtime.bindingCalled`.

## Decisão

- Quando `Network.enable` responde com erro de protocolo, o Rask instala um **gancho de XMLHttpRequest** por `Runtime.evaluate` e recebe os relatos pela binding `__raskNetwork` ([SPEC-0042](../../specs/SPEC-0042-network-capture-by-xhr-hook.md)). Com o domínio `Network` disponível, o gancho nunca é instalado.
- O gancho envolve `open`, `setRequestHeader` e `send` de `XMLHttpRequest.prototype` e sempre chama o original. Ele não muda argumentos, resultados, exceções nem handlers do app, não escreve no console e engole os próprios erros.
- O gancho só captura dentro de um **prazo** que o Rask renova a cada 2 s enquanto está conectado (validade de 6 s). Sem renovação, ele volta a só repassar as chamadas, sem depender de o Rask sair de forma limpa: numa conexão exclusiva, o socket costuma cair porque outro debugger assumiu.
- O gancho não é removido. Ele fica inerte até o próximo reload do JavaScript.
- Instalar o gancho não pede confirmação própria. Abaixo do 0.83 a página também não tem `supportsMultipleDebuggers`, então a sessão só existe depois de o usuário confirmar a conexão exclusiva (SPEC-0041); o gancho dura essa sessão e mais 6 s.
- O invariante "nunca exige mudança no código, nas dependências ou no build do app" continua valendo: o gancho existe só na memória do processo do app.

## Alternativas consideradas

| Alternativa | Por que não |
|---|---|
| Pedir ao desenvolvedor que ligue `fuseboxNetworkInspectionEnabled` | Exige mudar o código ou o build do app |
| Proxy HTTP com certificado (como Charles ou mitmproxy) | Exige configurar o dispositivo e confiar num certificado; fora do que o Rask faz |
| Relatar por `console.log` com um marcador | Aparece no console do Rask e no de qualquer outro debugger, e se mistura com os logs do app |
| Usar o `XHRInterceptor` do React Native | Aceita um conjunto de callbacks por vez: brigaria com o inspetor de rede do menu de desenvolvimento. É um módulo privado, sem acesso pelo escopo global num bundle |
| Restaurar os métodos originais quando o prazo vence | Desfaria envoltórios instalados depois do gancho por outras ferramentas (Reactotron, o próprio `XHRInterceptor`) |
| Ler os corpos só quando o usuário abre a transação, guardando referências no app | Prende memória do app por tempo indeterminado, inclusive depois de o Rask sair |
| Botão para ligar o gancho em cada sessão | Mais um clique depois da confirmação da conexão exclusiva, sem proteger nada além do que o prazo já protege |

## Consequências

- Em apps abaixo do 0.83, a network mostra `fetch`, axios e tudo o que usa `XMLHttpRequest`. Imagens, WebSocket e requisições nativas não aparecem.
- Requisições feitas antes da conexão, ou logo depois de um reload e antes da reinstalação, não aparecem.
- O Rask passa a ter código rodando no app. Um erro nesse código pode afetar o app do desenvolvedor, por isso o script repassa antes de qualquer trabalho próprio e engole os próprios erros.
- Ler corpos `blob` (o `fetch`) custa uma leitura por `FileReader` por resposta, só dentro do prazo.
- O Metro falso dos testes passa a responder `Runtime.addBinding`, `Runtime.evaluate` e a emitir `Runtime.bindingCalled`. O comportamento do script dentro de um app de verdade entra na conferência manual antes de cada release.
- Os domínios do quarto item do ADR-0014 continuam os mesmos. `Runtime` passa a servir também para instalar e renovar o gancho.
