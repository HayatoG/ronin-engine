# Diário de autoria

Sessão de 27 de dezembro de 2026, hora de São Paulo. Projeto criado em uma pasta vazia. Os comandos usam o diretório de trabalho que contém lanterns e o kit no PATH. Todos os arquivos da prévia e as evidências ficam locais.

## Ponto de partida

Às 18h31 li o pedido, o guia de criação e o SDK 1. Usei apenas a interface pública e os arquivos do projeto gerado. A primeira captura confirmou um pátio claro, de piso livre. O argumento --out é relativo ao diretório de trabalho. A primeira tentativa de abrir a imagem procurou-a dentro do projeto. Corrigi o caminho e abri a captura que já havia sido produzida.

```sh
export PATH="$PWD/../kit/bin:$PATH"
ronin --help
ronin-player --help
ronin new lanterns --template third-person
ronin --root lanterns capabilities --json
ronin --root lanterns check --json
ronin --root lanterns inspect --scene main --json
ronin --root lanterns schema batch
ronin --root lanterns schema scenario
ronin --root lanterns forge inspect --asset garden --json
ronin --root lanterns forge inspect --asset floor --json
ronin --root lanterns capture --tick 10 --out .ronin/runs/before.png --json
```

Revisão inicial `3107339560a7150cce3b37158eb395fd24dd6121287cc7bd03a2124c70ec99e4`. Seed 48291. O personagem começa em [0,0,3] e olha para -Z. Mantive o personagem, câmera, controles e a área útil do piso. Acrescentei o título em ronin.toml.

## Construção do jardim

Às 18h32 fiz o plano de jogo e comecei a autoria por lotes JSON. Usei Python local para distribuir as pétalas e canteiros com seed 48291, calcular rotações XYZW e escrever os documentos de autoria. Os lotes aceitos em authoring contêm as operações completas e as revisões de origem. Servem de registro e não precisam ser repetidos sobre a cena pronta.

- Às 18h33, o primeiro plano de jardim01 foi recusado antes de alterar o projeto. O erro E_MATERIAL em operations[4] veio de uma superfície declarada para a cor brasa que a lanterna não usava. Caso mínimo, fornecer uma cor emissiva em surfaces sem nó que a utilize. Filtrei os materiais e as superfícies de cada receita pelas peças efetivamente presentes. Não houve passo de simulação nem contato físico nessa validação.
- Às 18h34, o lote jardim02 passou. Ele escurece o piso e o muro, ajusta a luz, cria a lanterna de 31 peças, as bases de lótus, o pórtico e as tampas dos medalhões. O prefab vigia dá às três instâncias a ação recolher, com alcance de 1,75 m. O pórtico tem colisão. A lanterna e a tampa que desaparecem não têm colisão.
- A primeira imagem do jardim mostrou o chapéu do viajante na frente da lanterna Flor. O lote poente01 deslocou lanterna e base de X -1,90 para -2,70 m. Acrescentei o fundo em faixas de cor, lua com halo, serras, arandelas, canteiros e pétalas. Os materiais emissivos produzem o brilho quente.
- Às 18h35 implementei a coleta em src/main.ts e escrevi os cenários. O alvo do evento autoriza cada coleta. O script guarda uma flag por luz, concede uma unidade no inventário e remove a tampa correspondente. O HUD usa a distância horizontal para dar pistas. As três flags e três unidades são necessárias para a vitória. Ambos os cenários passaram na primeira execução.
- Às 18h36, a captura evidenciou a névoa clara do fundo distante. Aproximei o fundo com poente02 e reposicionei a lua com poente03 para tirá-la de trás da copa. Os dois ajustes só mudaram o Transform do horizonte.
- Ainda às 18h36, consultei o complemento de documentação pública docs/feedback.md disponibilizado durante o trabalho. O efeito inicialmente chamado collect seria ignorado pelo player. Adotei seal_collected para a coleta e interaction_denied para a tentativa recusada. O evento victory já dispara seu próprio efeito. Recompilei, retestei e recapturei a cena final. Nenhuma alteração de binários ou intervenção humana no jogo.

Para cada lote aceito usei esta sequência, após revisar a lista de arquivos do plano e antes de continuar para o próximo lote. O título foi definido antes de jardim02. A primeira versão de src/main.ts foi escrita antes de poente02. A revisão é específica a cada ponto da autoria.

