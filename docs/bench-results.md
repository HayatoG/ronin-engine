# Medições do Forge no Apple M4

As duas séries usam macOS arm64, 16 GiB de memória, uma thread de benchmark e Rust 1.98.1 em release. Os números abaixo medem CPU. O cache de arquivos do sistema permaneceu ativo. A primeira série usou a revisão `8799d434bd92`. A segunda usou `9f5e45e88a5f`, com leitura do JSON separada do bloco binário no preview, pré-alocação de triângulos e folha de contato alocada só para quatro vistas.

[Protocolo de reprodução](bench.md) · [Primeira série](../.ronin/evidence/M11/baseline.json) · [Segunda série](../.ronin/evidence/M11/optimized.json)

Cada operação teve três aquecimentos. As operações abaixo de 100 ms no aquecimento tiveram 20 repetições. As mais longas tiveram três e o p95 equivale ao máximo nesses casos. O RSS inclui a preparação no subprocesso.

| Cena | Edição fria p50 (ms) | Edição aberta p50 (µs) | Preview p50 (ms) | Preview p95 (ms) | Pico RSS anterior (MiB) | Pico RSS atual (MiB) |
|---|---:|---:|---:|---:|---:|---:|
| grid_10k | 0,348 | 0,230 | 53,920 | 55,168 | 33,969 | 29,875 |
| grid_100k | 1,715 | 0,125 | 67,833 | 68,941 | 247,953 | 40,484 |
| grid_1m | 17,891 | 0,145 | 217,215 | 231,560 | 677,578 | 208,031 |
| instances | 1,758 | 21,167 | 58,139 | 62,852 | 169,906 | 37,422 |
| animated | 0,365 | 1,667 | 62,122 | 65,980 | 37,344 | 30,188 |
| texture | 34,493 | 0,167 | 116,948 | 118,686 | 226,781 | 158,750 |

A edição aberta calcula uma escala local em uma fonte validada. A edição fria inclui leitura e validação. A transação completa exige verificação de preservação e escrita separadas. As medições podem variar com a carga do host. Um desvio isolado de 20% requer outra série para confirmar repetição.

## Teste da edição de uma instância

Em [quatro execuções alternadas](../.ronin/evidence/M11/hot-edit.jsonl) do exemplo `hot_edit`, com três aquecimentos e 100 medições cada, a cena tinha 517 nós. As versões sem o cache de inspeção tiveram medianas de 10,919 e 8,064 ms. Com o cache, as medianas foram 0,057 e 0,058 ms. A fonte passou a reaproveitar a alocação transferida pelo chamador. O teste `cargo test -p ronin-forge --test activity` verifica os contadores de decodificação, reconstrução e simplificação e exerce as rotas de trabalho como controle positivo. O programa de medição pode ser executado com `cargo run --locked --release -p ronin-forge --example hot_edit`.
