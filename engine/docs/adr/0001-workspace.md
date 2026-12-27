# ADR 0001 · Workspace independente e contrato do Forge

**Decisão de E00.** Manter a Engine em `engine/`, com [workspace](../../Cargo.toml), [lockfile](../../Cargo.lock), [alias local](../../.cargo/config.toml) e diretório de compilação próprios. Usar o [contrato do Forge](../forge-contract.md) por caminho relativo. Manter o primeiro teste de integração em CPU, sem janela, GPU, áudio ou serviço remoto.

## Contexto

A primeira prova precisa distinguir uma divergência entre o conteúdo de autoria e o publicado de um problema de renderização ou de física. O workspace começa com `ronin-forge-bridge` e `xtask` na versão `1.0.0-rc.1`. O primeiro reúne autoria e distribuição para comparação. O segundo executa as verificações. O Forge continua dono de `AssetBundle`, do leitor GLB e do bake. Uma segunda representação desses dados exigiria repetir as regras de referências, deformação e preservação.

O manifesto usa o resolvedor Cargo 3, edição Rust 2024, `rust-version = "1.98"` e `publish = false`. O [toolchain do repositório](../../../rust-toolchain.toml) fixa Rust 1.98.1 com Clippy e rustfmt. O ambiente observado tem rustc 1.98.1, Cargo 1.98.1, LLVM 22.1.8 e alvo `aarch64-apple-darwin`. A versão mínima declarada é 1.98. O ensaio local usa a revisão 1.98.1. A raiz define `unsafe_code = "forbid"` para os membros que herdam seus lints e `debug = 1` nos perfis Cargo `dev` e `test`.

## Resolução inicial

O levantamento offline usa os manifestos de E00 da revisão `1779ae0`. O BLAKE3 do lockfile resolvido nesse levantamento é `27e713a2413a95d2689a5e63fdb0215269468b55ba87793ca719d0decb47e50d`. É uma fotografia da fronteira inicial. Novos marcos podem alterar a árvore.

| Seleção | Engine | Forge 1.0.0 | Pacotes externos | Total |
| --- | ---: | ---: | ---: | ---: |
| Lockfile, todas as plataformas | 2 | 10 | 68 | 80 |
| Resolução padrão para macOS arm64 | 2 | 10 | 61 | 73 |

Há uma única identidade Cargo para `ronin-asset` 1.0.0 e uma para `glam` 0.30.10. A autoria habilita `ronin-asset/schema` ao unificar as features da comparação. A [prova independente](../forge-contract.md) verifica o perfil de execução em outra invocação. Duplicatas transitivas de `syn` e `miniz_oxide` não atravessam a interface de assets.

| Área | Resolução efetiva no alvo | MSRV declarada pelos pacotes | Decisão |
| --- | --- | --- | --- |
| Matemática | `glam` 0.30.10 com `std` | 1.68.2 | Compartilhar matrizes e quaternions do contrato. |
| Dados e esquemas | `serde` 1.0.230, `serde_json` 1.0.157, `schemars` 1.2.3 | 1.71, 1.71, 1.74 | Preservar `derive`, `rc` e `float_roundtrip`. Os esquemas entram pela autoria. |
| Diagnósticos e temporários | `anyhow` 1.0.105 e `tempfile` 3.27.0 | 1.68 e 1.63 | Usar no bridge e nas tarefas locais que precisam dessas dependências. |
| Integridade | `blake3` 1.8.9 com `std` | Não declarada | Reutilizar o algoritmo do manifesto e do inventário Forge. |
| GLB | `gltf` e `gltf-json` 1.4.1, `imagesize` 0.13.0 | 1.61, 1.61 e ausente | Manter o leitor compartilhado. `gltf` ativa `extras`, `names` e `utils`. |
| Imagens em CPU | `image` 0.25.10, `png` 0.18.1 e `zune-jpeg` 0.5.19 | 1.88.0, 1.73 e 1.77.1 | A autoria usa PNG e JPEG. O leitor de distribuição mantém os bytes codificados compartilhados. |

O maior mínimo externo declarado no alvo é Rust 1.88.0, de `image`. Dez pacotes externos omitem `rust_version` nos metadados. Essa ausência impede deduzir um mínimo global só por inspeção dos manifestos.

