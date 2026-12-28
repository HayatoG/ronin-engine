# Inventário de licenças do Ronin Forge

O material original do Ronin adota [MIT ou Apache-2.0](../LICENSE-STATUS.md), à escolha do destinatário. Esta revisão técnica cobre a instalação local do executável de CPU `ronin-forge` para `aarch64-apple-darwin`. O pacote inclui o [arquivo de avisos](../THIRD_PARTY_NOTICES.txt). As cenas de teste são originais e constam no [manifesto de fixtures](../fixtures/manifest.json). A entrega de desenvolvimento preserva essas fontes e não publica pacotes.

## Procedimento reproduzível

Use Python 3.11 ou superior com a biblioteca padrão, o toolchain fixado em `rust-toolchain.toml`, Cargo e npm. O gerador usa os arquivos `.crate` no cache do Cargo, os documentos de licença da biblioteca padrão em `share/doc/rust` do sysroot e a entrada do validador no cache npm. Ele funciona offline. Em um ambiente sem cache, prepare as dependências fixadas antes da verificação.

```sh
cargo fetch --locked
npm ci --prefix tools/validator --ignore-scripts --no-audit --no-fund
```

Na raiz do repositório, regenere os arquivos quando as dependências mudarem. O modo de conferência mantém os originais intactos. A opção `--binary` verifica a arquitetura e as bibliotecas carregadas pelo executável local.

```sh
python3 tools/licenses/generate.py --write
python3 tools/licenses/generate.py --check
cargo build --release --locked --offline -p ronin-cli
python3 tools/licenses/generate.py --check --binary target/release/ronin-forge
```

O gerador cruza `cargo metadata --locked --offline --all-features` com o lockfile. Confere o SHA-256 de cada pacote registrado, compara os arquivos de aviso extraídos com os instalados e preserva os textos distintos em um apêndice comum. As chaves entre colchetes correspondem aos 20 primeiros dígitos hexadecimais do SHA-256 dos textos normalizados. A normalização ajusta finais de linha e espaços finais. O inventário conserva as expressões Cargo e inclui as alternativas encontradas. O aviso Unicode de `unicode-ident` acompanha as demais licenças dessa biblioteca.

## Alcance da análise

A classificação usa `cargo tree --locked --offline --target aarch64-apple-darwin`. Um pacote usado em vários contextos aparece no primeiro grupo aplicável.

- **CPU** inclui as dependências normais de `ronin-cli` com as funções padrão, selecionadas por `--edges normal,no-proc-macro`.
- **Build** reúne o acréscimo de `--edges normal,build`, inclusive os geradores de código e macros procedurais.
- **GPU** reúne o acréscimo de `--features gpu` com as mesmas arestas. O pacote de CPU mantém o renderizador gráfico opcional desativado.
- **Dev** reúne o acréscimo de `--workspace --all-features --edges normal,build,dev`, inclusive ferramentas de teste.
- **Other** reúne os demais pacotes do lockfile, inclusive condicionais de outras plataformas. A alternativa LGPL declarada por `r-efi` está neste grupo.

Uma entrada com texto indica que o pacote contém arquivo de licença ou de cópia na raiz. O gerador também coleta arquivos de avisos, autores e copyright. A lista descreve a resolução Cargo. A ligação final pode excluir código não utilizado. Anotações em código individual, dependências não declaradas nos manifestos e direitos de terceiros sobre novos assets exigem análise própria antes de uma distribuição pública. Falta de texto no conjunto CPU ou Build interrompe a geração.

## Componentes nativos

Na build release local para macOS ARM64, `file` identificou um executável Mach-O arm64. `otool -L` mostrou `/usr/lib/libSystem.B.dylib` e `/usr/lib/libiconv.2.dylib`, fornecidos pelo sistema. A saída do build de `blake3` registrou `rustc-link-lib=static=blake3_neon`. O código NEON acompanha o próprio pacote BLAKE3. O compilador C, o SDK Apple e as bibliotecas do sistema ficam instalados no ambiente de compilação ou execução.

