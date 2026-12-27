# Benchmark de assets

Execute na raiz do workspace com as dependências já instaladas.

```sh
cargo xtask bench-assets
cargo xtask bench-assets --quick --out target/smoke
```

O comando executa o binário em `release` com o lockfile fixado. A rodada completa é a referência de desempenho. O ensaio `--quick` reduz os tamanhos e usa um aquecimento e duas repetições para verificar o funcionamento.

Cada execução grava um novo `run-*/report.json` dentro de `target/bench-assets` ou da pasta indicada por `--out`. O caminho é impresso no terminal. Cada operação concluída atualiza o relatório atomicamente. Use somente arquivos com `complete` verdadeiro como referência. As cenas de entrada e os arquivos intermediários ficam em pastas temporárias próprias.

## Cenas completas

| Cena | Conteúdo |
|---|---|
| grid_10k | Grade indexada de 100 × 50 células |
| grid_100k | Grade de 250 × 200 células |
| grid_1m | Grade de 1000 × 500 células |
| instances | 400 nós compartilham uma grade de 100 triângulos |
| animated | Receita versionada do baú com a tampa animada |
| texture | Grade de 10 mil triângulos com PNG RGBA de 4096 × 4096 gerado com semente fixa |

Cada célula da grade contém dois triângulos. O relatório separa triângulos armazenados dos desenhados e registra o hash e o tamanho do GLB. A cena de textura verifica a identidade da alocação compartilhada entre a imagem de entrada e o material com `Arc::ptr_eq`. A abertura, o preview e a exportação têm picos de memória próprios. A identidade da imagem no material não garante ausência de cópias durante decodificação ou serialização.

## Interpretação

- `open_cold` lê, valida e calcula a identidade de uma nova fonte a cada iteração. O cache de arquivos do sistema operacional permanece ativo.
- `inspect_warm` produz o relatório de uma fonte aberta. A edição via `node.scale_local` calcula a nova escala de uma folha rígida com fator 1,15 em cada eixo. `edit_cold` inclui uma abertura nova em cada amostra. `edit_warm` reutiliza a fonte já aberta. Nenhum dos dois publica uma transação em disco.
- `rebuild_cold` reconstrói e valida o bundle completo a partir dos parâmetros da grade ou da receita em memória. A textura já está codificada. Para o baú, `rebuild_warm` mantém o mesmo construtor entre chamadas. O campo `cache` usa os contadores do construtor na última repetição. Instâncias iguais podem produzir acertos dentro da própria reconstrução fria. As grades não usam esse cache.
- `preview_cold` abre o GLB e publica a vista isométrica de 512 × 512 e os mapas auxiliares em CPU no instante 0,5 s. O relatório identifica a GPU detectada e marca o teste de GPU como indisponível nesta série.
- `export_warm` codifica e publica o bundle já construído em GLB. `output_bytes` mede o artefato resultante ou o tamanho da representação dos dados devolvidos. Para reconstrução em memória, o relatório registra a quantidade de malhas.
- Cada combinação de cena e operação tem um subprocesso próprio. O pico de RSS em bytes inclui a preparação nesse processo e todas as suas repetições. A medição usa `/usr/bin/time -l` no macOS ou `/usr/bin/time -v` no Linux com GNU time. Onde a ferramenta não está disponível, o valor fica ausente ou nulo. A duração de cada operação exclui a inicialização do processo e o resumo dos resultados.
- Todos os tempos estão em nanossegundos. Depois de três aquecimentos, uma mediana de pelo menos 100 ms classifica a operação como longa e leva a três repetições medidas. As demais usam vinte. O p95 usa a posição inteira seguinte na sequência ordenada. Para três valores ele coincide com o máximo. Os dados brutos acompanham a mediana e o p95.

## Regressões

Preserve o primeiro relatório completo de cada máquina como referência. Para investigar regressões, indique dois arquivos de rodadas anteriores no mesmo host.

```sh
cargo xtask bench-assets --baseline caminho/base/report.json --previous caminho/anterior/report.json
```

A comparação exige o mesmo host, backend, versão de esquema e modo de execução. O relatório lista medianas, p95 e picos de RSS mais de 20% acima da referência. O campo `investigate` indica que o mesmo desvio apareceu na execução anterior. Confira também os hashes dos dados de entrada, a versão de Rust, o commit, o estado da árvore e a identidade do lockfile antes de atribuir a diferença ao código.
