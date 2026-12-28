# Ronin SDK 2 para gameplay

Cada requisição e resposta identifica `sdk_major = 2`. Uma versão divergente produz `E_SDK_VERSION` antes de publicar comandos. O esquema do protocolo fica em `schemas/sdk.v2.json`. As declarações, o código TypeScript e o exemplo são gerados por `cargo xtask schemas` a partir do contrato de `ronin-sdk`.

| Área | Leitura ou operação |
|---|---|
| Tempo e entrada | `time.tick`, `time.dt`, `time.seconds`, `actions.movement`, `actions.look`, `isHeld`, `isPressed` e gerador `rng` |
| Mundo | `entities.all/get/resolve/spawn/remove`, `entities.hide/isHidden`, `query.tag/near` e `resources.all/resolve` |
| Eventos | `events.all/details/has/emit/emitFrom`, `onTick`, `onInteract`, `onEvent`, `migrate` |
| Estado | `machines.get/transition`, `flags.get/set`, `state.get/set`, `inventory.count/add` |
| Apresentação | `animation.play`, `audio.play`, `ui.objective` |

`entities.resolve(id)` consulta o snapshot deste tick. Leia `value` quando `ok` for verdadeiro. Se o ID já saiu do mundo, trate `error.code` igual a `E_ENTITY_EXPIRED`. Para uma referência ausente no catálogo, `resources.resolve(id)` retorna `E_RESOURCE_MISSING`. O catálogo informa ID, perfil e revisão. Nenhuma das consultas publica comandos.

O agente pode consultar `ronin capabilities --json` para obter as versões aceitas e os componentes disponíveis. `ronin schema sdk --json` descreve o protocolo atual. Use `ronin schema sdk.v1 --json` ou `ronin schema sdk.v2 --json` para fixar a versão. `ronin schema tools --json` lista as operações de autoria e simulação disponíveis via MCP.

## Migração da versão 1

Projetos com `sdk_major = 1` continuam usando o contrato anterior. Para migrar, altere o campo para 2, atualize as declarações locais e execute `ronin compile`. Scripts que constroem mensagens manualmente precisam incluir a versão na requisição e na resposta e o catálogo `resources` na requisição. O wrapper `defineGame` monta a resposta. Regrave os replays estritos após recompilar. Saves de outra versão principal exigem migração explícita.

## Componentes e estados

O par ID da entidade e nome do componente identifica cada instância. A versão 1 de `StateMachine` guarda `state`, `pending`, `listen` e `owned` no mundo serializado. O carregador converte `version: 0` com `mode` em `state` e rejeita versões desconhecidas ou campos ambíguos. O script pode ler o estado da máquina e seu evento de interesse pelo snapshot imutável.

```typescript
import { defineGame } from "@ronin/sdk";

export default defineGame({
  onTick(ctx) {
    if (ctx.tick === 1) ctx.entities.spawn("watcher", [1, 0, 0], "idle", "state_changed");
    ctx.machines.transition("watcher", "idle", "alert", ctx.actions.isPressed("warn"));
  },
  onEvent(ctx, listener, event) {
    if (event.source === listener) ctx.entities.remove(listener);
  }
});
```

Uma entidade criada fica visível no tick seguinte. A primeira transição com estado de origem correto e guarda verdadeira grava o destino pendente. A função retorna `false` se a guarda falhar, se já houver pedido ou se a origem divergir. O próximo tick aplica os destinos por ID e emite `state_changed` com `from` e `to`. Um save entre os dois ticks conserva esse pedido.

Após `onTick` e `onInteract`, os eventos chegam na ordem de produção e, para cada evento, os ouvintes seguem a ordem dos IDs do ECS. Eventos novos entram no fim da fila dentro do limite de comandos. A remoção de uma entidade criada pelo script retira imediatamente o ouvinte das próximas chamadas e a entidade das consultas. A barreira do tick publica o lote inteiro. Em caso de erro, o mundo e as inscrições mantêm o estado anterior.

## Configuração

Defina `language = "typescript"`, `entry = "src/main.ts"` e `sdk_major = 2` na configuração do jogo. Exporte o resultado de `defineGame` em `src/main.ts`. A autoria usa TypeScript estrito e gera um único script ES2020 e um mapa de origem. O player executa o script em QuickJS. Mantenha os imports estáticos em `@ronin/sdk` e em módulos TypeScript relativos dentro de `src/`.