A opção gráfica ativa `wgpu` e bindings de APIs nativas. Para um novo pacote com GPU, repetir a inspeção de bibliotecas e revisar os avisos das dependências condicionais, incluindo os bindings Objective-C no macOS. O mesmo vale para os caminhos Vulkan e DirectX em outros sistemas. A conferência local de CPU não cobre esses artefatos.

## Ferramentas e validação

- **Rust 1.98.1** acompanha a distribuição do toolchain com termos MIT ou Apache-2.0 e exceções listadas em seus próprios documentos. O gerador incorpora o conteúdo de `COPYRIGHT-library.html` da biblioteca padrão, inclusive avisos de outras configurações e dependências indiretas do toolchain. Essa seção é mais ampla que a árvore Cargo do executável.
- **glTF Validator 2.0.0-dev.3.10** é ferramenta de teste externa. Seu [lock npm](../tools/validator/package-lock.json) declara Apache-2.0. O gerador executa `npm ci` offline em diretório temporário com scripts desativados. Preserva `LICENSE` e `NOTICES`, inclusive atribuições do Dart, no arquivo de avisos.
- **Node.js 26.15.1** declara MIT para o núcleo e separa as dependências em seu arquivo `LICENSE`. O `LICENSE` local do **npm 11.21.3** declara Artistic License 2.0 para o aplicativo. O **Python 3.14.3** usado na geração traz PSF License Version 2 e avisos adicionais no `LICENSE.txt` da biblioteca padrão. Essas ferramentas são externas ao pacote.
- **Unity** usa o projeto de integração isolado. O [lock de pacotes](../integrations/unity/Packages/packages-lock.json) fixa o importador glTFast 6.21.0, Newtonsoft JSON 3.2.2, Test Framework 1.9.0 e suas dependências para o editor 6000.7.1f1. Os termos do editor e os arquivos de licença e avisos de cada pacote precisam de revisão separada em qualquer redistribuição desse ambiente. O pacote local do Forge não inclui o editor nem o conteúdo do registro Unity.
- **Consumidor Rust** mantém seu [lockfile independente](../integrations/consumer-rust/Cargo.lock). O gerador exige correspondência dos pacotes externos por nome, versão e checksum no inventário do Forge. A classificação abaixo segue a árvore da CLI. A Engine gera inventários separados para o player e o SDK.

## Dados extraídos

<!-- BEGIN CARGO REPORT -->

O lockfile do Forge contém 173 pacotes externos distintos por nome e versão.
Os 68 pacotes externos do consumidor Rust coincidem em versão e checksum com este conjunto.

| Grupo | Pacotes |
|---|---:|
| CPU | 56 |
| Build | 18 |
| GPU | 47 |
| Dev | 1 |
| Other | 51 |

Os arquivos publicados dos pacotes a seguir não incluem um texto de licença próprio na raiz.
A conferência dessas opções continua pendente para uma distribuição que as use.

`block2`, `dispatch2`, `objc2`, `objc2-core-foundation`, `objc2-core-graphics`, `objc2-encode`, `objc2-foundation`, `objc2-io-surface`, `objc2-metal`, `objc2-quartz-core`, `profiling`, `r-efi`, `spirv`.

