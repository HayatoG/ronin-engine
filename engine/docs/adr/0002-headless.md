# ADR 0002 · Simulação em CPU

O componente central de [Bevy ECS](https://docs.rs/bevy_ecs/0.20.1/bevy_ecs/) 0.20.1 oferece armazenamento por entidade separado dos plugins de janela do Bevy. Resolvemos apenas a feature `std` diretamente em `ronin-world`. A biblioteca requer Rust 1.95 e usa MIT ou Apache-2.0. O projeto continua com MSRV 1.98. O agendamento de referência executa as barreiras em ordem fixa. Toda identidade durável pertence ao domínio da Engine.

A [árvore mínima](../../../.ronin/evidence/E02/sim-tree.txt) usa `glam` 0.30.10 como o Forge. Uma versão de `glam` em dependências opcionais do lockfile não entra no caminho de simulação medido. Os limites do ECS usam arrays e uma convenção única de matrizes em colunas. A interface lê `clap` 4.6.10 (Rust 1.85, MIT ou Apache-2.0) no executável de ferramentas. O player não depende dessa interface.

Medi separadamente a compilação das dependências do perfil mínimo em release após E01, com o cache de compilação existente. Foram 14,64 s de relógio e RSS máximo informado de 999 178 240 bytes. Consulte o [log](../../../.ronin/evidence/E02/dependencies.log). Esse tempo exclui a implementação das regras do jogo. Para examinar seleção de features use [Cargo](https://doc.rust-lang.org/cargo/reference/features.html) e `cargo tree --locked -p ronin-sim -e features --no-default-features`.

## Invariantes

- Um tick de referência equivale a 1/60 s. O agendamento não lê tempo da máquina para decidir regras. O acumulador de apresentação mede o atraso e limita a recuperação por quadro.
- IDs públicos são strings e o digest ordena o estado autoritativo. Não serialize o identificador de armazenamento de Bevy, endereços, FPS ou horário.
- A reprodutibilidade vale para o mesmo executável, plataforma, conteúdo, configuração, seed e entradas. Um hash de estado lógico não certifica a memória de um solver de física.
- O [teste de fronteira](../../xtask/tests/world.rs) compara os mundos em posições métricas e exige erro máximo de 0,00001 nos componentes das matrizes do conjunto de referência. O [teste de processo](../../crates/ronin-cli/tests/process.rs) confere a visibilidade de uma ação no tick solicitado.

## Interface CPU

```sh
cargo build --locked -p ronin-cli
target/debug/ronin capabilities --json
target/debug/ronin inspect --component Transform --json
target/debug/ronin inspect --entity player --json
target/debug/ronin simulate --seed 48291 --ticks 3600 --headless --json
target/debug/ronin simulate --ticks 184 --input examples/input.json --json
cargo xtask test-headless
```

As entradas são quadros inteiros descritos por tick a partir de 1. Uma lacuna significa controles neutros. Mantenha uma ação em cada tick em que deve continuar pressionada. O arquivo de entrada pode ter até 16 MiB. A chamada permite até um milhão de ticks. O processo termina em caso de ticks repetidos, inválidos ou fora do intervalo.
