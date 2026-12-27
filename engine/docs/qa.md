# Testes de regressão em lote

A partir da pasta da Engine, compile `cargo build -p ronin-cli --release --locked`. Trabalhe em um diretório novo para cada experimento. No SDK instalado, use o executável `ronin` entregue.

```sh
ronin example copy shrine --out shrine
cd shrine
ronin test --suite regression --seeds 100 --headless --json
ronin test --suite regression --seeds 24 --mutate --headless --out runs/variations --json
ronin test --suite regression --scenario complete_run --seed 48291 --seeds 4 --workers 2 --memory-mib 1024 --timeout-ms 30000 --headless --json
```

O lote enumera os cenários de `tests/*.json` em ordem de nome. Cada um usa a própria seed inicial, ou a passada com `--seed`, e incrementa de um em um. O limite é 10 mil casos. O resumo persiste em `summary.json` no diretório indicado ou sob `.ronin/runs/qa-*`. Cada índice tem diretório próprio, com a primeira tentativa em `initial`. A ordem do JSON segue cenário e seed, independentemente da conclusão dos processos.

O autor mantém uma cópia protegida da revisão durante o lote. Os filhos recebem somente o caminho dessa cópia, o cenário, os parâmetros do teste e um ambiente mínimo. Para avaliar conteúdo desconhecido, consulte também o isolamento de processo em `ronin sandbox`. O limite de memória restringe a concorrência a partir da estimativa de 256 MiB mais oito vezes o tamanho do projeto por processo. É uma estimativa para admissão. Os processos ficam limitados também pela quantidade de CPUs disponíveis e pelo parâmetro `--workers`. Cada tentativa tem seu próprio limite de tempo e o pai termina o processo excedente.

O modo de referência mantém as entradas originais e as asserções temporais. O modo `--mutate` remove uma borda de interação ou perturba um eixo em até 0,08 durante no máximo seis ticks. As mutações ficam registradas. Os dois modos verificam posições, inventário e progresso, incluindo a ordem e o consumo único das recompensas do Santuário.

| Classificação | Significado |
|---|---|
| pass | As expectativas foram satisfeitas. Um cenário negativo pode passar sem vitória. |
| failure | Violação de contrato, invariante ou asserção obrigatória, ou erro de execução repetido. |
| suspected_block | Repetição de posições sem progresso. Verificar os contatos e o objetivo. |
| legitimate_loss | Uma variação da entrada perdeu um objetivo sem quebrar os invariantes. |
| inconclusive | A falha ou suspeita mudou ao repetir o caso isoladamente. |

Falhas e suspeitas passam por uma repetição após o fim da fase concorrente. Falhas e casos inconclusivos encerram a CLI com código 4. O redutor tenta até 48 remoções por asserção, para até oito pares distintos de cenário e asserção por lote. O diagnóstico documenta os ticks restantes e a confirmação em nova partida. `case-NNNNN/reduce/reduced.replay.json` contém o menor caso encontrado nessa busca limitada. A avaliação de diversão cabe a quem joga.

## Reproduzir a correção do portão

Execute `cargo xtask test-qa` na Engine para gerar a cópia privada, repetir as etapas A, B e C e testar a [combinação de edições](reconcile.md). O teste lê as revisões reais. O arquivo de referência `narrow_gate.json` permanece um diagnóstico negativo da porta original. A jornada positiva `regression_gate.json` usa os mesmos critérios de `complete_run` nessa cena. As quatro alterações permitidas são a receita narrow, seu GLB, seu manifesto de runtime e o hash da receita no catálogo. A comparação carrega a receita pelo modelo tipado do Forge, normalizando campos opcionais e números em ponto flutuante.

Na versão do marco, a prova pode ser repetida com as [evidências](../../.ronin/evidence/E14) em uma cópia nova de `examples/courtyard`. Coloque o cenário regression_gate em tests e o lote widen-door em tests/fixes. Use a revisão atual na cópia e compare com o relatório de referência antes de aplicar.

```sh
ronin test --scenario narrow_gate --json
ronin test --scenario regression_gate --json
ronin plan --batch tests/fixes/widen-door.json --json
ronin apply --batch tests/fixes/widen-door.json --json
ronin test --scenario regression_gate --json
```

O segundo comando deve falhar com `E_PASSAGE_BLOCKED`. A etapa C segue até o tick 442, com salvamento após a entrega e três novas tentativas de interação. Replays estritos exigem a mesma identidade de build. Para regenerar as provas com outra versão, use `RONIN_SAVE_EVIDENCE=1 cargo xtask test-qa` em sua cópia de trabalho.
