# E20 · Apresentação em CPU

28/12/2026 · macOS arm64 · Rust 1.98.1 · base E18 `dcdabb8` · antes da integração de E19. Execução local em `engine/`, sem janela, GPU ou dispositivos.

- [x] Os dois temas usam o mesmo modelo. `cargo tree --locked -p ronin-ui` não inclui `ronin-game`. A saída de `ronin schema project` confere com `schemas/project.v1.json`.
- [x] O [teste de troca](../../../engine/crates/ronin-player/src/tests/hud.rs) reutilizou a sessão, o cache, o quadro e o nome de cena `courtyard`. O segundo jogo passou de 0 a 7 pontos. Árvore e pixels coincidiram com um modelo novo, sem aviso, dica, inventário ou desenho anterior. Fora do placar, alfa zero.
- [x] Foco, clique e ações nas duas resoluções. Na jornada, os objetivos e ícones mudaram nos ticks 24, 62, 157, 248 e 322. Aviso de porta trancada no tick 10. O template com outro ID preservou a apresentação e reproduziu o contato de `narrow_gate` no tick 137.

| HUD em memória | BLAKE3 RGBA8 do Santuário | BLAKE3 RGBA8 do placar |
|---|---|---|
| 1280×720 | `a042dc3b1a47d6a40e325a0254b4834dfae773dc542d457dd9d7117f8d8c89a6` | `30e817f39d67d06a1f9da2d645c907450d19fac5d37d9d53ee82fa54d6e4fb8c` |
| 1024×768 | `bebaeb8d163270d6c50f121427ae10391f8544a154a92f194a0bf537c5ca2d25` | `fa109e437b1364f2120f9fee86ca96384e6738ad5a4e3a5423a50509eeedd010` |

```sh
cargo test --offline --locked -p ronin-ui -p ronin-project -- --test-threads=1
cargo test --offline --locked -p ronin-player --lib -- --test-threads=1 --nocapture
cargo test --offline --locked -p ronin-agent --lib build::tests::packaged_configuration_preserves_title_and_presentation -- --exact
```

Passaram 29 testes (20 de UI e projeto, 8 do player e 1 de empacotamento). O teste opcional de atualização de save permaneceu ignorado. Um prazo de VM observado na base ao reiniciar não se repetiu na rodada final em série.

Os binários locais de desenvolvimento executaram `ronin build --target host --release --out <temporário>` em cópias de courtyard (25 arquivos) e lanterns (31). Os dois pacotes preservaram título e apresentação e iniciaram com `ronin-player --headless --silent --frames 1 --json`. Sem alterações em dist. Revalidar o adaptador com o estado de E19.
