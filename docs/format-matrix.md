# Matriz de formatos e preservação

A coluna de autoria descreve a importação pelo Forge. A coluna de execução descreve o leitor independente `ronin-asset-io`. Para manter a fonte integral de um projeto importado, use [exportação exata](exact.md) antes de editar. A política `strict` só publica mudanças que passam pelas verificações da operação solicitada.

| Entrada | Autoria e edição | Execução |
| --- | --- | --- |
| GLB 2.0 autocontido com triângulos | Inspeção e cópia `exact`. Escala local em folhas rígidas elegíveis. Edição regional no [perfil de personagem](character.md). | Uma cena, nós TRS, nomes únicos por tabela e recursos embutidos. `decode` usa a revisão em `extras.ronin` ou o BLAKE3 dos bytes quando o bloco está ausente. |
| [glTF 2.0 local](gltf-local.md) | No macOS e no Linux com `openat2`, importa buffers e imagens PNG/JPEG por caminhos UTF-8 relativos à pasta de entrada. A política `exact` reproduz o GLB autocontido gerado durante a importação. Guarde separadamente os arquivos de origem. | Consome o GLB resultante quando compatível. Sem resolução externa. |
| Materiais PBR metálico/rugosidade | Preserva fatores, imagens, samplers e conjuntos de UV. Consulte os limites da [prévia](preview.md). | Texturas codificadas PNG/JPEG compartilhadas. Leitura das cinco ligações de textura, amostragem, emissão, modo alfa e faces duplas. |
| Atributos e índices | Valida intervalos e tipos. Aceita intercalação e inteiros normalizados nas combinações reconhecidas. Recusa accessors esparsos. | Posições, normais, tangentes, UV, juntas, pesos, índices e alvos de morph. Recusa semânticas desconhecidas e conjuntos descontínuos. |
| Animações e skins | Preserva a hierarquia, pesos, matrizes inversas e canais. Validação de alterações por amostragem. | Translação, rotação, escala e pesos com `STEP`, `LINEAR` e `CUBICSPLINE`. Alvos por índice. |
| GLB com bloco binário desconhecido após os blocos padrão | Cópia integral se o conteúdo básico for legível. Edição bloqueada. | Recusado. |
| Projeto `.forge.json` de importação v0 | Migração em memória. O primeiro lote publicado grava v1. O v0 representa apenas a importação inicial. | Use o GLB exportado. |
| Projeto de versão futura | `E_VERSION` ao abrir, planejar, aplicar ou exportar. Fonte e documento conservados. | Use ferramentas compatíveis com a versão. |
| GLB e manifesto de distribuição v1 | Gerados no [bake](bake.md). | `load` verifica os hashes e as referências antes de incorporar níveis de detalhe e colisores. |
| OBJ estático | Exportação por `export-obj` com posições globais, normais e primeiro UV em geometria rígida sem clipes. Expande instâncias e informa a perda de materiais, texturas, hierarquia, tangentes, outros UV e dados do jogo. | Sem leitor. |
| FBX | Sem importador. | Sem leitor. |

## Extensões verificadas individualmente

Cada linha representa dois testes isolados sobre cópias do herói sintético. O primeiro declara uma extensão opcional e mantém uma cena básica legível. O segundo também inclui a extensão em `extensionsRequired`. O marcador opaco no ponto indicado serve para verificar a preservação. Os testes não decodificam dados comprimidos nem certificam a conformidade dos conteúdos dessas extensões.

| Identificador | Ponto de teste | Opcional | Obrigatória |
| --- | --- | --- | --- |
| `KHR_draco_mesh_compression` | Primitiva | Básica | Opaca |
| `EXT_meshopt_compression` | Vista do buffer | Básica | Opaca |
| `KHR_meshopt_compression` | Vista do buffer | Básica | Opaca |
| `KHR_mesh_quantization` | Declaração | Básica | Opaca |
| `KHR_texture_basisu` | Textura | Básica | Opaca |
| `EXT_texture_webp` | Textura | Básica | Opaca |
| `EXT_texture_avif` | Textura | Básica | Opaca |
| `MSFT_texture_dds` | Textura | Básica | Opaca |
| `KHR_texture_transform` | Textura de cor base | Básica | Opaca |
| `KHR_materials_unlit` | Material | Básica | Opaca |
| `KHR_materials_clearcoat` | Material | Básica | Opaca |
| `KHR_materials_emissive_strength` | Material | Básica | Opaca |
| `KHR_materials_ior` | Material | Básica | Opaca |
| `KHR_materials_sheen` | Material | Básica | Opaca |
| `KHR_materials_specular` | Material | Básica | Opaca |
| `KHR_materials_transmission` | Material | Básica | Opaca |
| `KHR_materials_volume` | Material | Básica | Opaca |
| `KHR_materials_variants` | Primitiva | Básica | Opaca |
| `KHR_lights_punctual` | Nó | Básica | Opaca |
| `EXT_mesh_gpu_instancing` | Nó | Básica | Opaca |
| `MSFT_lod` | Nó | Básica | Opaca |
| `KHR_animation_pointer` | Canal de animação | Básica | Opaca |
| `RONIN_unknown` | Nó, extensão fictícia | Básica | Opaca |

**Básica** indica que a inspeção mostra os dados básicos validados e sinaliza `opaque_extensions`. O arquivo precisa passar na validação do perfil básico, inclusive os formatos de imagem.

**Opaca** indica que a inspeção devolve `exact_only`, registra as extensões obrigatórias e omite a tabela de nós. O contêiner precisa ser legível, autocontido e declarar as extensões obrigatórias também em `extensionsUsed`. O Forge não atesta as propriedades geométricas dessa cena.

Em ambas as colunas, `exact` preserva os bytes. Planejar ou aplicar a escala de `Helmet` resulta em `E_UNSUPPORTED_EXTENSION` e deixa a revisão intacta. O leitor de execução recusa a entrada com `E_PROFILE`. A rota de glTF externo rejeita extensões opacas durante o empacotamento.

## Reprodução local de T15

Na raiz do repositório, execute os testes com as dependências já presentes no cache.

```sh
cargo test --offline --locked -p ronin-forge --test robustness
cargo test --offline --locked -p ronin-gltf
cargo test --offline --locked -p ronin-asset-io
```

A [suíte de robustez](../crates/ronin-forge/tests/robustness.rs) percorre todos os prefixos truncados do GLB e do manifesto. O gerador `xorshift32` usa a semente `0x524f4e49` em 512 rodadas com bytes aleatórios e mutações de um a cinco bits em GLB, JSON, manifestos e projetos importados. A cobertura é reproduzível e limitada a esse corpus.

O limite de hierarquia aceita 256 níveis e rejeita 257 e 4.096. A suíte também verifica aninhamento JSON excessivo, referências externas embutidas em GLB, um arquivo acima de 256 MiB e PNGs válidos de 8.192 e 8.193 pixels de largura. O PNG mais largo falha com `E_LIMIT`. Entradas recusadas não devem criar projeto nem diretório de fontes.

O teste de interrupção encerra um subprocesso com a trava aberta, o checkpoint persistido e uma publicação incompleta em pasta temporária. A reabertura verifica a revisão anterior e a próxima publicação usa uma pasta nova. O diretório abandonado fica isolado até a remoção do diretório temporário do teste. Outro teste disputa a mesma revisão com dois escritores e exige uma publicação e um conflito. Esses cenários cobrem interrupção de processo e concorrência local. A resistência a uma queda de energia depende também do sistema de arquivos.
