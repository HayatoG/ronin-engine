# Construir e revisar peças

```sh
cargo build --locked -p ronin-cli
target/debug/ronin-forge inspect examples/chest/chest.forge.json --json
target/debug/ronin-forge build examples/chest/chest.forge.json --out out/chest.glb
target/debug/ronin-forge build examples/door/door.forge.json --out out/door.glb
cargo test --locked -p ronin-forge --test recipes
cargo xtask verify-assets
```

Cada receita tem um mapa de parâmetros, cores RGBA lineares e um mapa de nós por ID persistente. Uma medida pode ser constante, nome de parâmetro ou expressão afim. Para usar metade da largura menos 8 cm, indique `{"parameter":"width_m","factor":0.5,"add":-0.08}`. A referência `{"part":"lid","field":"size","axis":0}` usa a largura calculada da tampa. Um ciclo interrompe a construção. Veja [o schema](../schemas/recipe.v1.json).

O campo pivot indica a origem no espaço do pai. Offset posiciona o centro da malha em relação ao pivô. A rotação xyzw acontece em torno do pivô. Um group pode reunir nós sem ter geometria própria. Use instance para compartilhar a geometria e array para repetições lineares ou radiais. A cópia espelhada inverte X, winding e sinal da tangente.

O builder mantém geometria por dimensões, perfil, deslocamento local, espelhamento, tipo, semente, unidades e versão de algoritmo. Reutilize o mesmo builder para evitar repetir a triangulação. Ao trocar somente um pivô, as tabelas de vértices continuam válidas. O comando build mantém uma cópia descartável da topologia em .forge/cache junto ao destino. O teto de cache local é 128 MiB. Saídas existentes causam conflito.

O teste T09 compara dois builds completos com o incremental em memória, inclusive bytes exportados. A triangulação suporta perfis simples sem furos. Consulte o diagnóstico da malha para a cobertura de autointerseções. Limites de repouso não cobrem todas as poses de animação.

## Edição de região

```sh
target/debug/ronin-forge select examples/plate/plate.forge.json --part plate --selection examples/plate/top.json --json
target/debug/ronin-forge build examples/plate/plate.forge.json --out out/plate.glb
```

A placa e sua cópia partem da mesma caixa. A lista modifiers.plate aplica o chanfro somente à primeira. A consulta seleciona a face de cima pela normal. Confira count, área, limites locais e a amostra do mapa de origem. Cada operação exige a cardinalidade expected. As seleções por índice de face referem-se à malha original e falham se houver múltiplos descendentes. Para a geração atual use material, região ou normal. A edição cria uma nova malha antes da publicação. O inset e a extrusão exigem uma região plana convexa, sem furos, em uma malha fechada. O corte conserva a região normal · ponto ≤ offset. O chanfro usa distância perpendicular à aresta em cada face de um sólido convexo. Operações [booleanas](booleanas.md) têm feature experimental.
