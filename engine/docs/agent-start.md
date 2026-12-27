# Primeiros cinco minutos de um agente

Você vai localizar uma obstrução, testar uma correção e desfazer o experimento numa cópia do Santuário. Para um jogo original, parta de `ronin new prototype --template third-person` e siga [o exemplo de criação](making-games.md). Registre o pedido em `game-spec.md` e escreva em `tests/` um caso de sucesso e um negativo antes de alterar as regras.

## 1. Descubra os contratos

Use o [SDK instalado](kit.md) com `bin` e Node no PATH. Parta de um diretório de trabalho novo fora do SDK. Confira o status do processo e o campo `ok` de cada comando.

```sh
ronin capabilities --json
ronin schema batch --json
ronin example copy shrine --out shrine --json
cd shrine
ronin check --json
ronin inspect --scene courtyard --entity reward_chest --json
```

Leia `AGENTS.md` na cópia. Guarde `result.project_id` e `revision` do check. A inspeção identifica o baú da cena inicial. Use `ronin schema scenario --json` para validar o formato de entradas e expectativas.

## 2. Congele os controles e reproduza

```sh
ronin test --scenario locked_gate --json
ronin simulate --scenario complete_run --seed 48291 --headless --json
ronin test --scenario narrow_gate --headless --json
ronin forge inspect --asset gate_frame --json
ronin forge inspect --asset narrow --json
```

A porta trancada deve recusar o jogador sem chave. A jornada completa deve ter `result.final.flags.victory` verdadeiro. Compare os dois últimos cenários pelo campo `result.input_hash`. A variante estreita usa as mesmas entradas e espera o bloqueio. Nela o teste passa quando `result.measurements.passage_blocked` é verdadeiro. Em `result.measurements`, confira o primeiro contato com um pilar no tick 137, em `first_gate_contact`. Compare a largura de 0,65 m com o mínimo necessário de 0,74 m.

O ID da entidade é `gate_frame` nas duas cenas. O asset da cena `narrow_gate` é `narrow`. Guarde os campos `result.revision` e `result.asset_revision` da última inspeção. Uma revisão da cena exibida por uma simulação não substitui a revisão do projeto.

## 3. Guarde uma referência antes da edição

```sh
ronin play --scenario complete_run --headless --expect-victory --record .ronin/runs/play.replay.json --mark-at 184 --json
ronin replay .ronin/runs/play.replay.json --seek 184 --context 2 --json
ronin observe --scenario complete_run --tick 184 --camera isometric --entity reward_chest --json
```

A gravação guarda entradas e marcadores por 360 ticks. O replay verifica os digests e recupera os ticks 182 a 184 em `result.context.frames`. A observação é geométrica. A opção `--gpu` acrescenta a contagem real de pixels. Para uma prova visual opcional em máquina com GPU, salve as duas vistas abaixo antes da edição. A primeira avança a cena com entradas neutras. A segunda reproduz os controles gravados no jogo.

```sh
ronin capture --scene courtyard --camera player --tick 184 --out .ronin/runs/frame.png
ronin capture --replay .ronin/runs/play.replay.json --camera player --tick 184 --out .ronin/runs/replay-184.png
```

## 4. Teste uma mudança isolada

Crie o diretório `tests/fixes` na cópia. Salve o objeto a seguir em `tests/fixes/widen-door.json`. Substitua `ID`, `REV` e `ASSET` pelo ID do projeto, pela revisão atual do projeto e pela revisão do asset `narrow`. Use um `request_id` novo para cada gravação distinta.

```json
{
  "schema_version": 1,
  "project_id": "ID",
  "request_id": "trial-door-01",
  "expected_revision": "REV",
  "operations": [
    {"op":"forge.set_parameter","asset_id":"narrow","expected_asset_revision":"ASSET","parameter":"clear_width_m","value":0.90},
    {"op":"asset.rebuild_and_bind","asset_id":"narrow","scope":"all_instances"}
  ]
}
```

```sh
ronin plan --batch tests/fixes/widen-door.json --json
```

Confira `result.changed` e `result.proposed_revision`. Restrinja a edição à receita estreita e aos derivados correspondentes. Recuse mudanças nos controles, na cápsula, na vitória ou nos testes. Em caso de conflito de revisão, releia o projeto e o asset antes de gerar um novo plano.

```sh
ronin apply --batch tests/fixes/widen-door.json --json
ronin forge inspect --asset narrow --json
ronin test --scenario narrow_gate --headless --json
```

**O último comando deve retornar código 4 neste experimento.** Ao abrir o vão, a cópia deixou de reproduzir o caso negativo. Confira a largura de 0,90 m, a ausência de obstrução e a vitória na jornada, mantendo o mesmo hash de entrada. Preserve o relatório. Desfaça a alteração com `ronin undo --request-id trial-undo-01 --expected-revision REV_APLICADA --json`, usando a revisão devolvida por `apply`. Repita o cenário e confirme o bloqueio esperado. O projeto de trabalho deve manter as variantes larga e estreita para regressão.

## 5. Entregue evidências

Relate cenário, seed, revisões, arquivos alterados, comando de reprodução, resultado e limites. Para entregar um jogo próprio, confirme os testes positivos e negativos, gere o [pacote local](package.md) e abra o player fora do projeto. Para sessões de vários turnos consulte [MCP e RPC](agents.md). Ao finalizar, feche a entrada do processo MCP ou execute `ronin rpc shutdown` na raiz da sessão RPC.
