# Edição regional de personagens

A função Rust `ronin_forge::character::edit_region` recebe um `&SourceAsset` imutável e um `&RegionEdit`. Retorna `Result<(Vec<u8>, serde_json::Value)>` com o GLB verificado e o relatório. O chamador decide o destino após validar o resultado. As operações de disco continuam fora dessa função.

## Alteração do rosto de referência

O exemplo seleciona a primitiva da malha de corpo de `hero.glb` pela estrutura conhecida da fixture. Nos demais modelos, resolva na inspeção o nó, a primitiva e a região de interesse antes de montar o pedido.

```rust
use ronin_forge::{SourceAsset, character::{RegionEdit, VertexEdit, edit_region}};

fn adjust_face(source: &SourceAsset) -> anyhow::Result<Vec<u8>> {
    let id = source.json()["meshes"][0]["primitives"][0]["attributes"]["POSITION"]
        .as_u64().ok_or_else(|| anyhow::anyhow!("missing position accessor"))?;
    let request = RegionEdit {
        expected_hash: source.hash().to_owned(),
        accessor: usize::try_from(id)?,
        positions: vec![VertexEdit { vertex: 0, position: [0.1, 1.6, 0.04] }],
        recompute_normals: false,
    };
    let (bytes, report) = edit_region(source, &request)?;
    println!("{report}");
    Ok(bytes)
}
```

O hash BLAKE3 vincula os índices à versão exata do GLB. Cada posição absoluta usa metros no espaço local da pose de referência, antes de morph e skin. A operação mantém os índices, as juntas, os pesos, os canais de animação e os deltas locais dos morphs. Atualiza os extremos do accessor de posição. Em cada amostra o vértice modificado ainda recebe seu delta original antes de ser deformado pelo esqueleto.

O relatório identifica o nó, o accessor, os vértices autorizados e quantas normais foram recalculadas. A verificação compara as posições globais de todos os outros vértices com tolerância de 0,00001 m, incluindo o repouso e as chaves e pontos médios de todos os clipes. O teste do herói confere 60 posições protegidas em quatro poses e compara a posição modificada com uma equação independente. A cobertura se limita aos instantes avaliados.

## Recusas e limites

- O perfil aceita uma instância deformável e um accessor de posição VEC3 de floats sem intercalação. Exige referências exclusivas ao recurso e à vista do buffer. Sobreposições entre vistas e vértices repetidos falham com `E_AMBIGUOUS_REGION`. Arquivos opacos não são editáveis.
- Se houver normais, autorize explicitamente `recompute_normals`. O cálculo usa médias ponderadas pela área apenas nos índices dos triângulos afetados e considera todas as faces incidentes nesses índices. Os limites das normais são atualizados caso já estejam presentes. Tangentes e deltas de normal ou tangente permanecem fora deste perfil.
- A operação recusa índices ausentes, vértices soltos, coordenadas não finitas e alterações que degeneram, invertem ou rotacionam em 90° ou mais um triângulo afetado. Interseções entre faces permanecem sem verificação.
- Limites por edição incluem um milhão de posições na primitiva, um milhão de triângulos nela, cem mil vértices selecionados e 4.096 instantes de clipes além do repouso.

## Transferência experimental

`character::experimental::project(source, triangles, query, poses, limit_m, tie_m)` projeta uma posição local no triângulo mais próximo. Retorna a distância em metros e as faces candidatas. Quando a distância supera o limite, o estado é `unmatched`. Quando duas superfícies ficam dentro da margem de empate, o estado é `ambiguous`, inclusive em costuras. Nos dois casos o chamador recebe o diagnóstico sem novos pesos.

Um resultado `projected` contém as coordenadas baricêntricas, a posição solicitada, todos os pesos positivos agregados por junta e normalizados, e cada delta interpolado. As amostras usam matrizes de junta global multiplicada pela inversa de ligação, em ordem de colunas, e pesos de morph. O erro máximo compara o ponto transferido após deformação com a interpolação dos três vértices já deformados. No caso sintético junto à articulação, mesmo com distância inicial zero, a rotação de 90° gera erro de aproximadamente 0,27951 m. A ferramenta retorna esses dados para avaliação, sem escrever malhas ou habilitar simplificação de personagens em modo estrito.

Execute `cargo test --locked -p ronin-forge --lib character::` para reproduzir os quatro testes sintéticos.

## Controle por agente e edição de clipes

A CLI recebe `ronin-forge edit-region hero.glb --edit pedido.json --out ajustado.glb --json`. O MCP oferece `forge_edit_region` com os campos `input`, `edit` e `out`. Envie o objeto definido em [region.v1.json](../schemas/region.v1.json) em `edit`. O destino deve ser novo.

A operação transacional `recipe.set_clip` substitui as trilhas de um clipe por ID. Veja o campo `clips` do [baú](../examples/chest/chest.forge.json). Os tempos usam segundos e os quaternions seguem a ordem xyzw. Os nós de uma hierarquia explícita se tornam juntas por meio de `animation::bind`. A função calcula a inversa de ligação de cada junta a partir do repouso. `animation::attach` recebe a posição do acessório no espaço da junta. O teste `cargo test -p ronin-forge --test animation` verifica a construção e a reabertura do GLB e uma variante do herói com a mão animada.
