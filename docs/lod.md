# LOD de sólidos rígidos

A função `ronin_bake::lod::simplify` recebe uma malha validada, uma proporção em (0, 1], a tolerância geométrica em metros locais, a fração máxima de mudança da silhueta em [0, 1] e uma lista de arestas marcadas. Cada marca identifica a primitiva e os dois índices originais da aresta. A ordem dos extremos é livre. Uma aresta inexistente resulta em `E_LOD_EDGE`.

O alvo usa o teto da contagem original multiplicada pela proporção. Cada colapso remove dois triângulos sem passar abaixo do alvo. As primitivas mantêm sua ordem e material. Os índices são compactados e os vértices restantes conservam posição, normal, tangente e todos os conjuntos de UV.

O redutor fixa os vértices com posição duplicada, inclusive em primitivas distintas, as extremidades das marcas, bordas abertas, vincos acima de 45° e arestas sem duas faces de orientações opostas. Só remove um vértice interior com vizinhança fechada. Cada candidato termina num dos vizinhos e precisa preservar a orientação dos triângulos e das UVs. Malhas com skin ou morph mantêm a base inteira.

## Leitura das medições

- `source_triangles`, `target_triangles`, `actual_triangles` e `stop_reason` registram o resultado. Uma meta não atingida pode corresponder a uma redução parcial.
- `forward_error_m` e `reverse_error_m` medem a maior distância de um ponto amostrado à superfície oposta. Por direção, até 96 triângulos em intervalos regulares na ordem dos índices fornecem três cantos e um centroide cada. Cada ponto é comparado a todos os triângulos opostos.
- `silhouette_error` usa a maior razão entre diferença simétrica e união das máscaras ortográficas nos planos XY, ZY, XZ e na vista isométrica. As projeções de 96 × 96 pixels têm enquadramento comum por vista e usam centros de pixel.
- `aabb_delta_m` mede a maior diferença absoluta entre os seis extremos locais das caixas. A tolerância em metros limita tanto a diferença dos extremos quanto as duas distâncias amostradas.
- As distâncias e a silhueta são estimativas. Elementos entre amostras, menores que um pixel ou ocultos nas quatro vistas podem escapar. Não há garantia de distância máxima contínua ou de ausência de autointerseções globais. A precisão em espaço mundial depende da escala da instância.
- Um candidato fora das tolerâncias é descartado por inteiro. O relatório traz seus dados em `rejected_candidate`. Quando a saída é uma cópia exata, `method` vale `identical` e a comparação exige zero amostras.

## Custo por malha

O redutor processa até 4096 triângulos, 12288 vértices, oito conjuntos de UV e oito passadas por primitiva. A vizinhança de cada candidato se limita a 24 arestas. A rasterização das duas versões divide um orçamento de 4 milhões de testes de pixel. Acima do limite de entrada ou rasterização, a geometria original é devolvida com `work_limit` ou `raster_limit`. A leitura, a validação de índices e a cópia da base continuam proporcionais ao tamanho da entrada.

O teste T13 cobre um cubo com seis materiais e dois conjuntos de UV. Sem marcas, passa de 24 para 12 triângulos sem alteração de silhueta. Com uma aresta interna marcada e meta de 6, conserva 14. Outro caso mede a perda de uma saliência e testa o descarte da variante.
