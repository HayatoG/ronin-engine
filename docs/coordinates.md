# Coordenadas dos modelos de jogo

O Forge e o leitor Rust usam o mesmo espaço destro, com +Y para cima. Uma unidade equivale a um metro. Os tempos estão em segundos, os ângulos em radianos e os quaternions na ordem `[x, y, z, w]`. A matriz local `T × R × S` atua sobre um vetor coluna. A matriz global de um filho é `global_do_pai × local_do_filho`. Uma posição inclui translação. Uma direção só recebe a parte linear.

As faces dianteiras têm vértices em ordem anti-horária antes da transformação. Para a referência frontal, a câmera fica em +Z e olha para a origem, com +Y no topo. A origem dos UVs está no canto superior esquerdo da imagem, com V crescente para baixo.

## Reprodução de T17

Execute na raiz com as dependências em cache.

```sh
cargo test --offline --locked -p ronin-forge --test coordinates
cargo clippy --offline --locked -p ronin-forge --test coordinates -- -D warnings
```

A [prova em Rust](../crates/ronin-forge/tests/coordinates.rs) compara os pacotes em [examples/game](../examples/game) com o resultado da fachada `ronin_forge::bake::bake` em memória. As entradas de autoria são as receitas do baú e das duas portas e o herói sintético original. O outro caminho lê o GLB publicado com seu manifesto usando `ronin_asset_io::load`. A fachada de autoria do herói também usa o decodificador GLB. Para detectar erros comuns aos dois caminhos, o teste inclui posições e cores calculadas a partir das medidas de referência.

| Modelo | Referência independente ao longo da animação |
| --- | --- |
| Baú | A tampa gira −100° em X ao redor de `[0, 0.52, −0.34]` m. O fecho acompanha a tampa com deslocamento local de `[0, 0.04, 0.718]` m. |
| Porta e variante estreita | A folha mede 0,90 ou 0,65 m de largura, 2,27 m de altura e 0,04 m de espessura. O pivô fica em `x = −largura / 2`. A rotação de +90° em Y leva a direção +X a −Z. |
| Herói | A cabeça gira +90° em Y. O capacete permanece a 1,70 m de altura. A instância reserva fica parada. O primeiro vértice do rosto recebe um delta local de até 0,02 m em Z antes da deformação. Outro vértice combina as duas juntas com pesos iguais. |

Os cinco instantes são 0, 0,25, 0,50, 0,75 e 1 segundo. Em cada um, a prova resolve as instâncias por ID e compara os vértices deformados em espaço global. Dados preservados, incluindo índices, UVs, fatores PBR, bytes das imagens, samplers, clipes, vínculos, LODs e colisores, exigem igualdade. Os cálculos analíticos aceitam distância de até `1e-5` m para posições, erro relativo de `1e-5` na escala e distância de `1e-4` entre direções unitárias.

A textura do herói tem 2 × 2 pixels. A linha superior contém vermelho e verde. A inferior contém azul e amarelo. A prova amostra os centros dos quatro texels e confere a orientação vertical depois da adaptação. Os materiais das receitas também fornecem fatores lineares conhecidos, incluindo o ferro com metalicidade 0,90 e rugosidade 0,35.

## Mudança de base para o ensaio com Unity

O teste Rust reconstrói a hierarquia no espaço de destino por uma segunda conta, a partir de cada transformação local. A referência usa a reflexão `H = diag(−1, 1, 1, 1)`. A mudança deve ocorrer uma vez. Quando o importador já converteu um objeto, use suas coordenadas diretamente. Para dados de manifesto ainda em espaço Ronin, aplique a mudança ao entrar no espaço do consumidor.

| Dado da origem | Valor esperado no destino |
| --- | --- |
| Posição, translação, delta de morph ou direção `[x, y, z]` | `[−x, y, z]` |
| Quaternion `[x, y, z, w]` | `[x, −y, −z, w]`, admitindo o quaternion globalmente negado |
| Escala por eixo | Mesmo comprimento em metros e mesmos fatores |
| Matriz de transformação ou inversa de ligação `M` | `H × M × H` |
| Índices de um triângulo `[a, b, c]` | `[a, c, b]` |
| UV `[u, v]` | `[u, 1 − v]` ao trocar para origem inferior esquerda |
| Normal local `[x, y, z]` | `[−x, y, z]`. Para obter a normal global, aplicar a inversa transposta da parte linear e normalizar. |
| Tangente local `[x, y, z, w]` | `[−x, y, z, w]` quando a reflexão em X ocorre junto com a inversão de V |

A troca de índices compensa o sinal negativo do determinante de H. A reflexão espacial e a inversão de V trocam, cada uma, o sinal da orientação do espaço tangente. A combinação conserva `w`. Para verificar isso sem depender da tangente armazenada, a prova resolve as derivadas `dP/du` e `dP/dv` em cada triângulo das peças rígidas. Ela compara a normal ao produto vetorial das arestas, a direção da tangente a `dP/du` e o sinal de `w` ao produto escalar de `N × T` com `dP/dv`.

Os três pacotes rígidos contêm 600 triângulos nas malhas principais, contando cada recurso uma vez. O herói não traz atributos de normal nem tangente. Uma peça sintética oblíqua cobre os dois sinais de `w` e a escala não uniforme `[2, 0.5, 1.25]`. Seu primeiro vértice deve chegar a `[2.25, 2.5, −3.25]` m em Ronin e `[−2.25, 2.5, −3.25]` m no destino. Aplicar a reflexão duas vezes produz uma face geometricamente válida com o ponto de referência do lado errado. A comparação dessa posição detecta o erro. Os demais casos negativos incluem ordem de índices incorreta, normal transformada como vetor comum, inversão extra de V, troca indevida de `w` e reflexão apenas de Z na tangente.

Esta prova matemática roda em Rust. A verificação do comportamento efetivo do glTFast depende do teste EditMode no projeto Unity e do registro da versão do importador.
