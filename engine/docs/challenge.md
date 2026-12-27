# R20 · Como repetir a criação da Vigília com o kit instalado

O [pedido original](../../.ronin/evidence/E17/challenge/brief.md) especificou um jogo em terceira pessoa, um jardim ao anoitecer e três lanternas. Um agente novo recebeu uma pasta de trabalho vazia em um caminho Unicode, o texto e o SDK extraído de E16. Usou a documentação instalada, o modelo `third-person`, Node e comandos públicos. Ficaram fora do exercício o código da Engine, os jogos prontos e serviços externos de autoria. **Intervenções humanas durante a criação e o teste do jogo — zero.** O [diário](../../.ronin/evidence/E17/challenge/lanterns/development.md) registra 5 min 34 s até a primeira vitória na pasta distribuível.

Este exercício mantém o pedido e o ID do [jogo entregue em E11](../examples/lanterns/game-spec.md). O agente produziu um segundo jardim e uma mecânica própria. A pasta de entrega `dist/Lanternas` conserva o jogo de E11. Os arquivos da repetição ficam nas evidências. Jogue a repetição com um HOME separado para evitar gravar no slot `lanterns` da outra versão.

![O indicador de coleta em 60% no tick 72](../../.ronin/evidence/E17/challenge/lanterns/art/breath.png)

## Decisões e resultados

1. O agente registrou os [objetivos](../../.ronin/evidence/E17/challenge/lanterns/game-spec.md). Planejou e aplicou [modelos e cena](../../.ronin/evidence/E17/challenge/lanterns/design/lanterns.json), [alinhamento](../../.ronin/evidence/E17/challenge/lanterns/design/align.json) e [flor e interação](../../.ronin/evidence/E17/challenge/lanterns/design/flowers.json). A segunda revisão visual separou as lanternas na câmera e corrigiu textos do HUD. A cena tem 43 entidades, sete modelos novos do Forge e três instâncias do [prefab](../../.ronin/evidence/E17/challenge/lanterns/prefabs/lantern.prefab.json).
2. O [script](../../.ronin/evidence/E17/challenge/lanterns/src/main.ts) exige manter **E** pressionado perto da lanterna por 36 ticks. Soltar ou sair da área cancela a coleta. A jornada de 380 ticks com seed 48291 recolheu as lanternas nos ticks 86, 230 e 365. A terceira disparou a vitória. A tentativa de interagir à distância, o toque curto e o pedestal vazio ficaram sem recompensa.
3. As [35 asserções](../../.ronin/evidence/E17/challenge/lanterns/evidence/verified.json) cobrem `walk`, `complete_run`, `negative` e `retreat`. O negativo terminou com duas lanternas. A retirada terminou com zero. Foram reproduzidos os dois replays estritos e a [partida em Metal](../../.ronin/evidence/E17/challenge/lanterns/evidence/desktop.json). Veja a [vista inicial](../../.ronin/evidence/E17/challenge/lanterns/art/garden.png) e a [vitória](../../.ronin/evidence/E17/challenge/lanterns/art/victory.png).
4. Inserir `restart` na lista de ações simuladas não aciona o menu. O player automatizado ignora comandos de interface para preservar a origem da partida. No [teste do menu](../../.ronin/evidence/E17/challenge/restart.log), um clique sintético no botão real zerou o estado e permitiu uma segunda vitória idêntica nos três projetos. Não houve teste da tecla física.

## Reproduzir desde o modelo básico

Execute a partir de `engine/`, com o SDK final extraído em `dist/RoninSDK` e Node no PATH. O procedimento copia as entradas do experimento para uma pasta temporária, conserva as provas originais e usa o [roteiro escrito pelo agente](../../.ronin/evidence/E17/challenge/lanterns/design/recreate.mjs).

```sh
export RONIN_SDK="$PWD/dist/RoninSDK"
export PATH="$RONIN_SDK/bin:$PATH"
unset RONIN_TS_TOOLS
work=$(mktemp -d)
cp -R ../.ronin/evidence/E17/challenge/lanterns "$work/"
cd "$work"
mkdir home
export HOME="$work/home"
node lanterns/design/verify.mjs
node lanterns/design/recreate.mjs rebuild
ronin --root rebuild/lanterns test --scenario retreat --headless --json
ronin --root rebuild/lanterns replay lanterns/negative.replay.json --json
ronin --root rebuild/lanterns capture --replay lanterns/complete_run.replay.json --tick 72 --camera player --out breath.png --json
./rebuild/lanterns/dist/ronin-player --silent --auto-start --inputs lanterns/inputs.json --seed 48291 --expect-victory --json
```

O primeiro script confere os recibos arquivados. O segundo executa 17 chamadas desde `ronin new`, compara os planos e alterações, recompila os dois estágios do script, repete os testes, verifica o replay, monta o jogo e vence no player. Confira `ok`, `sameManifest` e `victory` verdadeiros. Para repetir em outra pasta, altere `rebuild` por um nome simples ainda disponível.

## O que muda entre duas execuções

- A prova do [primeiro kit](../../.ronin/evidence/E17/challenge/first/) precede a [correção da VM](adr/0005-scripting.md). Os arquivos de autoria foram mantidos. Regravamos os dois replays com o candidato final. Nos dois casos, somente `header.build_hash` mudou. Entradas e digests por tick permaneceram iguais. A atualização do binário também mudou o hash do manifesto.
- A primeira comparação de autoria usou o [recibo de uma cópia sem histórico](../../.ronin/evidence/E17/challenge/lanterns/evidence/check-without-journal.json). Sua geração é zero. O [recibo após os três lotes](../../.ronin/evidence/E17/challenge/lanterns/evidence/check.json) tem a mesma cena e outra revisão de edição. Preservamos ambos. A reconstrução reproduziu o segundo recibo e o manifesto da pasta sem histórico. O diário privado e os binários temporários são dispensáveis.
- A [prova externa](../../.ronin/evidence/E17/installed.json) repetiu a criação após extrair o SDK final, com rede e acesso ao repositório bloqueados para os executáveis instalados. A pasta do jogo reproduzido teve manifesto BLAKE3 `743b048ebe9f4948b69c8f9d8849cd7e5d532e54c5a2a27a7dadaf7599eb7310`. Os digests de autoria e da distribuição diferem porque cada uma identifica sua revisão da cena. A verificação comparou os demais campos do estado do jogo.

Para testar o reinício no checkout, a partir de `engine/` execute `RONIN_TEST_RESTART_PROJECT="$PWD/../.ronin/evidence/E17/challenge/lanterns" cargo test --locked -p ronin-player --lib complete_a_public_scenario_click_restart_and_win_again`.
