# Prova de integração com Unity

Este projeto EditMode abre os pares `model.glb` e `model.ronin.json` de `examples/game/{hero,chest,door,narrow}` diretamente em memória. Cada teste cria objetos temporários e os destrói ao terminar. Nenhum modelo precisa ser copiado manualmente para `Assets`.

O projeto fixa Unity **6000.7.1f1** (d6f3d73be958), [Unity glTFast 6.21.0](https://docs.unity3d.com/Packages/com.unity.cloud.gltfast@6.21/manual/ImportRuntime.html), [Unity Test Framework 1.9.0](https://docs.unity3d.com/Packages/com.unity.test-framework@1.9/manual/index.html) e Newtonsoft JSON 3.2.2. As versões resolvidas estão em [Packages/packages-lock.json](Packages/packages-lock.json). A primeira resolução dos pacotes exige acesso ao registro da Unity ou um cache com as versões indicadas. Use um editor já licenciado.

## Execução reproduzível

Na raiz do Forge, defina `UNITY_EDITOR` com o caminho do executável da versão indicada. No macOS o executável fica em `Unity.app/Contents/MacOS/Unity`. O executor verifica BLAKE3 dos arquivos de referência e cria uma cópia temporária do projeto e do corpus.

```sh
cargo xtask test-unity --editor "$UNITY_EDITOR" --out target/unity-headless
cargo xtask test-unity --editor "$UNITY_EDITOR" --capture --out target/unity-graphics
```

A primeira execução dispensa o dispositivo gráfico. A segunda usa outra sessão e grava `capture.png` com a tampa do baú em 80% do clipe. Cada pasta de evidência contém `editmode.xml`, `editmode.log` e `summary.json`. O log local completo pode conter nomes do computador e informações do ambiente.

Para investigar diretamente em uma cópia de trabalho, o comando equivalente do editor é o seguinte.

```sh
OUT="$PWD/target/unity-m12"
mkdir -p "$OUT"
"$UNITY_EDITOR" -batchmode -nographics \
  -projectPath "$PWD/integrations/unity" \
  -runTests -testPlatform EditMode \
  -testFilter Ronin.Forge.EditorTests.ForgeImportTests \
  -testResults "$OUT/editmode.xml" -logFile "$OUT/editmode.log"
```

Para a captura direta, exporte `RONIN_UNITY_CAPTURE="$OUT/chest.png"` e remova `-nographics`. O editor precisa de um contexto gráfico real. O comando direto cria arquivos locais do Unity e pula a verificação externa dos hashes. O leitor C# confere a revisão no GLB, compara o hash declarado com a tabela de referência e valida os índices do manifesto.

## Cobertura dos seis testes

- **T16** rejeita a combinação do GLB largo com o manifesto estreito, uma versão desconhecida e um índice de nó ausente.
- **Baú** verifica medidas em metros, material de ferro, fechamento, meio e fim da rotação de 100 graus. A dobradiça fica fixa enquanto o fecho e o colisor acompanham a tampa.
- **T17** compara uma dobradiça oblíqua e a tampa assimétrica com a referência. Verifica UVs, ordem dos índices, normais e derivadas da posição em U e V para cada triângulo da tampa.
- **Herói** verifica instâncias compartilhadas, juntas, matriz inversa de bind, quatro texels e o acessório animado. Normaliza o peso de morph pelo peso do frame criado pelo importador. Também compara as posições mundiais de dois vértices via `BakeMesh` com as [equações independentes](../../docs/fixtures.md) nos três instantes.
- **Duas portas** verificam os vãos de 0,90 m e 0,65 m, altura de 2,30 m, pivô, centro do colisor e rotação final da folha. Cada nível do `LODGroup` referencia o renderer esperado.

## Fronteira da adaptação

O glTFast transforma posições e normais em `[-x,y,z]`, rotações em `[x,-y,-z,w]`, UVs em `[u,1-v]` e índices em `[a,c,b]`. O adaptador conserva esses dados. O centro local de cada caixa vem do manifesto separado e recebe a reflexão de X uma vez. A dimensão da caixa é o dobro da meia dimensão.

A versão fixada do importador converte tangentes explícitas de ponto flutuante em `[x,y,-z,w]`. Para manter a direção de aumento de U, `ForgeModel.CorrectTangents` corrige os sinais X e Z do vetor importado, uma vez por malha compartilhada. A tangente final é `[-x,y,z,w]`. O teste T17 verifica a direção e a orientação resultantes. Revise esse ajuste ao mudar o pacote.

O ensaio cobre os recursos usados no corpus. As caixas são os colisores declarados. Os três níveis protegidos de cada malha retêm a geometria base e compartilham o mesmo renderer. O adaptador recusa formas ou geometrias alternativas fora desse perfil. A prova geométrica de passagem é realizada no [Forge](../../docs/collision.md).

As duas sessões locais em macOS arm64 passaram nos seis testes. A captura usou Metal em Apple M4. Os resultados por revisão ficam na evidência de M12 gerada pelo executor.
