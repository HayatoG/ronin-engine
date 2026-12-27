# Reprodução das medições

Execute em release, na pasta da Engine. Use energia externa, evite outras cargas intensivas, mantenha a janela visível e deixe a resolução intacta. O perfil gráfico padrão aquece por 30 segundos e acumula três janelas de 60 segundos. O perfil CPU aquece por uma jornada antes de medir 20 repetições. O parâmetro `--quick` serve para diagnosticar a instalação e tem duração reduzida.

```sh
cargo build --release --locked -p ronin-cli
cd examples/courtyard
ronin=../../target/release/ronin
"$ronin" profile --scenario complete_run --mode desktop --json
"$ronin" profile --scenario complete_run --mode desktop --no-readback --json
"$ronin" profile --scenario chests_256 --mode offscreen --json
"$ronin" profile --scenario hot_swap --mode headless --out runs/first.json --json
"$ronin" profile --scenario hot_swap --mode headless --compare runs/first.json --json
```

A rodada completa no host usa `sh ci/profile.sh target/measure-A`. Para uma segunda revisão no mesmo computador, use `RONIN_COMPARE_DIR=target/measure-A sh ci/profile.sh target/measure-B`. O teste rejeita comparação entre equipamentos, energia, modos, ações, configurações, perfis ou seeds diferentes. Registra as revisões e os hashes dos dois executáveis. Um alerta indica aumento acima de 20% no p95 de tempo ou pico amostrado de memória. Repita a medição antes de atribuir uma variação ao código.

| Carga | O que se mede |
|---|---|
| complete_run | A jornada real do Santuário, com 360 entradas até a vitória. A simulação reabre a cena entre ciclos. O ensaio de janela inclui perseguição e HUD. |
| empty | Mundo de teste sem entidades nem VM, com a mesma configuração do renderizador. |
| chests_256 | Grade de 16 por 16 instâncias estáticas do baú, com identidade por objeto e sem colisores. |
| hot_swap | Dois baús com colisores. A cada seis ticks a fachada do Forge alterna a largura entre 1,45 e 1,15 m, prepara a revisão e a ativa no tick. |

Também se pode escolher qualquer cenário do projeto em tests. A carga sintética de baús requer o asset chest_oak do Santuário. A ferramenta `ronin_profile` da sessão de agente mede CPU sem janela, áudio ou dispositivo gráfico. `ronin profile` inclui o sumário humano no campo `summary` e o imprime em stderr sem `--json`.

## Leitura dos tempos

A unidade de cada chave terminada em `_ms` é o milissegundo. Há média, p50, p95, p99, máximo e quantidade de amostras. Os percentis usam a ordem estatística superior da amostra. O maior custo médio individual observado aparece em `bottleneck`, com a maior espera em `largest_wait`. Os percentis individuais podem vir de quadros diferentes.

* `headless` mede cada tick e a duração dos ciclos completos, incluindo reinício e instrumentação. `ticks_per_second` e `realtime_factor` medem a velocidade de simulação. Esse perfil não abre um dispositivo nem estima FPS.
* `desktop` usa a superfície nativa com apresentação FIFO e sRGB. `frame_ms` é o intervalo entre observações de quadros apresentados. `cpu_ms` mede tempo decorrido no lado da CPU na simulação, extração, HUD e envio de comandos. Aquisição da superfície, apresentação e espera pela leitura ficam em campos próprios.
* `offscreen` usa o mesmo renderer e limita o ritmo a no máximo 60 Hz com espera no host. Não há swapchain. O intervalo entre quadros inclui essa espera e o escalonamento do sistema. Para este modo, consulte também os tempos de CPU, GPU e espera.
* `gpu_ms` vem de dois timestamps da GPU e cobre as sombras e a cena até os passes de cor, IDs e profundidade. O blit do HUD e o envio à tela ficam fora desse trecho. `wait_ms` inclui a conclusão dos comandos pendentes e a leitura dos 16 bytes da consulta. Há sobreposição com o trabalho gráfico. Somar esses dois tempos contaria parte do custo duas vezes.
* `--no-readback` desliga as consultas e as duas sincronizações do perfil na janela nativa. O controle permite medir a influência da própria coleta mantendo cena, sombras, resolução e apresentação. Em backends sem suporte, o campo GPU permanece ausente e o método indica a indisponibilidade.
* `tick_ms` agrega as fases da simulação. Por quadro, as fases acumulam os ticks executados e valem zero em quadros sem passos. `js_ms` inclui a fronteira de dados com a VM. `asset_edit_ms` exclui o passo de simulação da ativação. `prepare_ms` e `encode_ms` cobrem a preparação e emissão de comandos do renderer.
* `rss_bytes` amostra a memória residente do processo por ciclo ou a cada cinco segundos. A estimativa `graphics_bytes` soma buffers e texturas gerenciados pelo renderer. Exclui custo interno do driver, pipelines e recursos transitórios da medição. Memória compartilhada entre CPU e GPU pode aparecer nas duas métricas.

## Validações

`cargo xtask test-profile` inclui as quatro cargas curtas, a rejeição de cargas diferentes, um aumento sintético de custo e 20 consultas medidas após aquecimento na fila da sessão. `RONIN_PROFILE_GPU=1 cargo xtask test-profile` move uma das 256 instâncias e exige alteração visual e preservação dos buffers em vinte edições de transformação. Para medir as consultas e edições em release, use `RONIN_PROFILE_GPU=1 cargo run --release --locked -q -p xtask -- test-profile`. A verificação curta da CLI continua em debug. O tempo das consultas é da fila local da sessão e exclui transporte e geração de tokens. A fração de páginas depende do conjunto de consultas escolhido. Para o trabalho local em subprocesso, consulte [jobs](jobs.md).
