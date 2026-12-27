# Transferência do Ronin Forge 1.0.0

O workspace Forge fica nesta raiz. A Engine mantém manifestos, lockfile, testes e diretório de saída próprios em `engine/`. A identidade verificável da entrega está em [forge-handoff.json](../.ronin/evidence/forge-handoff.json). O controlador grava a revisão Git, os hashes do lockfile e dos insumos, a árvore de testes e as pendências medidas. Confira `cargo xtask ronin status --json` antes de retomar o trabalho.

## Contrato nativo F2

| Uso | Pacote | Entrada e resultado |
|---|---|---|
| Dados portáteis | [ronin-asset](../crates/ronin-asset/src/lib.rs) | `AssetBundle` v1, nós com pais por índice, recursos reaproveitados, materiais PBR, texturas codificadas, skins, morphs, clipes, níveis e colisores |
| Autoria com receitas | [ronin-forge](../crates/ronin-forge/src/bake.rs) | `bake::bake(path, &BakeProfile::named("game-static")?)` retorna um bundle em memória. Para uma receita modificada em memória use `model::Builder::build` e `bake::prepare`. |
| Autoria do herói | [Projeto importado](../crates/ronin-forge/src/project.rs) | Fonte original imutável e escalas acumuladas no documento. `game-character` preserva a malha deformável. |
| Distribuição | [ronin-asset-io](../crates/ronin-asset-io/src/manifest.rs) | `load(glb, sidecar)` valida os dois arquivos, rejeita versão desconhecida, corrupção, troca de revisão e índices inválidos. |
| Referência externa | [ronin-consumer](../integrations/consumer-rust) | Perfis exclusivos `runtime` e `authoring`, duas instâncias por cena, remapeamento de IDs e recusa de atualização inválida. |

O [manifesto v1](../schemas/manifest.v1.json) liga os índices aos IDs e aos bytes de `model.glb`. BLAKE3 serve para detectar divergências. O remetente deve ser confiável. Não interprete uma revisão como índice de uma tabela. Refaça as associações por ID na nova revisão e valide os vínculos antes de substituir a cena viva. Preserve a revisão anterior até terminar o preparo do novo recurso.

Unidades em metros, espaço destro, +Y para cima, vetores coluna, matrizes em ordem de colunas, TRS local, quaternion xyzw, segundos. A origem da textura é o canto superior esquerdo. Regras de orientação, winding e normais em [coordenadas](coordinates.md). Posição de referência com tolerância de 0,00001 m e ângulos de 0,0001 rad. O comparador externo exige igualdade nos identificadores, índices e bytes e erro absoluto de até 0,00001 nos componentes de ponto flutuante. Os testes em poses discretas não estabelecem igualdade em todos os instantes.

## Corpus F4

| Modelo | Origem | Dados para o cliente | Prova |
|---|---|---|---|
| Baú | [Receita](../examples/chest/chest.forge.json) | [GLB](../examples/game/chest/model.glb) e [manifesto](../examples/game/chest/model.ronin.json) | `open` roda `lid` 100° ao redor da dobradiça. A cena tem 29 instâncias e 15 malhas. |
| Porta | [Receita](../examples/door/door.forge.json) | [GLB](../examples/game/door/model.glb) e [manifesto](../examples/game/door/model.ronin.json) | A abertura de 0,90 m aceita a cápsula de raio 0,35 m e margem lateral de 0,02 m. |
| Porta estreita | [Receita](../examples/door/narrow.forge.json) | [GLB](../examples/game/narrow/model.glb) e [manifesto](../examples/game/narrow/model.ronin.json) | A abertura de 0,65 m bloqueia a mesma cápsula. |
| Herói | [Gerador](../crates/ronin-fixtures/src/lib.rs) e [edição](../examples/helmet/scale.json) | [GLB](../examples/game/hero/model.glb) e [manifesto](../examples/game/hero/model.ronin.json) | `turn`, juntas, morph, imagem assimétrica e dois nós referenciando a malha do capacete. |

Os [checksums e atribuições](../examples/game/checksums.json) e o [inventário de fixtures](../fixtures/manifest.json) identificam as fontes sintéticas locais. A cena do herói é um modelo analítico mínimo para medir preservação. A produção de arte final é uma etapa separada. Os níveis protegidos do corpus reutilizam a base. O [teste de redução](../crates/ronin-forge/tests/bake.rs) prova também a leitura de uma malha alternativa.

## Verificação F1, F3 e F5

- [Lista de liberação e evidências](release.md), [progresso por marco](progress.md) e [rotina de continuidade](ronin-run.md).
- [Comparação por modelo](../.ronin/evidence/M12/parity.json), [árvore runtime](../.ronin/evidence/M12/runtime-tree.txt) e [árvore de autoria](../.ronin/evidence/M12/authoring-tree.txt). Reproduza com `cargo xtask verify-consumer`.
- [Falhas no manifesto, na integridade e na publicação](../crates/ronin-forge/tests/bake.rs), [edição rejeitada](../crates/ronin-forge/tests/animation.rs) e [preservação das instâncias](../integrations/consumer-rust/src/tests.rs).
- [Unity EditMode em CPU](../.ronin/evidence/M12/unity/headless.json) e [Metal](../.ronin/evidence/M12/unity/summary.json) com Editor 6000.7.1f1, glTFast 6.21.0 e Test Framework 1.9.0. O [adaptador](../integrations/unity) corrige tangentes explícitas nessa versão e usa a escala do frame de morph. A verificação inclui caixas e níveis protegidos que reutilizam a geometria. [Captura](../.ronin/evidence/M12/unity/capture.png).
- [Medições e memória](bench-results.md) em Apple M4 com 16 GiB. O perfil do viewer é independente da execução do jogo. O pacote local padrão usa CPU. Metal foi exercitado separadamente.

## Limites e próximos passos F6

A [matriz de compatibilidade](format-matrix.md) separa preservação, edição e leitura. O perfil de jogo exige GLB autocontido, cena única, TRS e materiais suportados. O suporte local a glTF externo foi executado em macOS. Linux e Windows permanecem sem comprovação nativa. Não extrapole as medições para outra máquina. A transferência de pesos, booleans genéricas e a redução de personagem permanecem experimentais. Consulte a [decisão de licença](../LICENSE-STATUS.md) e os [avisos de terceiros](../THIRD_PARTY_NOTICES.txt) antes de qualquer distribuição.

A primeira prova na Engine deve carregar baú e porta pelas duas interfaces, compartilhar recursos, amostrar a abertura e testar uma troca válida e outra inválida. Não inclua CLI, MCP, autoria nem o preview do Forge no jogador. A execução da transferência exige a compilação limpa, o ensaio do pacote e os verificadores do [controlador](controle.md).
