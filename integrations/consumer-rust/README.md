# Consumidor Rust de referência

Este workspace tem lockfile próprio. Execute os comandos na raiz do Forge com uma única configuração por vez.

```sh
cargo test --locked --manifest-path integrations/consumer-rust/Cargo.toml --no-default-features --features runtime
cargo test --locked --manifest-path integrations/consumer-rust/Cargo.toml --no-default-features --features authoring
cargo tree --locked --manifest-path integrations/consumer-rust/Cargo.toml --no-default-features --features runtime -e normal
cargo run --locked --manifest-path integrations/consumer-rust/Cargo.toml --no-default-features --features runtime
cargo run --locked --manifest-path integrations/consumer-rust/Cargo.toml --no-default-features --features authoring
```

A configuração padrão `runtime` lê os pares GLB e manifesto de `examples/game` por meio de `ronin-asset-io`. A configuração `authoring` usa `ronin_forge::bake::bake` com as receitas do baú e das portas. Para o herói, ela gera o GLB original em uma pasta temporária e recebe o bundle preparado em memória. Ambas resolvem a raiz de exemplos a partir do manifesto Cargo deste consumidor.

Cada execução emite uma linha JSON com as quatro cenas. O campo `bundle` contém o recurso completo com o modo alfa efetivo do glTF aplicado. O relatório usa IDs estáveis como chaves e inclui duas instâncias, as ligações a malhas, materiais e skins, os LODs e os cantos RGBA das texturas em ordem de leitura a partir do topo esquerdo.

As cinco amostras de cada clipe usam segundos, metros, sistema de mão direita e Y para cima. As matrizes estão em ordem de colunas. Cada pose inclui posições mundiais por primitiva, a normal geométrica do primeiro triângulo de cada primitiva, orientação da transformação e caixas mundiais dos colisores. Os colisores rígidos acompanham o respectivo nó. O colisor do corpo do herói usa a forma de repouso. As caixas de `bounds` da cena medem a pose inicial. As caixas dentro de `poses` medem os vértices efetivamente amostrados.

A simulação em `chest.reload` altera um material, renomeia uma decoração, muda a hierarquia do fecho e reordena os nós. Os IDs da tampa e do clipe mantêm as duas instâncias nas suas posições e fases de reprodução. A troca exige uma revisão válida e ligações compatíveis para as instâncias ativas. O consumidor prepara e valida os dados antes de substituir o recurso em uma única atribuição sob acesso exclusivo. O teste T16 também recusa uma revisão divergente mesmo quando os hashes do par são válidos.
