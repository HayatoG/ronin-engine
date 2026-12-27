# Janela e capturas

Em `engine/`, compilar com `cargo build --locked -p ronin-cli`. Executar, por exemplo,

```bash
target/debug/ronin --root examples/courtyard play
target/debug/ronin --root examples/courtyard capture --scenario complete_run --tick 184 --camera player --out target/frame.png
cargo xtask test-render
```

WASD ou setas movem. Mouse orienta. E ou clique esquerdo interage. Para inspeção, selecionar `--camera overview` ou `--camera orthographic`, `--width`, `--height` e `--no-shadows`. Sem cenário, avançar ticks aplica controles neutros. Com `--frames 8` a janela apresenta oito quadros e exercita o redimensionamento.

A janela usa a textura de cor do mesmo passe de renderização que a captura. Os três alvos compartilham profundidade e tratamento de alpha mask. A sombra direcional usa uma câmera ortográfica e 2048 × 2048 texels. Materiais aceitam um conjunto UV compartilhado pelos seus mapas. Combinações de conjuntos diferentes produzem `E_UNSUPPORTED`. A contagem de memória ignora o driver, pipelines e transferências temporárias.

As origens das imagens ficam no canto superior esquerdo. A captura grava cor sRGB em PNG, IDs em `.ids.png` com valor R + 256 G + 65536 B (zero para fundo), profundidade da GPU entre 0 e 1 em `.depth.f32` little-endian e prévia de 16 bits em `.depth.png`. O JSON traz matriz de projeção e vista em colunas, IDs, contagens e BLAKE3 dos buffers sem padding. Para obter a posição de mundo, transformar (2(x+0,5)/largura−1, 1−2(y+0,5)/altura, profundidade, 1) pela inversa da matriz e dividir por w.

`test-render` usa GPU, testa oclusão com duas superfícies, compara profundidade e quadrante contra projeção analítica, redimensiona os alvos, mantém uma leitura pendente ao desenhar outro quadro e recria o dispositivo. O teste de máscara vazia verifica o erro `E_NO_RENDER_ADAPTER` sem inicializar um dispositivo. A simulação e os testes de CPU rodam separadamente.
