# E19 · Regras do Santuário

Base `dcdabb8` (E18). macOS arm64, Rust 1.98.1, Node 26.15.1, npm 11.21.3, perfil debug. Execução local headless, sem janela, dispositivos ou GPU. A revisão desta entrega pode ser consultada com `git log -1 -- .ronin/evidence/E19/report.md`.

## Prova por entradas

O teste `e18_input_tapes_match_events_collisions_and_final_state` leu as três [fitas de E18](../E18/) com seed 48291. Nos 840 ticks conferiu os hashes das entradas, eventos e posições, primeiro contato, 25 asserções e todos os campos finais da [referência](../E18/reference.json) exceto revisão e digest, que mudam com a build. As três novas gravações em cópia temporária também passaram em replay estrito, com os mesmos digests das execuções por entradas.

| Fita | Eventos e colisão | Estado final |
|---|---|---|
| complete_run | Chave 24, abertura 62, passagem de player por gate_frame em sentido forward 157, selo 248, entrega 322. Sem contato com o portão. | Vitória em 360, chave e selo zerados, dois clipes concluídos. |
| locked_gate | Recusa sem chave em 10. Sem contato nem passagem. | Fechado em 120, sem itens ou clipes. |
| narrow_gate | Chave 24, abertura 62, contato gate_frame/pillar_left em 137, recusas 248 e 322. | Aberto em 360, vão de 0,65 m, sem passagem, selo ou vitória. |

[Casos adicionais](../../../engine/crates/ronin-game/tests/gameplay.rs) cobrem cinco IDs renomeados, três volumes no percurso incluindo um girado, duas instâncias animadas, eventos homônimos com destinos distintos, interações repetidas e projeto vazio. Um [save v1](../../../engine/crates/ronin-game/tests/fixtures/save-v1.json) gerado em E18 no tick 152 migrou em memória, foi salvo em v2 em outro arquivo e retomou a passagem em 157 e a vitória em 322. A [migração do jogo](../../../engine/examples/courtyard/migrations/save-v1.json) fixa as revisões de origem e destino. O arquivo original ficou intacto.

Passaram os 20 testes de `ronin-game`, três do SDK incluindo TypeScript estrito, a comparação das fitas e a troca de asset com duas poses independentes em CPU. Em cópia de `lanterns`, `ronin test --scenario complete_run --headless --json` terminou em 356 ticks com vitória e três lanternas. O estado não continha itens, flags de progressão ou contadores do Santuário.

## Reprodução em `engine/`

```sh
(cd tools/ts && npm_config_offline=true npm ci --ignore-scripts --no-audit --no-fund)
cargo test --offline --locked -p ronin-sdk -- --include-ignored
cargo test --offline --locked -j 2 -p ronin-game -- --test-threads=1
cargo test --offline --locked -j 2 -p xtask --bin xtask -- e18_input live_swap_is_atomic --nocapture --test-threads=1
cargo build --offline --locked -j 2 -p ronin-cli -p xtask
```

A primeira tentativa de gravar locked_gate durante a compilação atingiu o prazo da VM. A repetição passou sem mudar os limites. A suíte geral, E20 e o SDK v2 ficam para a integração posterior.
