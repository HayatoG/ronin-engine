# Preparação para jogo

Rode na raiz, após compilar `ronin-cli`.

```sh
target/debug/ronin-forge bake examples/chest/chest.forge.json --profile game-static --out out/chest --json
cargo xtask bake-examples
cargo xtask verify-assets
```

O primeiro comando precisa de um destino novo. O segundo gera os quatro modelos em uma pasta nova de `target/game`. O terceiro reconstrói tudo em um diretório temporário, confere os bytes com [as referências](../examples/game/checksums.json) e roda o validador Khronos. As receitas originais estão em `examples/chest` e `examples/door`. O código do herói em `crates/ronin-fixtures` gera o GLB original com hash em `fixtures/manifest.json`.

## Interfaces

A função de autoria `ronin_forge::bake::bake(path, &profile)` fornece o `AssetBundle` em memória. Para uma revisão privada use `bake::prepare(bundle, &profile)`. Receitas chegam diretamente pelo construtor. Projetos importados leem a fonte uma vez e aplicam as escalas no bundle. A operação `forge_bake` do MCP recebe `input`, `profile` e `out`.

O perfil `game-static` aceita clipes de nós rígidos. `game-character` admite também deformação e mantém a malha de referência quando há skin ou morph. O padrão admite até oito influências positivas por vértice. A CLI aceita um perfil completo por `--settings` conforme [o esquema](../schemas/bake.v1.json). Ajuste o objeto `profile` copiado de `report.json` para alterar os limites, as arestas fixadas por ID de malha, as proporções ou o tipo de colisor.

## Arquivos de saída

- `model.glb` contém cena principal, materiais, imagens embutidas, clipes e esqueleto quando presente. Unidades em metros, eixos destros, +Y para cima, transformação local TRS e quaternions xyzw.
- `model.ronin.json` segue o [contrato v1](../schemas/manifest.v1.json). Inclui a revisão, índices por ID de recurso e BLAKE3 dos bytes do GLB. O campo `integrity` confere a serialização compacta tipada com esse campo vazio. Os hashes detectam arquivos trocados ou corrompidos. A procedência exige um canal confiável.
- `report.json` detalha limites do perfil, estimativas por nível, motivos de parada, contagens únicas e verificação de passagem quando aplicável.

O leitor `ronin_asset_io::load(glb, manifest)` opera em memória. Cada nó referencia uma malha compartilhada. Percorra apenas um nível de cada vez por `bundle.level_mesh(indice_da_malha, nivel)`. O nível zero aponta para a malha do GLB. Os demais incluem somente substituições reduzidas, reaproveitando a base quando a proteção impede redução. Os exemplos de baú e portas já têm poucos triângulos por peça e mantiveram a base. A prova de redução e os limites de custo estão em [LOD](lod.md). Os [colisores](collision.md) seguem a transformação do nó. Em malhas deformáveis, descrevem a referência e não acompanham cada vértice durante a animação.