## Backends e limites

A comparação usa o caminho CPU do Forge. A árvore contém `ronin-preview` por meio de `ronin-forge`, com a feature `gpu` desativada. A disponibilidade de Metal no ensaio anterior do Forge pertence àquele executável. O workspace E00 ainda não seleciona um backend gráfico de jogo. A resolução de `flate2` 1.1.11 inclui `rust_backend`, `miniz_oxide` e detecção em execução. `zune-jpeg` habilita `neon` e `x86` nas features do pacote. A lista de features não comprova execução de instruções específicas. `rustix` 1.1.7 disponibiliza o acesso local a arquivos no alvo verificado.

As bibliotecas abaixo seguem em avaliação. A existência de uma entrada em `workspace.dependencies` ou de um teste no Forge não fecha a escolha da Engine.

| Marco | Opção | Prova para decidir pela continuidade |
| --- | --- | --- |
| E02 | `bevy_ecs` isolado | Repetir ticks sem plugins de janela, preservando IDs próprios e a ordem dos comandos. |
| E04 | `rapier3d` | Medir a repetição do passo fixo e o erro das trajetórias em ambientes distintos. |
| E05 | `wgpu`, WGSL e `winit` | Capturar sem superfície e desenhar em janela, com redimensionamento e suspensão. Relatar `E_NO_RENDER_ADAPTER` se faltar adaptador. |
| E07 | `kira` ou backend de áudio isolado | Testar evento único após pausa e simulação sem abrir dispositivo. |
| E08 | TypeScript e QuickJS via `rquickjs` | Medir carga, memória e interrupção do código empacotado, sem processo Node no jogador. |
| E10 | `clap`, `tracing` e `rmcp` | Comparar a mesma operação por Rust, CLI e MCP e medir o custo dos adaptadores. |

Manter o agendamento da simulação independente de um executor assíncrono. Os perfis funcionais `sim`, `capture`, `desktop`, `authoring` e `agent` descrevem fronteiras de dependência previstas. Cada perfil precisa de prova própria de compilação e execução quando for implementado.

## Licenças registradas no Cargo

Os 12 pacotes por caminho local não declaram licença pública nos manifestos desta resolução. A [decisão do titular](../../../LICENSE-STATUS.md) continua pendente para Forge e Engine. A tabela preserva as expressões de licença declaradas pelos 61 pacotes externos da seleção macOS, contando versões distintas separadamente.