## Um objetivo com tempo de simulação

```typescript
import { defineGame } from "@ronin/sdk";

export default defineGame({
  onTick(ctx) {
    if (ctx.actions.isPressed("interact") && !ctx.flags.get("started")) {
      ctx.flags.set("started", true);
      ctx.state.set("deadline", ctx.tick + 600);
      ctx.ui.objective("Encontre a lanterna em dez segundos");
    }
    if (ctx.state.get("deadline") === ctx.tick && !ctx.flags.get("lit")) {
      ctx.events.emit("time_up");
    }
  },
  onInteract(ctx, event) {
    if (event.target !== "lantern" || ctx.flags.get("lit")) return;
    const deadline = ctx.state.get("deadline");
    if (typeof deadline !== "number" || ctx.tick >= deadline) return;
    ctx.flags.set("lit", true);
    ctx.events.emit("lantern_lit", { actor: event.actor });
    ctx.ui.objective("Lanterna acesa");
  },
  migrate(ctx) {
    if (ctx.state.get("version") === undefined) ctx.state.set("version", 1);
  }
});
```

Para usar o exemplo, inclua uma entidade `lantern` com `Transform` e `Interaction` na cena. A Engine calcula alcance e visibilidade. Um objeto retornado por uma consulta pode estar atrás de uma parede. Use `event.target` para decidir qual interação autorizar.

O campo `event.entity` identifica o objeto alcançado e `event.action` contém o identificador de `Interaction.action`. O alvo é `Interaction.target` quando configurado, ou o próprio objeto. Os três campos valem `null` quando nada está ao alcance. O componente opcional `InteractionPolicy` define a altura local da mira em `aim_height_m` e a flag `disabled_by` que desativa a seleção.

## Passagens e eventos

`Passage` é um volume em coordenadas locais, definido por `center_m` e `half_extents_m`. Com `left_part` e `right_part`, o vão em X vem das faces internas de dois colisores fixos do asset. A direção `forward` acompanha o deslocamento de +Z para −Z. Use `reverse` para o sentido oposto ou `both` para aceitar os dois. A origem dos pés precisa entrar por uma face e sair pela oposta, respeitando os limites laterais e de altura durante o percurso.

No mesmo tick da saída, `ctx.events.details()` contém um registro `passage` com `source` igual ao ator, `target` igual ao ID do volume e `direction` igual ao sentido observado. O jogo decide quais travessias importam. O registro físico é independente dos nomes de eventos emitidos pelo jogo. Eventos com nomes iguais conservam dados e destinos individuais. A lista de nomes e o comando `emit` do SDK v2 continuam disponíveis.

## Ordem e persistência

A cada tick a Engine envia uma cópia dos dados de jogo. A função síncrona executa `onTick(ctx)` uma vez e depois `onInteract(ctx, event)` para cada interação, na ordem recebida. O alvo pode ser `null`. Os callbacks opcionais terminam sem devolver valor. A função gerada devolve `{sdk_major: 2, commands: []}` quando nada muda.

Flags, saldos, eventos e estado escritos ficam visíveis aos callbacks seguintes do mesmo tick. A Engine valida o lote antes de confirmar a simulação. Se a concessão de um item falhar, o lote inteiro falha, inclusive as flags anteriores. Uma escrita inválida no SDK invalida o lote mesmo quando o jogo captura a exceção.

Use `ctx.state.set(chave, valor)` para armazenar JSON finito. A escrita copia o valor naquele instante. Uma chave inexistente em `ctx.state.get(chave)` devolve `undefined`. Guarde o estado entre ticks aqui e evite variáveis globais mutáveis. Na troca de script, a fase `migrate` executa somente `migrate(ctx)`. Apenas comandos `set` são aceitos nessa fase. A nova versão passa por um tick de teste antes de ser ativada.

## Referência de Context

