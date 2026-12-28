# Ronin 2.0 · Verificação sem janela

Este registro acompanha o [plano 2.0](../../docs/ronin-2/README.md) depois de E17. A última candidata de distribuição e seu cursor de entrega continuam separados do desenvolvimento. Os testes aqui usam CPU no macOS arm64. A validação de GPU, janela, áudio e distribuição nos demais sistemas fica fora desta rodada.

## E18 · Referência

[Inventário e passos](courtyard-baseline.md) · [Estado e eventos dos três percursos](../../.ronin/evidence/E18/reference.json). As entradas gravadas com a seed 48291 são a referência de regressão entre revisões. Os arquivos de gravação originais permanecem inalterados.

## E19 · Regras do Santuário

O [jogo](../examples/courtyard/src/main.ts) escolhe quando abrir, consumir itens e entregar a recompensa. O motor calcula direção e passagem e informa origem e alvo. Os campos antigos de portão e baú ainda podem ser lidos pelas ferramentas de compatibilidade.

[Relatório de gameplay](../../.ronin/evidence/E19/report.md) · [Testes](../crates/ronin-game/tests/gameplay.rs). A comparação por entradas das três gravações de E18 preservou eventos, contato e estado final. O jogo vazio e a repetição dos botões passaram. O save antigo retornou no tick 152 e cruzou a passagem uma vez no tick 157. A migração fica restrita às revisões e versões registradas pelo jogo.

## E20 · Interface do jogo

O pacote fornece textos, avisos, ícones e condições de apresentação. A biblioteca de UI recebe o modelo resolvido pelo player. A troca para um placar na mesma sessão preservou o foco e substituiu os textos e os pixels nas duas resoluções. Consulte as [comparações de HUD em CPU](../../.ronin/evidence/E20/hud.md).

## E21 · Núcleo e módulos

A [decisão sobre módulos](adr/0008-modules.md) define inicialização, assinatura de eventos, atualização, troca e encerramento. O núcleo compilou numa cópia sem jogos. A troca bem-sucedida liberou as inscrições antigas e uma inicialização inválida preservou a sessão anterior. A [prova de isolamento](../../.ronin/evidence/E21/modules.md) inclui a árvore de dependências e o exemplo público.

## E22 · Integração contínua

O [workflow](../../.github/workflows/engine-headless.yml) executa CPU e protocolo em ambientes separados em push e pull request. O [executor local](../ci/headless.py) preserva a saída de cada etapa e registra os passos que não chegaram a rodar.

A [falha proposital](../../.ronin/evidence/E22/failure.log) foi detectada em `rust-tests` com código 101. O teste temporário ficou fora da branch. As [alterações experimentais na ponte](../../.ronin/evidence/E22/forge.log) e no [lock da Engine](../../.ronin/evidence/E22/engine-lock.log) também foram rejeitadas em cópias isoladas.

Na primeira integração, o teste dos pivôs comparava dois instantes da animação do personagem e encontrava uma geometria diferente. A correção mantém a mesma pose nos dois quadros e varia os clipes de porta e baú. O [teste corrigido](../../.ronin/evidence/E22/pivots.log) voltou a confirmar as rotações e o reuso de geometria e materiais. Os relatórios completos das execuções ficam nos artefatos do [workflow da Engine](https://github.com/HayatoG/ronin-engine/actions/workflows/engine-headless.yml).

## E23 · SDK TypeScript 2

O [contrato público](../sdk/README.md) documenta a migração, os erros de consulta e o catálogo de recursos. O gerador mantém o contrato legado e produz o schema atual, as declarações e os exemplos. [Resultados de compilação e erros](../../.ronin/evidence/E23/sdk.json).

Os dois jogos compilaram com SDK 2. Uma cópia do jogo das lanternas da revisão 70184fa compilou com SDK 1 e rodou dez ticks. Os tipos negativos falharam como esperado. A consulta de um ID removido retornou `E_ENTITY_EXPIRED`. O teste de resposta com versão divergente preservou o estado anterior.

## E24 · Cenas

O [formato de rotas](package.md#rotas-entre-cenas) descreve as entradas e os dados que atravessam a troca. O [teste de pacote temporário](../ci/scenes.py) usou o player local de desenvolvimento com conteúdo empacotado e PATH vazio. Os dez trajetos de ida e volta produziram vinte visitas em 41 ticks. A retomada no tick 20 coincidiu com a execução contínua e o replay foi verificado. [Resultado do player](../../.ronin/evidence/E24/standalone.json).

O [teste nativo](../crates/ronin-game/tests/transitions.rs) verificou as posições, o inventário, as filas vazias na ativação, a contagem de entidades e a liberação dos recursos antigos por referências fracas. Essa verificação mede retenção de objetos. Não mede o pico de memória residente. Cancelar ou retirar o arquivo de cena ou o GLB do destino preservou a cena válida e os bytes do save.

## E25 · Componentes, eventos e estados

O [teste do SDK no player](../ci/states.py) cria dois ouvintes em ordem inversa à dos IDs. Nos dois replays e na retomada, a guarda falsa manteve o repouso. O save no tick 3 preservou o alerta pendente. Os callbacks de alerta ocorreram no tick 4 e o de ataque no tick 6. O primeiro ouvinte se removeu durante a entrega e não recebeu o evento seguinte. Os [digests dos oito ticks e a sequência de IDs](../../.ronin/evidence/E25/states.json) permitem conferir a ordem.

## Como repetir

Use o diretório `engine/` com o Rust fixado no repositório, Node 26.15.1, npm 11.21.3 e Python 3. Os dois primeiros comandos instalam as dependências TypeScript locais. Execute em sequência. O terceiro comando usa os binários do perfil de desenvolvimento e os avisos locais para montar e descartar o pacote de teste.

```sh
python3 ci/headless.py cpu
python3 ci/headless.py protocol
python3 -B ci/scenes.py
```

As execuções locais gravam o relatório e os logs em `engine/out/ci/`. A verificação não altera os pacotes em `dist/`. Consulte o [PR #63](https://github.com/HayatoG/ronin-engine/pull/63) e o [quadro de tarefas](https://github.com/users/HayatoG/projects/3/views/1) para acompanhar a revisão.