```sh
ronin --root lanterns check --json
ronin --root lanterns plan --batch lanterns/authoring/jardim02.json --json
ronin --root lanterns apply --batch lanterns/authoring/jardim02.json --json
ronin --root lanterns inspect --scene main --json
ronin --root lanterns capture --tick 10 --out .ronin/runs/garden.png --json
ronin --root lanterns forge inspect --asset floor --json
ronin --root lanterns plan --batch lanterns/authoring/poente01.json --json
ronin --root lanterns apply --batch lanterns/authoring/poente01.json --json
ronin --root lanterns check --json
ronin --root lanterns capture --tick 10 --out .ronin/runs/dusk.png --json
ronin --root lanterns check --json
ronin --root lanterns test --scenario complete_run --json
ronin --root lanterns test --scenario negative --json
ronin --root lanterns plan --batch lanterns/authoring/poente02.json --json
ronin --root lanterns apply --batch lanterns/authoring/poente02.json --json
ronin --root lanterns check --json
ronin --root lanterns capture --scenario complete_run --tick 2 --camera player --out .ronin/runs/s2.png --json
ronin --root lanterns plan --batch lanterns/authoring/poente03.json --json
ronin --root lanterns apply --batch lanterns/authoring/poente03.json --json
```

## Provas e prévia

Entre 18h36 e 18h38 validei a revisão final. Os comandos de preview abaixo descrevem a geração original. Para gerar de novo use destinos inéditos. A pasta dist/dev já contém a prévia local executável com fontes. Para abrir o jogo, execute `lanterns/dist/dev/ronin-player` no diretório de trabalho.

```sh
ronin --root lanterns check --json
ronin --root lanterns test --scenario complete_run --json
ronin --root lanterns test --scenario negative --json
ronin --root lanterns test --scenario walk --json
ronin --root lanterns preview --scenario complete_run --out lanterns/dist/dev --json
ronin --root lanterns preview --scenario negative --out negative-build --json
for tick in 1 62 82 218 347
do
  ronin --root lanterns capture --scenario complete_run --tick "$tick" --camera player --out ".ronin/runs/s$tick.png" --json
done
ronin --root lanterns capture --scenario negative --tick 87 --camera player --out .ronin/runs/retry.png --json
```

As gravações em evidence/complete_run e evidence/negative são cópias dos respectivos inputs.json e request.json das duas prévias. Reproduzi ambas com o mesmo player local. Os relatórios originais de teste estão em evidence e o resultado do player em cada subpasta. Uma terceira gravação independente, criada com o esquema público InputFrame, começa pela Lua e volta pela Maré até a Flor.

```sh
lanterns/dist/dev/ronin-player --headless --inputs lanterns/dist/dev/inputs.json --seed 48291 --expect-victory --json
lanterns/dist/dev/ronin-player --headless --inputs lanterns/evidence/negative/inputs.json --seed 48291 --json
lanterns/dist/dev/ronin-player --headless --inputs lanterns/evidence/lua_primeiro/inputs.json --seed 48291 --expect-victory --json
```

| Partida | Passos | Resultado observado | Digest final |
| --- | --- | --- | --- |
| complete_run | 356 | 18 verificações. Coletas em 68, 211 e 329. Vitória única em 329. | `3b3ffb44c2de42866dc3716932f2c259b54839661e88e0664851a3515f26d5bb` |
| negative | 274 | 15 verificações. Tentativas recusadas em 2, 83 e 237. Duas coletas e nenhuma vitória. | `e34b5ac093211cca97a745fbe434cc969e311f5768333fa896f9fae0c4a647ad` |
| lua_primeiro | 477 | Três coletas na ordem inversa e vitória no player. | `a8a6712de8e4c426c1ddee6d9dafe131d72060f547d93ab0e3c5312bbee30d24` |

Comparei por script o digest do CLI, o campo final de request.json e game.digest do player nas duas partidas de aceitação. Coincidiram em ambos os casos. Também conferi os hashes de entrada e as contagens de quadros. O teste walk do modelo passou nas duas verificações. Os testes registraram contato com ground e nenhum contato com boundary.

Os PNGs e metadados em evidence/screens mostram o objetivo inicial (s1), o aviso para interagir (s62), os medalhões (s82 e s218), a pista de distância após nova tentativa (retry) e a vitória (s347). A imagem de vitória confirma o botão Reiniciar em foco. R está mapeado em input/actions.json. A simulação de cenário não aceita a ação de menu, portanto o acionamento manual do botão não foi testado. A captura local usou Metal em Apple M4. O relatório headless não mostrou totais de efeitos e não houve escuta nem verificação em outras plataformas.

Tempo total aproximado de sete minutos e meio, incluindo a revisão das evidências. Sem pedidos de intervenção humana, serviços externos, publicações ou commits.
