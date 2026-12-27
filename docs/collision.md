# Colisores locais e teste de passagem T14

Cada colisor usa o índice de um nó e medidas locais em metros. O consumidor aplica a matriz global do nó na pose avaliada, incluindo os ancestrais e a escala. A geração usa todos os vértices da malha base, inclusive os deslocados do pivô. Instâncias compartilham o ajuste da forma e, em memória, os pontos da envoltória. A colisão rígida de uma malha deformável descreve apenas a base, sem acompanhar pesos de morph ou skin.

| Forma | Representação local |
|---|---|
| `box` | Centro e meias dimensões da caixa alinhada aos eixos, com mínimo de 1 µm por meia dimensão para superfícies planas. |
| `sphere` | Centro da caixa e distância até o vértice mais distante. |
| `capsule` | Segmento sobre Y com semicomprimento `half_height`, centrado na caixa. O raio cobre a maior distância de um vértice ao segmento. A altura total é `2 × (half_height + radius)`. |
| `convex` | Fecho convexo dos pontos em `points`. A ordem dos pontos não define faces. A construção incremental exige volume, até um milhão de pontos de entrada, 50 milhões de testes de faceta e até 65.536 pontos de saída. |

## Medição

A função `ronin_bake::collision::corridor` avalia o clipe `open` no fim. Usa todos os colisores e recusa um conjunto incompleto. Se não houver colisores, gera caixas locais. O percurso dos pés segue −Z em X=Y=0, desde antes até depois de toda a profundidade das peças.

A varredura contínua equivale a projetar as peças nesse percurso no plano XY. A cápsula vertical de raio `r` e altura total `h` tem segmento central entre Y=`r` e Y=`h−r`. A margem lateral `m` estende esse segmento até X=±`m`, formando um retângulo. Calcula-se a distância entre cada projeção convexa e o retângulo pela diferença de Minkowski. Distância inferior ao raio, descontada a tolerância numérica, indica bloqueio. Tangência é permitida. A tolerância é o menor valor entre 1 µm e `r × 1e-5`.

Caixas e envoltórias usam as projeções dos vértices. Em esferas e cápsulas do cenário, cada extremo arredondado usa uma elipse projetada com polígono circunscrito de 256 lados. O resultado é conservador. Um vão muito próximo do limite pode ser bloqueado por essa aproximação. O campo `projection_error_bound_m` informa o limite superior do excesso da projeção em metros.

O relatório inclui `passes`, os IDs em `blocking_nodes` e a menor distância ao retângulo menos o raio em `min_clearance_m`. A largura `clear_width_m` mede o intervalo lateral livre que contém o eixo central na faixa de altura dos pés à cabeça. A altura `clear_height_m` mede a primeira obstrução acima do chão em X=0. Medidas sem limite finito aparecem como `null`. A forma arredondada das extremidades da cápsula também participa do cálculo de passagem.

Execute `cargo test --locked -p ronin-bake collision`. Com raio de 0,35 m, altura de 1,80 m e margem de 0,02 m por lado, os vãos retos de 0,90 e 0,74 m permitem passagem e os de 0,73 e 0,65 m bloqueiam. Os testes incluem rotação incompleta, peça saliente presa à folha e verga baixa.
