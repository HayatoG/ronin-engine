# Corpus de autoria do Ronin Forge

`cargo xtask fixtures` gera cinco arquivos a partir do [gerador independente](../crates/ronin-fixtures/src/lib.rs). O [manifesto](../fixtures/manifest.json) contém a procedência e o BLAKE3 de cada um. Rode `cargo test --locked -p ronin-fixtures` para comparar duas gerações, os hashes e as quatro cores da imagem PNG. O gerador monta JSON, BIN e chunks diretamente e não usa o exportador do Forge.

| Arquivo | Resultado esperado |
|---|---|
| hero.glb | Nó 3 Helmet filho da junta 1 Head. O nó 4 Spare usa a mesma malha em uma posição estática. Apenas Helmet muda no teste de escala. |
| helmet-merged.glb | A mesma geometria compõe a malha deformável de Body. Uma seleção por Helmet exige região e deve produzir `E_SELECTION_REQUIRES_REGION`. |
| duplicate-names.glb | Os nós 3 e 4 têm o nome Helmet. A seleção por nome retorna os dois IDs e exige resolução explícita. |
| bad-range.glb | A primeira vista está fora do buffer. A leitura deve falhar antes do acesso aos vértices. |
| unknown-extension.glb | A extensão opcional `RONIN_unknown` no capacete permite cópia exata. Recusar edição em modo estrito. |

## Referência independente para as poses

O clipe `turn` dura um segundo. Em um instante `t` de 0 a 1, a junta Head na altura de 1,5 m gira de zero até π/2 no eixo Y. O morph Smile tem peso `t`. Com `c = cos(πt/2)` e `s = sin(πt/2)`, os valores de referência em metros são os seguintes.

- O pivô de Helmet permanece em `[0,1.7,0]`. Com escala de 1,15 o vértice 0 está em `[0.115c,1.7,-0.115s]`.
- O vértice 0 de Body recebe peso total da cabeça e delta de 0,02 m em Z antes da deformação. A posição final é `[0.1c + 0.02ts,1.6,-0.1s + 0.02tc]`.
- O vértice 1 de Body recebe metade do peso de cada junta. A posição final é `[-0.05(1+c),1.35,0.05s]`.
- A textura tem os cantos superiores vermelho e verde e os inferiores azul e amarelo, da esquerda para a direita.

## Validação independente

Execute na raiz com o diretório de geração indicado pelo xtask. Para uma geração na localização padrão, use os comandos abaixo.

```sh
npm ci --ignore-scripts --prefix tools/validator
node tools/validator/validate.cjs fixtures/generated/hero.glb fixtures/generated/helmet-merged.glb fixtures/generated/duplicate-names.glb fixtures/generated/unknown-extension.glb '!fixtures/generated/bad-range.glb'
```

O validador 2.0.0-dev.3.10 registrou zero erros e zero avisos nas quatro entradas válidas. A extensão emitiu uma informação `UNSUPPORTED_EXTENSION`. O controle negativo retornou `BUFFER_VIEW_TOO_LONG`.

## Executar

```sh
npm ci --prefix tools/validator --offline --ignore-scripts --no-audit
cargo xtask fixtures
cargo xtask verify-assets
cargo run -p ronin-cli --locked -- inspect fixtures/generated/hero.glb --json
```

A instalação offline exige o cache npm preparado na primeira instalação. Para repetir use o diretório indicado no campo directory. A inspeção fornece parent como índice original, id como identificador para seleção e path como ponteiro JSON. Filtre por ID do pai com `--parent ID --eligible-only`. Use `--offset` e `--limit` para paginar. Limites espaciais de inspeção são da geometria declarada em repouso, sem as deformações de animação.