| API | Uso |
| --- | --- |
| `tick`, `time.tick`, `time.dt`, `time.seconds` | Passo fixo a 60 Hz. Tempo em segundos desde o início da simulação. |
| `rng.next()`, `rng.int(n)` | Sorteiam em [0, 1) ou um inteiro em [0, n). A sequência depende da seed, do tick e da ordem das chamadas. |
| `actions.movement`, `actions.look`, `actions.pressed`, `actions.held` | Eixos em pares e listas de ações. Use `isPressed(nome)` para a borda e `isHeld(nome)` para o estado atual. |
| `entities.all()`, `entities.get(id)` | Entidades da cena com ID, posição global em metros e tag opcional. Uma entidade ausente devolve `undefined`. |
| `query.tag(tag)`, `query.near([x,y,z], raio)` | Filtram a lista na ordem da cena. A esfera inclui o limite do raio em metros. |
| `entities.hide(id)`, `entities.isHidden(id)` | Solicita remover apresentação e interação de um objeto sem colisor. A consulta indica pedidos no lote atual. A posição permanece disponível. |
| `flags.get(k)`, `flags.set(k, bool)` | Uma flag ausente vale `false`. O jogo controla todas as flags. |
| `inventory.count(ator, item)`, `inventory.add(ator, item, delta)` | O ator ativo é `ctx.actor`, atualmente `player`. Delta inteiro positivo ou negativo, saldo de 0 a 1.000.000. |
| `events.has(nome)`, `events.all()`, `events.emit(nome, dados)` | Consulta nomes recebidos ou emitidos. Os dados opcionais são JSON e o padrão é `null`. |
| `events.details()`, `events.emitFrom(origem, alvo, nome, dados)` | Lê os registros ordenados ou emite um evento com origem e alvo explícitos. O alvo pode ser `null`. |
| `animation.play(entidade, clipe)` | Inicia o clipe na entidade. Imagem e colisores seguem a duração do asset e mantêm a última pose. |
| `audio.play(nome, entidade)` | Solicita um efeito na posição mundial da entidade. |
| `ui.objective(texto)` | Atualiza o objetivo com até 120 caracteres sem controles. |

Os comandos do protocolo são `flag`, `item`, `emit`, `emit_from`, `play`, `hide`, `set`, `objective`, `sound`, `spawn`, `remove` e `transition`. O schema JSON descreve `Request` e `Response`. A declaração TypeScript do SDK e o schema partem da mesma lista de campos e variantes.

## Efeitos disponíveis

O banco de áudio do player v1 reproduz `foot_left`, `foot_right`, `key_collected`, `gate_denied`, `gate_opened`, `gate_crossed`, `seal_collected`, `victory` e `interaction_denied`. Use esses identificadores em `ctx.audio.play(nome, entidade)` para disparar um som espacial, por exemplo `ctx.audio.play("key_collected", ctx.actor)`. O efeito sonoro por si só não concede itens. Eventos de domínio com esses nomes já emitem o respectivo som automaticamente. Outros nomes são ignorados pelo banco de áudio do player. Confira o total de efeitos no relatório do player.

## Limites

Use de 1 a 64 caracteres ASCII entre letras, dígitos, hífen e sublinhado para chaves, itens, eventos, efeitos e clipes. São reservados `constructor`, `__proto__` e `prototype`. Preserve o ID original da entidade, inclusive caminhos de instâncias de prefab.

Cada chamada admite 128 comandos, entrada de 128 KiB e saída de 64 KiB. A profundidade JSON é limitada a 24 e cada coleção a 1.024 entradas. Os dados persistidos de script, itens personalizados, flags personalizadas e clipes compartilham 32 KiB. A VM limita o heap a 8 MiB e a pilha a 256 KiB. O orçamento de carregamento é 100 ms e o de cada chamada é 25 ms. O script compilado tem limite de 512 KiB e o mapa de origem de 2 MiB.

## Exemplo da seção 6.1

Neste exemplo mínimo, duas interações com o mesmo baú no mesmo tick concedem um só selo. A versão completa do Santuário exige também a travessia física do portão, registrada por `crossed` e pelo evento `gate_crossed`.

```typescript
import { defineGame } from "@ronin/sdk";

export default defineGame({
  onInteract(ctx, event) {
    if (event.target !== "reward_chest") return;
    if (!ctx.flags.get("gate_open")) return;
    if (ctx.flags.get("chest_open")) return;

    ctx.flags.set("chest_open", true);
    ctx.animation.play(event.target, "open");
    ctx.inventory.add(event.actor, "seal", 1);
    ctx.events.emit("seal_collected", { actor: event.actor });
  }
});
```
