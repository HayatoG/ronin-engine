# Diagnóstico de partidas

Use os comandos na raiz de uma cópia de trabalho. Os ticks de entrada começam em 1. O tick 0 é a condição inicial. A frequência é 60 Hz e a sequência usa movimentos, mudanças de olhar e botões. Só a aplicação recebe ações. A gravação contém configuração, controle, mapa de inputs, hashes, seeds e marcadores. Examine os dados antes de compartilhá-los.

## Gravar e voltar ao problema

```sh
ronin play --record .ronin/runs/play.replay.json
ronin record --scenario complete_run --mark-at 184 --out .ronin/runs/full.json
ronin replay .ronin/runs/full.json --marker 0 --context 8 --json
ronin replay .ronin/runs/full.json --seek 184 --json
ronin capture --replay .ronin/runs/full.json --camera player --tick 184 --out .ronin/runs/replay-184.png
```

Na janela pressione F8 durante a gravação para marcar um problema. Esc pausa a partida. A tecla de ponto avança um tick enquanto o jogo está pausado. Encerre a janela normalmente para gravar o arquivo. Comece do início e evite trocar de revisão, carregar um save ou reiniciar durante a gravação. O modo automatizado de `play` aceita `--scenario complete_run --record arquivo.json --mark-at 184`. A variante `--headless` dispensa os dispositivos de apresentação.

A busca verifica os digests a cada tick desde a origem. O resultado inclui o custo em microssegundos. O motor de física não expõe todas as informações para certificar um checkpoint rápido geral. Testamos separadamente a recarga de saves com sequências de mais de 600 ticks. O suporte estrito cobre a mesma configuração de execução, scripts, assets e versão de simulação no mesmo alvo e perfil. Alterar uma dependência travada ou recompilar o núcleo pode exigir uma nova referência.

## Bifurcar, comparar e reduzir

```sh
echo '{}' > stop.json
ronin replay .ronin/runs/full.json --seek 184 --branch stop.json --out .ronin/runs/alternate.json
ronin replay .ronin/runs/full.json --compare .ronin/runs/alternate.json --reduced .ronin/runs/pair
ronin replay .ronin/runs/pair/left.json --compare .ronin/runs/pair/right.json
```

O objeto vazio é um InputFrame neutro. A gravação alternativa substitui apenas a entrada indicada e recalcula os digests. A comparação devolve o tick, o campo e os valores da primeira diferença. O par reduzido termina naquele tick e é comparado novamente antes de ser publicado. Para comparar dois projetos, indique `--other-root PASTA` e `--cross-revision` com a outra gravação em `--compare`. Uma execução com revisão distinta é uma análise de regressão. Use o mesmo jogo, perfil, cenário e seed para certificar uma reprodução estrita.

## Sessões

O protocolo conserva uma gravação a partir da abertura. Com `ronin_session` em pause, `ronin_step` de um tick permite inspecionar cada etapa. Use `ronin_replay` com action mark e label, depois export e recording com um ID novo. Ambos exigem session_id e expected_revision. Os arquivos ficam sob .ronin/runs. Leia com seek ou context e tick. Para comparar, forneça action compare, recording e other. Uma edição após o primeiro tick invalida a gravação corrente, pois os recursos intermediários não são incorporados. Reabra uma sessão com a revisão salva. O campo replay_valid indica a disponibilidade do histórico.
