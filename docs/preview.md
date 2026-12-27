# Prévia local

```sh
cargo run --locked -p ronin-cli -- build examples/chest/chest.forge.json --out out/chest.glb
cargo run --locked -p ronin-cli -- preview out/chest.glb --backend cpu --views front,side,top,iso --out out/cpu
cargo run --locked -p ronin-cli --features gpu -- preview out/chest.glb --backend wgpu --views iso --out out/metal
```

A pose usa o primeiro clipe e o instante em segundos de `--time`. Use o arquivo objects.json para identificar o objeto de `--selection`. O valor do mapa corresponde a R + 256G + 65536B. Zero indica fundo. Profundidade mais clara indica menor distância. As normais geométricas estão no espaço global.

O backend CPU aplica cor base, textura sRGB, rugosidade e metalicidade. A GPU usa fatores PBR e cores por vértice. Os mapas auxiliares vêm do caminho CPU. Transparência é aproximada e mapas de normal e oclusão são preservados para exportação. A opção auto permite voltar à CPU caso o adaptador esteja indisponível. Falhas de validação do shader são erros.

O modificador project_uv aceita planar (XZ), box (ilhas separadas por face) e cylindrical (Y). O histórico registra a projeção explícita. O sinal da tangente é calculado das derivadas locais. A análise de UV usa eixos de separação em pares de triângulos e diferencia contato de sobreposição. O limite de 20 milhões de pares evita trabalhos ilimitados.

O [comparativo](../.ronin/evidence/M07/comparison.png) mostra a fixture analítica original em cima e a revista embaixo, nos instantes 0, 0,5 e 1 s. O [detalhe](../.ronin/evidence/M07/helmet-detail.png) isola a geometria afetada com a mesma câmera nos seis quadros.
