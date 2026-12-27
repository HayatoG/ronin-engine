# Do projeto vazio à primeira partida

Use o diretório bin do kit no PATH da sessão. Node, TypeScript e esbuild são ferramentas locais de autoria. O player usa o JavaScript já compilado.

```sh
ronin new prototype --template third-person
cd prototype
ronin check --json
ronin inspect --scene main --json
ronin inspect --component Transform
ronin schema batch
ronin schema scenario
```

Escolha um nome de pasta novo. O nome determina o ID. Pode acrescentar `title = "Nome do jogo"` à tabela [project] de ronin.toml. No modelo third-person a cena main contém um viajante animado, câmera, sol, jardim e piso. Ele começa em [0,0,3] e olha para −Z. A área do piso vai de −6 a 6 em X e de −10 a 8 em Z. O personagem usa uma cápsula de raio 0,35 m e altura 1,80 m. O jogo lê `src/main.ts`, com a API em [SDK](../sdk/README.md). O comando check atualiza o pacote após validar o código.

## Um objeto interativo no Forge

Complete REV e ID com revision e result.project_id do último check. Use nomes ASCII únicos. Salve o exemplo como edit.json, execute `ronin plan --batch edit.json`, confira os caminhos e rode `ronin apply --batch edit.json`. O lote cria um objeto de duas peças em metros, um prefab e uma instância. Cada cor é RGBA linear em [0,1]. O pivot de uma caixa é seu centro no referencial do modelo. Para girar use rotation em quaternion XYZW no nó e rotation_xyzw em Transform. Cada caixa admite size positivo e material definido. Consulte o schema batch para parâmetros, matrizes de cópias, outras formas e modificadores.

```json
{
 "schema_version":1, "project_id":"ID", "request_id":"marker-1", "expected_revision":"REV",
 "operations":[
  {"op":"forge.create","asset_id":"marker","recipe":{
    "schema_version":1, "parameters":{},
    "materials":{"ink":[0.03,0.06,0.10,1],"clay":[0.72,0.22,0.08,1]},
    "nodes":{
      "post":{"kind":"box","size":[0.14,1,0.14],"pivot":[0,0.5,0],"material":"ink"},
      "sign":{"kind":"box","size":[0.82,0.4,0.1],"pivot":[0,1.1,0.08],"material":"clay"}
    }
  }},
  {"op":"prefab.create","prefab":{"schema_version":1,"prefab_id":"signpost","components":{
    "Tag":{"value":"sign"},"Renderable":{"asset":"marker"},
    "Interaction":{"action":"read","range_m":1.5}
  }}},
  {"op":"entity.create","scene":"main","entity":{"id":"south","prefab":"signpost",
    "components":{"Transform":{"translation":[0,0,0]}}}}
 ]
}
```

Para várias instâncias, repita a criação de entidade com IDs e posições diferentes. Objetos sólidos precisam de `"Collider":{"source":"asset"}`. Objetos que o script esconde com `ctx.entities.hide` devem ficar sem esse componente. O alvo de interação é o mais próximo visível dentro do raio. Um evento pode ter alvo nulo. Guarde no estado do SDK quais entidades foram usadas. Cada item é contado em `ctx.inventory`. Escreva o objetivo do HUD com `ctx.ui.objective`. No fim da partida use `ctx.flags.set("victory", true)` e `ctx.events.emit("victory")` uma única vez. O player mostra o menu de vitória e oferece reinício. A tecla R reinicia, Esc pausa, E interage, WASD caminha e o mouse orienta a câmera.

## Cenários e gravações

A entrada de `tests/walk_to_sign.json` abaixo anda 2 metros e tenta interagir. Um passo vale 1/60 s. O movimento pleno percorre cerca de 0,05 m por tick, +move_y avança e +move_x vai à direita. Os valores de ações persistem até nova atribuição. Para interagir novamente é preciso soltar o botão. Edite as asserções de acordo com o contrato do jogo antes de testar. Eventos são contados pelo nome. Use flag_at_end para victory, item_at_end para itens personalizados e custom_flag_at_end para flags próprias. Defina sempre um caso negativo que observe a ausência de progresso indevido.

```json
{
 "schema_version":1, "id":"walk_to_sign", "fixture":"main","seed":48291,"max_ticks":60,
 "inputs":[
   {"tick":1,"action":"move_y","value":1},
   {"tick":41,"action":"move_y","value":0},
   {"tick":44,"action":"interact","value":1},
   {"tick":45,"action":"interact","value":0}
 ],
 "assertions":[{"kind":"flag_at_end","name":"victory","equals":false}]
}
```

```sh
ronin check --json
ronin test --scenario walk_to_sign --json
ronin capture --scenario walk_to_sign --tick 40 --camera player --out .ronin/runs/photo.png
ronin preview --scenario walk_to_sign --out dist/dev
cd dist/dev
./ronin-player --headless --inputs inputs.json --seed 48291 --json
```

A prévia é privada e inclui fontes. Use um destino novo a cada tentativa. Compare game.digest com final de request.json. Leve a sequência inputs.json e o registro da execução para as evidências. Execute sem --headless para abrir a janela. O argumento --expect-victory falha se o jogador terminar sem vencer.
