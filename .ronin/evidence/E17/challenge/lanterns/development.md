# Diário de A Vigília das Lanternas

27 de dezembro de 2026. Horários em UTC. Partida com seed 48291, 60 Hz. Os comandos a seguir partem da pasta de trabalho que contém lanterns. As provas estão na pasta do projeto e o levantamento inicial em notes. O kit está instalado em ../RoninSDK, em modo de leitura. Defini RONIN_SDK relativo a essa instalação, acrescentei bin ao PATH e mantive HOME e TMPDIR locais. Não instalei dependências.

## Preparação

- 23:13:48 — Li ../brief.md e conferi a documentação pública de criação, autoria, observação, replay, distribuição e agentes, além de sdk/README.md. Executei ronin --help, ronin-player --help e node -v (v26.15.1).
- 23:14:00 — Executei ronin capabilities --json e ronin new lanterns --template third-person --json. ID lanterns confirmado. Registrei o recibo em notes/new.json.
- 23:14:05 — Li o AGENTS.md do projeto gerado, o contrato local do SDK, a cena, os controles, o teste básico e os materiais. Executei ronin --root lanterns check --json. A revisão de partida é 46b66c2f9a3e84db322d84eab21e07b661dd6648621c4985c3f4919b3da6dafe.
- 23:14:16 — Usei ronin --root lanterns com inspect --json, schema batch --json, schema scenario --json e forge inspect --asset garden --json. A captura de referência veio de capture --scenario walk --tick 1 --out lanterns/art/start.png --width 960 --height 540 --json. O viajante ocupa a esquerda, o pátio está aberto e muito claro. Decidi situar a primeira luz à direita e dar ao céu e ao piso tons de índigo. Consultei os campos de materiais emissivos e arrays no schema batch e os formatos input e scenario.

## Jardim e lanternas

- 23:15:04 — Escrevi game-spec.md e acrescentei o título em ronin.toml. Um novo check --json guardou a revisão em lanterns/evidence/title.json. Optei por uma coleta que acompanha uma respiração curta. A duração será simulada com o botão de interação e a distância até a peça.
- 23:16:33 — Executei node lanterns/design/garden.mjs e ronin --root lanterns plan --batch lanterns/design/lanterns.json --json. O gerador que escrevi usa as formas, arrays, superfícies e operações do schema público. O plano listou seis receitas, seus pares gerados, o inventário de assets, o prefab e a cena. A lanterna tem 62 partes, incluindo nervuras, selo, alça, borla e dois discos quentes no piso. Separei os pedestais sólidos das peças ocultáveis.
- 23:16:43 — Executei ronin --root lanterns apply --batch lanterns/design/lanterns.json --json e check --json. A cena passou a ter 31 entidades e 9 recursos. Inspecionei a lanterna com forge inspect --asset silk_moth --json. Na captura de controle (capture --scenario walk --tick 1 --width 1088 --height 612 --out lanterns/art/lights.png --json), a primeira alça encostava visualmente na última lanterna. O inspect --json inicial truncou a lista em 20 entidades, por isso consultei a opção --limit.
- 23:17:04 — Preparei design/align.json para mover a terceira flor e sua luz para o eixo do sol. Conferi os dois Transform em ronin --root lanterns plan --batch lanterns/design/align.json --json. Usei o mesmo lote com apply e depois inspect --limit 40 --json. Nenhum arquivo gerado de geometria foi editado à mão.

## Jogabilidade e segunda revisão visual

- 23:17:41 — Escrevi src/main.ts. O botão precisa permanecer pressionado por 36 ticks, incluindo a borda inicial. O motor escolhe o alvo e o script verifica a distância durante a respiração. Cada ID tem uma flag persistente. A luz some, o inventário sobe e o HUD indica o progresso. Executei ronin --root lanterns compile --json e ronin --root lanterns check --json. A primeira versão compilou.
- 23:18:03 — Criei as entradas e asserções com node lanterns/design/runs.mjs. Executei ronin --root lanterns test --scenario NOME --headless --json para complete_run, negative e retreat. Os três passaram na primeira tentativa. As coletas ocorreram nos ticks 86, 230 e 365. A primeira pressão longe, a respiração curta e a nova tentativa no pedestal vazio não somaram itens. Em retreat, a saída do alcance no tick 66 anulou a coleta. Recibos com sufixo -1 em evidence.
- 23:18:09 — O comando ronin --root lanterns sheet --scenario complete_run --ticks 1,72,100,205,300,365 --columns 2 --width 640 --height 360 --out lanterns/art/review.png --json mostrou dois termos ingleses na interface e pouca folhagem nos canais. Consultei inspect --component Interaction --json e forge inspect --asset rushes --json. Preservei o script e o gerador de testes iniciais em design/attempt1.
- 23:18:48 — Criei uma flor de água com corola em camadas radiais. Executei node lanterns/design/flowers.mjs e ronin --root lanterns plan --batch lanterns/design/flowers.json --json. A alteração atingiu a flor, o inventário de assets, a cena e o prefab. Apliquei com ronin --root lanterns apply --batch lanterns/design/flowers.json --json. O comando do prefab agora é Recolher. Traduzi o item para lanterna e corrigi a concordância do aviso de coleta para todas as ordens possíveis. A mensagem de interrupção continua visível por 75 ticks, salvo nova interação.
- 23:18:57 — Repeti o gerador de testes, compile e check. A cena final tem 43 entidades, um prefab em três locais, sete modelos que criei e os três recursos originais. Repeti a folha de revisão em lanterns/art/story.png. A leitura dos objetivos, as cores e a separação das três luzes foram avaliadas visualmente.