| Pacote | Versão | Grupo | Declaração Cargo | Texto |
|---|---|---|---|---|
| adler2 | 2.0.1 | CPU | 0BSD OR MIT OR Apache-2.0 | sim |
| allocator-api2 | 0.2.22 | Other | MIT OR Apache-2.0 | sim |
| android_system_properties | 0.1.7 | Other | MIT OR Apache-2.0 | sim |
| anstream | 1.0.1 | CPU | MIT OR Apache-2.0 | sim |
| anstyle | 1.0.15 | CPU | MIT OR Apache-2.0 | sim |
| anstyle-parse | 1.0.1 | CPU | MIT OR Apache-2.0 | sim |
| anstyle-query | 1.1.6 | CPU | MIT OR Apache-2.0 | sim |
| anstyle-wincon | 3.0.12 | Other | MIT OR Apache-2.0 | sim |
| anyhow | 1.0.105 | CPU | MIT OR Apache-2.0 | sim |
| arrayvec | 0.7.9 | CPU | MIT OR Apache-2.0 | sim |
| ash | 0.38.0+1.3.281 | Other | MIT OR Apache-2.0 | sim |
| autocfg | 1.5.2 | Build | Apache-2.0 OR MIT | sim |
| base64 | 0.22.1 | CPU | MIT OR Apache-2.0 | sim |
| bit-set | 0.10.0 | GPU | Apache-2.0 OR MIT | sim |
| bit-vec | 0.9.1 | GPU | Apache-2.0 OR MIT | sim |
| bitflags | 2.13.2 | CPU | MIT OR Apache-2.0 | sim |
| blake3 | 1.8.9 | CPU | CC0-1.0 OR Apache-2.0 OR Apache-2.0 WITH LLVM-exception | sim |
| block2 | 0.6.2 | GPU | MIT | pendente |
| bumpalo | 3.20.4 | Other | MIT OR Apache-2.0 | sim |
| bytemuck | 1.25.2 | CPU | Zlib OR Apache-2.0 OR MIT | sim |
| bytemuck_derive | 1.12.1 | GPU | Zlib OR Apache-2.0 OR MIT | sim |
| byteorder | 1.5.1 | CPU | Unlicense OR MIT | sim |
| byteorder-lite | 0.1.0 | CPU | Unlicense OR MIT | sim |
| cc | 1.16.0 | Build | MIT OR Apache-2.0 | sim |
| cfg-if | 1.0.5 | CPU | MIT OR Apache-2.0 | sim |
| cfg_aliases | 0.2.2 | GPU | MIT | sim |
| clap | 4.6.10 | CPU | MIT OR Apache-2.0 | sim |
| clap_builder | 4.6.10 | CPU | MIT OR Apache-2.0 | sim |
| clap_derive | 4.6.9 | Build | MIT OR Apache-2.0 | sim |
| clap_lex | 1.1.2 | CPU | MIT OR Apache-2.0 | sim |
| codespan-reporting | 0.13.1 | GPU | Apache-2.0 | sim |
| colorchoice | 1.0.6 | CPU | MIT OR Apache-2.0 | sim |
| constant_time_eq | 0.6.2 | CPU | CC0-1.0 OR MIT-0 OR Apache-2.0 | sim |
| cpufeatures | 0.3.2 | Other | MIT OR Apache-2.0 | sim |
| crc32fast | 1.5.6 | CPU | MIT OR Apache-2.0 | sim |
| crunchy | 0.2.4 | Other | MIT | sim |
| dispatch2 | 0.3.1 | Other | Zlib OR Apache-2.0 OR MIT | pendente |
| document-features | 0.2.12 | GPU | MIT OR Apache-2.0 | sim |
| dyn-clone | 1.0.20 | CPU | MIT OR Apache-2.0 | sim |
| equivalent | 1.0.3 | GPU | Apache-2.0 OR MIT | sim |
| errno | 0.3.15 | CPU | MIT OR Apache-2.0 | sim |
| fastrand | 2.5.0 | CPU | Apache-2.0 OR MIT | sim |
| fdeflate | 0.3.7 | CPU | MIT OR Apache-2.0 | sim |
| find-msvc-tools | 0.1.18 | Build | MIT OR Apache-2.0 | sim |
| flate2 | 1.1.11 | CPU | MIT OR Apache-2.0 | sim |
| foldhash | 0.2.0 | GPU | Zlib | sim |
| futures-core | 0.3.34 | Other | MIT OR Apache-2.0 | sim |
| futures-task | 0.3.34 | Other | MIT OR Apache-2.0 | sim |
| futures-util | 0.3.34 | Other | MIT OR Apache-2.0 | sim |
| getrandom | 0.4.4 | CPU | MIT OR Apache-2.0 | sim |
| glam | 0.30.10 | CPU | MIT OR Apache-2.0 | sim |
| gltf | 1.4.1 | CPU | MIT OR Apache-2.0 | sim |
| gltf-derive | 1.4.1 | Build | MIT OR Apache-2.0 | sim |
| gltf-json | 1.4.1 | CPU | MIT OR Apache-2.0 | sim |
| gpu-allocator | 0.28.0 | Other | MIT OR Apache-2.0 | sim |
| half | 2.7.1 | GPU | MIT OR Apache-2.0 | sim |
| hashbrown | 0.16.1 | Other | MIT OR Apache-2.0 | sim |
| hashbrown | 0.17.2 | GPU | MIT OR Apache-2.0 | sim |
| heck | 0.5.0 | Build | MIT OR Apache-2.0 | sim |
| image | 0.25.10 | CPU | MIT OR Apache-2.0 | sim |
| imagesize | 0.13.0 | CPU | MIT | sim |
| indexmap | 2.15.0 | GPU | Apache-2.0 OR MIT | sim |
| inflections | 1.1.1 | Build | MIT | sim |
| is_terminal_polyfill | 1.70.2 | CPU | MIT OR Apache-2.0 | sim |
| itoa | 1.0.19 | CPU | MIT OR Apache-2.0 | sim |
| js-sys | 0.3.108 | Other | MIT OR Apache-2.0 | sim |
| lazy_static | 1.5.1 | CPU | MIT OR Apache-2.0 | sim |
| libc | 0.2.192 | CPU | MIT OR Apache-2.0 | sim |
| libloading | 0.8.9 | GPU | ISC | sim |
| libm | 0.2.16 | GPU | MIT | sim |
| linux-raw-sys | 0.12.1 | Other | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | sim |
| litrs | 1.1.0 | GPU | MIT OR Apache-2.0 | sim |
| lock_api | 0.4.14 | GPU | MIT OR Apache-2.0 | sim |
| log | 0.4.35 | GPU | MIT OR Apache-2.0 | sim |
| memchr | 2.8.4 | CPU | Unlicense OR MIT | sim |
| miniz_oxide | 0.8.9 | CPU | MIT OR Zlib OR Apache-2.0 | sim |
| miniz_oxide | 0.9.1 | CPU | MIT OR Zlib OR Apache-2.0 | sim |
| moxcms | 0.8.2 | CPU | BSD-3-Clause OR Apache-2.0 | sim |
| naga | 30.0.2 | GPU | MIT OR Apache-2.0 | sim |
| naga-types | 30.0.2 | GPU | MIT OR Apache-2.0 | sim |
| num-traits | 0.2.19 | CPU | MIT OR Apache-2.0 | sim |
| objc2 | 0.6.5 | GPU | MIT | pendente |
| objc2-core-foundation | 0.3.2 | GPU | Zlib OR Apache-2.0 OR MIT | pendente |
| objc2-core-graphics | 0.3.2 | GPU | Zlib OR Apache-2.0 OR MIT | pendente |
| objc2-encode | 4.1.0 | GPU | MIT | pendente |
| objc2-foundation | 0.3.2 | GPU | MIT | pendente |
| objc2-io-surface | 0.3.2 | Other | Zlib OR Apache-2.0 OR MIT | pendente |
| objc2-metal | 0.3.2 | GPU | Zlib OR Apache-2.0 OR MIT | pendente |
| objc2-quartz-core | 0.3.2 | GPU | Zlib OR Apache-2.0 OR MIT | pendente |
| once_cell | 1.21.4 | CPU | MIT OR Apache-2.0 | sim |
| once_cell_polyfill | 1.70.2 | Other | MIT OR Apache-2.0 | sim |
| ordered-float | 5.5.1 | Other | MIT | sim |
| parking_lot | 0.12.5 | GPU | MIT OR Apache-2.0 | sim |
| parking_lot_core | 0.9.12 | GPU | MIT OR Apache-2.0 | sim |
| pin-project-lite | 0.2.19 | Other | Apache-2.0 OR MIT | sim |
| png | 0.18.1 | CPU | MIT OR Apache-2.0 | sim |
| pollster | 1.0.1 | GPU | Apache-2.0/MIT | sim |
| portable-atomic | 1.15.0 | Other | Apache-2.0 OR MIT | sim |
| portable-atomic-util | 0.2.8 | Other | Apache-2.0 OR MIT | sim |
| presser | 0.3.1 | Other | MIT OR Apache-2.0 | sim |
| proc-macro2 | 1.0.112 | Build | MIT OR Apache-2.0 | sim |
| profiling | 1.0.18 | GPU | MIT OR Apache-2.0 | pendente |
| pxfm | 0.2.4 | CPU | BSD-3-Clause OR Apache-2.0 | sim |
| quote | 1.0.47 | Build | MIT OR Apache-2.0 | sim |
| r-efi | 7.2.0 | Other | MIT OR Apache-2.0 OR LGPL-2.1-or-later | pendente |
| range-alloc | 0.1.5 | Other | MIT OR Apache-2.0 | sim |
| raw-window-handle | 0.6.2 | GPU | MIT OR Apache-2.0 OR Zlib | sim |
| raw-window-metal | 1.1.0 | GPU | MIT OR Apache-2.0 | sim |
| redox_syscall | 0.5.18 | Other | MIT | sim |
| ref-cast | 1.0.27 | CPU | MIT OR Apache-2.0 | sim |
| ref-cast-impl | 1.0.27 | Build | MIT OR Apache-2.0 | sim |
| renderdoc-sys | 1.1.0 | Other | MIT OR Apache-2.0 | sim |
| roxmltree | 0.20.0 | Dev | MIT OR Apache-2.0 | sim |
| rustc-hash | 1.1.0 | GPU | Apache-2.0/MIT | sim |
| rustix | 1.1.7 | CPU | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | sim |
| rustversion | 1.0.23 | Build | MIT OR Apache-2.0 | sim |
| schemars | 1.2.3 | CPU | MIT | sim |
| schemars_derive | 1.2.3 | Build | MIT | sim |
| scopeguard | 1.2.0 | GPU | MIT OR Apache-2.0 | sim |
| serde | 1.0.230 | CPU | MIT OR Apache-2.0 | sim |
| serde_core | 1.0.230 | CPU | MIT OR Apache-2.0 | sim |
| serde_derive | 1.0.230 | Build | MIT OR Apache-2.0 | sim |
| serde_derive_internals | 0.30.0 | Build | MIT OR Apache-2.0 | sim |
| serde_json | 1.0.157 | CPU | MIT OR Apache-2.0 | sim |
| shlex | 2.0.1 | Build | MIT OR Apache-2.0 | sim |
| simd-adler32 | 0.3.10 | CPU | MIT | sim |
| slab | 0.4.12 | Other | MIT | sim |
| smallvec | 1.16.7 | GPU | MIT OR Apache-2.0 | sim |
| spirv | 0.4.0+sdk-1.4.341.0 | Other | Apache-2.0 | pendente |
| static_assertions | 1.1.0 | GPU | MIT OR Apache-2.0 | sim |
| strsim | 0.11.1 | CPU | MIT | sim |
| syn | 2.0.119 | Build | MIT OR Apache-2.0 | sim |
| syn | 3.0.11 | Build | MIT OR Apache-2.0 | sim |
| tempfile | 3.27.0 | CPU | MIT OR Apache-2.0 | sim |
| thiserror | 2.0.24 | GPU | MIT OR Apache-2.0 | sim |
| thiserror-impl | 2.0.24 | GPU | MIT OR Apache-2.0 | sim |
| tokio | 1.55.0 | Other | MIT | sim |
| unicode-ident | 1.0.27 | Build | (MIT OR Apache-2.0) AND Unicode-3.0 | sim |
| unicode-width | 0.2.3 | GPU | MIT OR Apache-2.0 | sim |
| utf8parse | 0.2.2 | CPU | Apache-2.0 OR MIT | sim |
| wasm-bindgen | 0.2.131 | Other | MIT OR Apache-2.0 | sim |
| wasm-bindgen-futures | 0.4.81 | Other | MIT OR Apache-2.0 | sim |
| wasm-bindgen-macro | 0.2.131 | Other | MIT OR Apache-2.0 | sim |
| wasm-bindgen-macro-support | 0.2.131 | Other | MIT OR Apache-2.0 | sim |
| wasm-bindgen-shared | 0.2.131 | Other | MIT OR Apache-2.0 | sim |
| web-sys | 0.3.108 | Other | MIT OR Apache-2.0 | sim |
| wgpu | 30.0.2 | GPU | MIT OR Apache-2.0 | sim |
| wgpu-core | 30.0.2 | GPU | MIT OR Apache-2.0 | sim |
| wgpu-core-deps-apple | 30.0.2 | GPU | MIT OR Apache-2.0 | sim |
| wgpu-core-deps-windows-linux-android | 30.0.2 | Other | MIT OR Apache-2.0 | sim |
| wgpu-hal | 30.0.2 | GPU | MIT OR Apache-2.0 | sim |
| wgpu-naga-bridge | 30.0.2 | GPU | MIT OR Apache-2.0 | sim |
| wgpu-types | 30.0.2 | GPU | MIT OR Apache-2.0 | sim |
| windows | 0.62.2 | Other | MIT OR Apache-2.0 | sim |
| windows-collections | 0.3.2 | Other | MIT OR Apache-2.0 | sim |
| windows-core | 0.62.2 | Other | MIT OR Apache-2.0 | sim |
| windows-future | 0.3.2 | Other | MIT OR Apache-2.0 | sim |
| windows-implement | 0.60.2 | Other | MIT OR Apache-2.0 | sim |
| windows-interface | 0.59.3 | Other | MIT OR Apache-2.0 | sim |
| windows-link | 0.101.0 | Other | MIT OR Apache-2.0 | sim |
| windows-link | 0.2.1 | Other | MIT OR Apache-2.0 | sim |
| windows-numerics | 0.3.1 | Other | MIT OR Apache-2.0 | sim |
| windows-result | 0.4.1 | Other | MIT OR Apache-2.0 | sim |
| windows-strings | 0.5.1 | Other | MIT OR Apache-2.0 | sim |
| windows-sys | 0.101.0 | Other | MIT OR Apache-2.0 | sim |
| windows-sys | 0.61.2 | Other | MIT OR Apache-2.0 | sim |
| windows-threading | 0.2.1 | Other | MIT OR Apache-2.0 | sim |
| zerocopy | 0.8.66 | GPU | BSD-2-Clause OR Apache-2.0 OR MIT | sim |
| zerocopy-derive | 0.8.66 | GPU | BSD-2-Clause OR Apache-2.0 OR MIT | sim |
| zlib-rs | 0.6.10 | Other | Zlib | sim |
| zmij | 1.0.23 | CPU | MIT | sim |
| zune-core | 0.5.6 | CPU | MIT OR Apache-2.0 OR Zlib | sim |
| zune-jpeg | 0.5.19 | CPU | MIT OR Apache-2.0 OR Zlib | sim |

<!-- END CARGO REPORT -->
