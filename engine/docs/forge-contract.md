# Contrato do Ronin Forge na Engine

## Referência da entrega E00

A Engine consome a versão local 1.0.0 do Forge pelo contrato de dados v1. A [transferência F1–F6](../../.ronin/evidence/forge-handoff.json) aprovou a revisão `7e8f58ca0a40de6aef995b253942dc43f41283d7` em macOS arm64. O [documento de transferência](../../docs/engine-handoff.md) identifica as APIs, o corpus, os testes externos e as limitações. A versão do pacote da Engine no início de E00 é `1.0.0-rc.1`. Os números de versão do executável, dos pacotes Rust e do formato de dados evoluem separadamente.

Os caminhos de dependência no [manifesto da Engine](../Cargo.toml) são relativos a `engine/`. O [ADR 0001](adr/0001-workspace.md) registra a resolução com as features de E00.

| Pacote local | Papel | Uso na Engine |
| --- | --- | --- |
| [`ronin-asset`](../../crates/ronin-asset/src/lib.rs) 1.0.0 | `ronin_asset::AssetBundle`, `Manifest` e `VERSION = 1` | Tipo compartilhado diretamente entre os dois caminhos |
| [`ronin-asset-io`](../../crates/ronin-asset-io/src/manifest.rs) 1.0.0 | `load(glb: &[u8], sidecar: &[u8]) -> anyhow::Result<AssetBundle>` | Leitura de uma distribuição pronta |
| [`ronin-forge`](../../crates/ronin-forge/src/bake.rs) 1.0.0 | `bake::bake(input: &Path, profile: &BakeProfile) -> anyhow::Result<AssetBundle>` | Autoria acessível pelo `ronin-forge-bridge` |
| [`ronin-fixtures`](../../crates/ronin-fixtures/src/lib.rs) 1.0.0 | `generate()` produz o corpus sintético por nome | Fonte do herói de referência nos ensaios |

## Dois caminhos até o mesmo modelo

**Autoria.** `ronin_forge_bridge::native` usa a fachada Rust. Para receitas, o construtor resolve os parâmetros e a hierarquia antes do bake. Para um projeto importado, `Project::open` confere o documento e a fonte imutável. O bake aplica as escalas locais da revisão. Para o herói de referência, a prova decodifica os bytes sintéticos originais com `ronin_asset_io::decode` e entrega o bundle a `ronin_forge::bake::prepare`. A integração local dispensa o lançamento da CLI, mensagens MCP e a exportação intermediária de uma receita.

**Distribuição.** `ronin_forge_bridge::pair` obtém os bytes de `model.glb` e `model.ronin.json` em [examples/game](../../examples/game). `runtime` usa o leitor compartilhado. O [manifesto v1](../../schemas/manifest.v1.json) fornece os mapas de IDs, os níveis de detalhe e os colisores. `report.json` registra resultados do bake. A ativação do modelo exige o par completo.

O leitor confere versão, tamanho, BLAKE3 do GLB, integridade do manifesto, revisão, nome do arquivo, perfil e mapas de índices. Ele verifica a hierarquia e os atributos da malha antes de anexar LODs e colisores validados. O perfil atual exige `model.glb` autocontido, uma cena, recursos nomeados e lista de dependências externas vazia. Um GLB aceito pelo Forge apenas para cópia opaca pode ser recusado pelo leitor. Consulte a [matriz de formatos](../../docs/format-matrix.md).

## Casos de referência

O [inventário BLAKE3](../../examples/game/checksums.json) liga cada modelo aos bytes usados na validação. Cada clipe dura um segundo. As contagens de LOD representam registros de nível. Cada nível protegido reutiliza a geometria principal.

| Modelo e entrada de autoria | Perfil | Nós / malhas / colisores / LODs | Comportamento esperado |
| --- | --- | --- | --- |
| `chest`, [receita](../../examples/chest/chest.forge.json) | `game-static` | 29 / 15 / 29 / 45 | `open` gira `lid` −100° em X com pivô `[0, 0.52, −0.34]` m. |
| `door`, [receita](../../examples/door/door.forge.json) | `game-static` | 25 / 11 / 25 / 33 | `open` gira `gate` +90° em Y com pivô `[−0.45, 0, 0]` m e abertura de 0,90 m. |
| `narrow`, [receita](../../examples/door/narrow.forge.json) | `game-static` | 25 / 11 / 25 / 33 | A porta de 0,65 m abre ao redor de `[−0.325, 0, 0]` m. |
| `hero`, [`hero.glb` sintético](../../fixtures/manifest.json) | `game-character` | 5 / 2 / 3 / 6 | `turn` combina rotação da cabeça, duas juntas e um morph. `Helmet` e `Spare` compartilham a malha. A textura 2 × 2 tem quatro cores distintas. |