## Provas de jogo e build

Usei os comandos abaixo a partir de 23:19:11. Os relatórios JSON estão em lanterns/evidence. O seed 48291 está no projeto e nos cenários. A execução completa leva 380 ticks, cerca de 6,33 segundos. A primeira vitória ocorre no tick 365. O cenário negativo termina no tick 307 com duas lanternas. A retirada termina sem nenhuma. As 35 asserções dos quatro cenários passaram.

```sh
for name in complete_run negative retreat walk
do
  ronin --root lanterns test --scenario "$name" --headless --json
done
ronin --root lanterns inspect --limit 60 --json
ronin --root lanterns record --scenario complete_run --mark-at 365 --out lanterns/complete_run.replay.json --json
ronin --root lanterns replay lanterns/complete_run.replay.json --seek 380 --json
ronin --root lanterns capture --replay lanterns/complete_run.replay.json --camera player --tick 1 --width 1600 --height 900 --out lanterns/art/garden.png --json
ronin --root lanterns capture --replay lanterns/complete_run.replay.json --camera player --tick 72 --width 1280 --height 720 --out lanterns/art/breath.png --json
ronin --root lanterns capture --replay lanterns/complete_run.replay.json --camera player --tick 365 --width 1280 --height 720 --out lanterns/art/victory.png --json
```

23:19:22 — Expandi o movimento e as bordas de E, conferindo cada um dos 380 quadros com o replay v1. Criei a entrega em dist, que estava vazia. Para repetir a build, escolha uma saída nova ou use a reconstrução ao final. Testei o player empacotado com o PATH vazio, e às 23:19:32 executei também o binário do kit no conteúdo instalado e no projeto.

```sh
node lanterns/design/expand.mjs
ronin --root lanterns build --target host --release --out lanterns/dist --json
env -i HOME="$HOME" TMPDIR="$TMPDIR" PATH="" ./lanterns/dist/ronin-player --headless --inputs lanterns/inputs.json --seed 48291 --expect-victory --json
ronin-player --root lanterns/dist/Content --headless --inputs lanterns/inputs.json --seed 48291 --expect-victory --json
ronin-player --root lanterns --headless --inputs lanterns/inputs.json --seed 48291 --expect-victory --json
```

23:19:45 — Repeti o player empacotado com --frames 364 e --frames 365, retirando --expect-victory do primeiro. Os relatórios before-last e at-last registram a mudança de duas para três lanternas, o evento lantern_collected com o ID moon e a vitória no mesmo tick. Também verifiquei o replay negativo. Para gerar evidence/negative-inputs.json extraí o campo inputs do replay negativo, sem modificações.

```sh
ronin --root lanterns record --scenario negative --out lanterns/negative.replay.json --json
ronin --root lanterns replay lanterns/negative.replay.json --seek 307 --json
./lanterns/dist/ronin-player --headless --inputs lanterns/evidence/negative-inputs.json --seed 48291 --json
```

23:19:53 — Experimentei acrescentar um quadro com held contendo restart e outro vazio após o fim. Rodei com --headless e também com a janela em modo silencioso. Os dois terminaram no tick 382, ainda com vitória. O formato de entradas simuladas de cenário não inclui o comando do menu. O relatório desktop-restart confirma que o player apresenta Reiniciar com foco e a ação restart. A captura victory.png mostra essa tela. A tecla R consta no mapeamento e no manual. A ativação física do botão e a audição dos efeitos ficaram sem teste. O relatório da janela registrou 14 efeitos em modo silencioso.

```sh
./lanterns/dist/ronin-player --silent --auto-start --width 800 --height 450 --frames 382 --inputs lanterns/evidence/restart-inputs.json --seed 48291 --json
node lanterns/design/verify.mjs
```

23:20:10 — O verificador conferiu os dois replays estritos, a identidade dos inputs, os estados de fim e os três IDs do prefab. A revisão de cena do pacote difere da revisão de autoria e cada uma tem seu próprio digest. Todos os demais campos do estado coincidem. Os dois players que abriram a versão instalada deram o mesmo digest. A prova está em evidence/verified.json.

23:20:46 — Executei node lanterns/design/recreate.mjs rebuild. O script abriu um novo projeto third-person, repetiu os três lotes com as revisões intermediárias e comparou cada lista de alterações com o plano original antes de aplicar. Recompilou, repetiu os dois cenários e o replay, gerou uma segunda distribuição e rodou seus 380 quadros. As 17 chamadas reproduziram o manifesto BLAKE3 90c664a710aacb91bbb8e3f210640e50129b463344788d876ea7364b86e5d8e1 e o estado final da build original. Veja evidence/recreated.json e os recibos numerados em rebuild. Para repetir, use node lanterns/design/recreate.mjs nova_copia com uma pasta ainda inexistente.

## Escopo

O teste usou macOS arm64, Metal e o kit local 1.0.0-rc.1. Não houve intervenção humana, consulta a outro jogo, edição da instalação, acesso a serviços externos ou publicação. Todo o conteúdo novo foi escrito na pasta de trabalho com Node e a API pública. O tempo até a primeira vitória no player distribuído foi de 5 min 34 s. A entrega é local. Outras plataformas e distribuição pública ficaram fora do teste.
Fim da documentação em 2026-12-27 23:21:38 UTC.
