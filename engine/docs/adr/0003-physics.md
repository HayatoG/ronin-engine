# ADR 0003 · Passagem pelo portão

[Rapier 3D 0.36.1](https://docs.rs/rapier3d/0.36.1/rapier3d/) com Apache-2.0 e MSRV 1.86 fica atrás de `ronin-physics`. O perfil ativa `enhanced-determinism` e não ativa execução paralela do solver. A [documentação de determinismo](https://rapier.rs/docs/user_guides/rust/determinism/) descreve os requisitos. A verificação cobre o mesmo ambiente.

A cena define os corpos fixos. O clipe move os corpos cinemáticos antes de cada passo. A física fornece a pose dos corpos dinâmicos. O controlador opera a 60 Hz em metros com velocidade de até 3 m/s, altura de 1,80 m, raio de 0,35 m e margem de 0,02 m por lado. O vão mínimo geométrico é 0,74 m. Os pilares vêm das caixas do Forge. Os ladrilhos usam uma superfície física plana contínua e limites laterais para impedir o contorno.

No primeiro ensaio a cápsula por vezes parava em movimento tangencial, com perda de até 0,25 m no percurso de 6 m. A correção alinha o apoio no piso horizontal verificado pela consulta vertical. Os [testes do controlador](../../crates/ronin-physics/tests/controller.rs) cobrem também parede fina, rampa, degrau, contatos e filtros.

## Reproduzir

```sh
cargo build -p ronin-cli --locked --release
target/release/ronin test --root examples/courtyard --scenario locked_gate --json
target/release/ronin test --root examples/courtyard --scenario narrow_gate --json
target/release/ronin simulate --root examples/courtyard --scenario complete_run --seed 48291 --headless --json
cargo run --release -p xtask --locked -- test-journey
```

O [gravador](../../crates/ronin-game/examples/route.rs) só imprime uma sequência após a vitória. Os [inputs protegidos](../../fixtures/winning-inputs.json) foram congelados antes da comparação. No [formato de cenário](../../schemas/scenario.v1.json), cada ação mantém o nível até a mudança seguinte. A ação `interact` exige soltar antes de pressionar novamente.

O ensaio executa a sequência sobre a porta larga, a estreita e uma cópia privada da estreita reprocessada pelo Forge com largura de 0,90 m. Compara a trajetória, os eventos e o inventário corrigidos com a referência. A avaliação negativa da travessia estreita exige contato com o portão após a abertura. O erro esperado da jornada completa continua no [relatório](../../../.ronin/evidence/E04/journey.json). A comparação entre revisões não afirma igualdade do digest de conteúdo.
