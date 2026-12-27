# Recursos e troca de revisão

A identidade de um recurso (`AssetId`) sobrevive à recompilação. Uma revisão (`RevisionId`) vem do Forge. Cada nó que um consumidor precisa manter tem um `PartId` e a posição no jogo pertence a um `EntityId`. O handle só tem significado durante aquela geração do registro. Para uma referência durável, guarde os IDs.

## Operação local

1. O leitor valida o par GLB e manifesto por `ronin_asset_io::load`. A autoria usa `RecipeSource` e o construtor incremental do Forge em memória. Uma cópia da receita pode ser editada em outro thread. O construtor compartilha o cache de geometria protegido por mutex e mantém o conteúdo publicado imutável.
2. As duas fontes validam o bundle, indexam peças e preparam matrizes, limites dos colisores e descritores de primitivas e níveis. Cada recurso retém os dados por `Arc`. A cópia privada da receita só passa a representar uma candidata se o bake terminar com sucesso.
3. `Placements::stage` verifica as dependências de peças, os clipes e as poses, e mantém a cena atual. `commit_at_tick` publica o plano no início do tick, desde que continue válido. Recupere os novos handles pelo ID da entidade. O relatório mostra os IDs e o tick de ativação.
4. Descarte uma candidata rejeitada. Quem já capturou um quadro retém as respectivas matrizes e a revisão original até o descarte do quadro. Ao remover o último consumidor, o registro libera o recurso e invalida handles antigos.

Neste estágio uma edição usa exclusivamente memória. `RecipeSource::bytes` fornece a receita privada serializada. O teste não grava fontes. O backend gráfico e a persistência de alterações em lote têm verificações próprias nos marcos de renderização e autoria.

## Reproduzir

A partir de `engine/`, execute o consumidor isolado e depois a verificação de autoria.

```sh
cargo run --locked --release --no-default-features -p ronin-assets --example runtime -- ../examples/game/chest/model.glb ../examples/game/chest/model.ronin.json
cargo tree --locked -p ronin-assets -e normal --no-default-features
cargo run --locked --release -p xtask -- verify-swap
```

O ensaio mantém o primeiro baú a 60% de abertura e o segundo fechado. Mede 30 séries após aquecimento. O contador de preparações é local ao thread, e o teste compara a identidade dos buffers antes e depois do movimento. Consulte o [relatório](../../.ronin/evidence/E01/asset-diff.json) e a [árvore de execução](../../.ronin/evidence/E01/runtime-tree.txt).