`game-static` admite animação rígida por nó. `game-character` preserva a malha de referência quando a deformação impede uma redução segura. Os colisores do personagem descrevem a referência em repouso. A [prova de passagem do Forge](../../docs/collision.md) usa cápsula de raio 0,35 m e margem de 0,02 m por lado. A largura necessária de 0,74 m distingue as duas portas abertas.

## Convenções e identidade

O espaço é destro, +Y para cima, comprimentos em metros, tempos em segundos e ângulos em radianos. Usam-se vetores coluna, matrizes em ordem de colunas e quaternions `[x,y,z,w]`. A transformação local é `T × R × S` e a global é `pai × local`. A origem local é o pivô. A ordem frontal é anti-horária. Os UVs partem do canto superior esquerdo. Os dois caminhos Rust já compartilham essas convenções. A reflexão do [ensaio Unity](../../docs/coordinates.md) pertence ao adaptador daquele consumidor.

Use `sample`, `world_matrices`, `node_bounds` e `deformed_positions` do contrato para comparar a pose, o repouso e a deformação. O limite inicial das referências métricas é `1e-5` m para posição e `1e-4` rad para rotação. Identificadores, referências dentro da mesma revisão e bytes protegidos precisam coincidir. Comparações discretas atestam apenas os instantes amostrados.

A identidade lógica do recurso, sua revisão de conteúdo, o ID persistente de uma peça e o ID de uma instância de jogo têm ciclos de vida diferentes. O manifesto mapeia ID para índice **dentro de uma revisão**. Uma revisão que reordene a tabela exige novo mapeamento. Preserve a revisão funcional até validar completamente a candidata. Os testes de fronteira de E00 limitam-se a carregar e comparar recursos e detectar pares incompatíveis.

## Reproduzir a verificação

Execute a partir de `engine/`, com o cache do Cargo preparado.

```sh
cargo test --locked --offline -p ronin-forge-bridge --test boundary
cargo xtask verify-forge
cargo tree --manifest-path ../integrations/consumer-rust/Cargo.toml --locked --offline --no-default-features --features runtime -e normal
```

O [teste de fronteira](../crates/ronin-forge-bridge/tests/boundary.rs) compara as três receitas no repouso e nas amostras de 0, 0,5 e 1 s. Ele confere matrizes, pivôs, limites, clipes e colisores e exige a recusa do GLB da porta associado ao manifesto do baú. O comando `verify-forge` usa `ronin_forge_bridge::verify` para os quatro casos e confere a resolução de dependências e os checksums. O relatório JSON em stdout separa `provenance` e `comparison`. A comparação resolve `AlphaMode::Auto` para o modo efetivo antes de exigir igualdade dos bundles. Em três instantes, ela confronta poses, matrizes, centros de colisores e posições deformadas. O oráculo analítico usa erro absoluto de até `1e-5` por componente de posição e dos vetores dos eixos.

O [comparativo independente de M12](../../.ronin/evidence/M12/parity.json) registrou erro absoluto máximo zero nos quatro modelos. O [log da transferência](../../.ronin/evidence/F1-F6/run-0vDQXQ/commands.log) registra a repetição com as bibliotecas Forge 1.0.0. Na árvore de execução isolada, as únicas bibliotecas Ronin usadas pelo consumidor são `ronin-asset` e `ronin-asset-io`. O bridge de E00 reúne os dois caminhos deliberadamente para comparação. Em E17, a verificação do player usa uma invocação própria.

## Revalidação para o candidato local

O [contrato revalidado](../../.ronin/evidence/E17/forge.json) inclui a procedência da transferência e a comparação em memória e disco. O [consumidor independente](../../.ronin/evidence/E17/consumer/parity.json) voltou a medir erro máximo zero nos quatro modelos. Seus [testes de execução](../../.ronin/evidence/E17/runtime.log) e [de autoria](../../.ronin/evidence/E17/authoring.log) foram compilados separadamente. A [árvore de execução](../../.ronin/evidence/E17/consumer/runtime-tree.txt) permite conferir o limite da API.

O teste R19 usa a árvore normal de dependências de `ronin-player` e [instalações offline](package-test.md). Os [arquivos de E17 extraídos](../../.ronin/evidence/E17/installed.json) abriram os dois jogos em Metal e repetiram o resultado em CPU com o PATH vazio. A [decisão de arquitetura](adr/0007-release.md) descreve quais partes ficam no kit de autoria.