| Expressão declarada | Quantidade | Pacotes e versões |
| --- | ---: | --- |
| `MIT OR Apache-2.0` | 8 | `anyhow 1.0.105`, `arrayvec 0.7.9`, `bitflags 2.13.2`, `cc 1.16.0`, `cfg-if 1.0.5`, `crc32fast 1.5.6`, `dyn-clone 1.0.20`, `errno 0.3.15` |
| `MIT OR Apache-2.0` | 8 | `fdeflate 0.3.7`, `find-msvc-tools 0.1.18`, `flate2 1.1.11`, `getrandom 0.4.4`, `glam 0.30.10`, `gltf 1.4.1`, `gltf-derive 1.4.1`, `gltf-json 1.4.1` |
| `MIT OR Apache-2.0` | 8 | `image 0.25.10`, `itoa 1.0.19`, `lazy_static 1.5.1`, `libc 0.2.192`, `num-traits 0.2.19`, `once_cell 1.21.4`, `png 0.18.1`, `proc-macro2 1.0.112` |
| `MIT OR Apache-2.0` | 8 | `quote 1.0.47`, `ref-cast 1.0.27`, `ref-cast-impl 1.0.27`, `rustversion 1.0.23`, `serde 1.0.230`, `serde_core 1.0.230`, `serde_derive 1.0.230`, `serde_derive_internals 0.30.0` |
| `MIT OR Apache-2.0` | 5 | `serde_json 1.0.157`, `shlex 2.0.1`, `syn 2.0.119`, `syn 3.0.11`, `tempfile 3.27.0` |
| `MIT` | 6 | `imagesize 0.13.0`, `inflections 1.1.1`, `schemars 1.2.3`, `schemars_derive 1.2.3`, `simd-adler32 0.3.10`, `zmij 1.0.23` |
| `Unlicense OR MIT` | 3 | `byteorder 1.5.1`, `byteorder-lite 0.1.0`, `memchr 2.8.4` |
| `Apache-2.0 OR MIT` | 2 | `autocfg 1.5.2`, `fastrand 2.5.0` |
| `BSD-3-Clause OR Apache-2.0` | 2 | `moxcms 0.8.2`, `pxfm 0.2.4` |
| `MIT OR Apache-2.0 OR Zlib` | 2 | `zune-core 0.5.6`, `zune-jpeg 0.5.19` |
| `MIT OR Zlib OR Apache-2.0` | 2 | `miniz_oxide 0.8.9`, `miniz_oxide 0.9.1` |
| `(MIT OR Apache-2.0) AND Unicode-3.0` | 1 | `unicode-ident 1.0.27` |
| `0BSD OR MIT OR Apache-2.0` | 1 | `adler2 2.0.1` |
| `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | 1 | `rustix 1.1.7` |
| `CC0-1.0 OR Apache-2.0 OR Apache-2.0 WITH LLVM-exception` | 1 | `blake3 1.8.9` |
| `CC0-1.0 OR MIT-0 OR Apache-2.0` | 1 | `constant_time_eq 0.6.2` |
| `Zlib` | 1 | `zlib-rs 0.6.10` |
| `Zlib OR Apache-2.0 OR MIT` | 1 | `bytemuck 1.25.2` |

A resolução sem filtro de plataforma acrescenta sete entradas. A tabela abaixo separa essas alternativas das dependências do alvo local.

| Expressão declarada | Quantidade | Pacotes e versões |
| --- | ---: | --- |
| `MIT OR Apache-2.0` | 5 | `cpufeatures 0.3.2`, `windows-link 0.2.1`, `windows-link 0.101.0`, `windows-sys 0.61.2`, `windows-sys 0.101.0` |
| `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | 1 | `linux-raw-sys 0.12.1` |
| `MIT OR Apache-2.0 OR LGPL-2.1-or-later` | 1 | `r-efi 7.2.0` |

O [inventário do Forge](../../../docs/licenses.md) cobre o pacote de CPU daquele projeto. Antes de distribuir um binário da Engine, gerar o inventário do alvo e das features efetivamente usados, incluindo bindings, avisos e bibliotecas nativas. A listagem de metadados Cargo não substitui essa conferência.

## Reproduzir a decisão

Execute a partir de `engine/` com a revisão correspondente e o cache preparado. O filtro de plataforma limita a resolução de dependências. Ele não executa um alvo remoto.

```sh
rustc -Vv
cargo --version
cargo xtask inventory
cargo metadata --offline --locked --format-version 1 --filter-platform aarch64-apple-darwin
cargo metadata --offline --locked --format-version 1
cargo tree --offline --locked --workspace --target aarch64-apple-darwin -e normal,build
cargo test --offline --locked -p ronin-forge-bridge --test boundary
cargo xtask verify-forge
```

A decisão é conservar o workspace separado e o vínculo nativo de caminho. Reavaliar se a árvore passar a resolver dois contratos incompatíveis, se as poses ou referências divergirem ou se uma dependência de autoria entrar no consumidor de execução. A execução nativa em Linux e Windows continua sem evidência nesta etapa.

### Medição local de E00

Em 27/12/2026, no Apple M4 arm64, executei `cargo test --locked --offline -p ronin-forge-bridge` com `CARGO_TARGET_DIR` vazio e registry já baixado. Cargo compilou o perfil test em 17,54 s. O processo terminou em 18,40 s, com RSS máximo relatado por `/usr/bin/time -lp` de 598 507 520 bytes. Este número corresponde à execução registrada e não representa a soma simultânea de todos os processos. Os três testes passaram. Uma execução de desenvolvimento de todo o workspace também incluiu os dois testes do verificador.

Consulte a [medição](../../../.ronin/evidence/E00/cold.log), o [inventário resolvido](../../../.ronin/evidence/E00/inventory.json) e o [relatório da ponte](../../../.ronin/evidence/E00/verify-forge.json).
