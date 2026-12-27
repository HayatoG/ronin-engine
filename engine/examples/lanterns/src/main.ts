import { defineGame, type Context } from "@ronin/sdk";

const lanternas = [
  { id: "flor", nome: "Flor" },
  { id: "mare", nome: "Maré" },
  { id: "lua", nome: "Lua" },
] as const;

function guardada(ctx: Context, id: string) {
  return ctx.flags.get("luz_" + id);
}

function orientar(ctx: Context, texto: string) {
  const total = ctx.inventory.count(ctx.actor, "lanterna");
  const aviso = total + "/3  |  " + texto;
  if (ctx.state.get("aviso") !== aviso) {
    ctx.ui.objective(aviso);
    ctx.state.set("aviso", aviso);
  }
}

function pista(ctx: Context, tentou: boolean) {
  const viajante = ctx.entities.get(ctx.actor);
  if (!viajante) return;
  const [x, , z] = viajante.position;
  let distancia = Infinity;
  let nome = "";
  for (const luz of lanternas) {
    if (guardada(ctx, luz.id)) continue;
    const entidade = ctx.entities.get(luz.id);
    if (!entidade) continue;
    const [lx, , lz] = entidade.position;
    const metros = Math.hypot(lx - x, lz - z);
    if (metros < distancia) {
      distancia = metros;
      nome = luz.nome;
    }
  }
  if (tentou) {
    orientar(ctx, "Chegue mais perto da luz de " + nome + " (" + Math.ceil(distancia) + " m)");
  } else if (distancia <= 1.4) {
    orientar(ctx, "E para recolher a lanterna de " + nome);
  } else {
    orientar(ctx, "Recolha as lanternas com E");
  }
}

export default defineGame({
  onTick(ctx) {
    if (ctx.flags.get("victory")) return;
    const ate = ctx.state.get("mensagem_ate");
    if (typeof ate === "number" && ctx.tick < ate) return;
    pista(ctx, false);
  },

  onInteract(ctx, evento) {
    if (ctx.flags.get("victory") || evento.actor !== ctx.actor) return;
    // Só o alvo autorizado pela cena pode entregar a luz. Distância serve para o HUD.
    const luz = lanternas.find(item => item.id === evento.target);
    if (!luz || guardada(ctx, luz.id)) {
      pista(ctx, true);
      ctx.state.set("mensagem_ate", ctx.tick + 48);
      ctx.events.emit("sem_luz");
      ctx.audio.play("interaction_denied", ctx.actor);
      return;
    }

    ctx.flags.set("luz_" + luz.id, true);
    ctx.entities.hide(luz.id);
    // Cada lanterna revela seu próprio medalhão, qualquer que seja a ordem de coleta.
    ctx.entities.hide("selo_" + luz.id);
    ctx.inventory.add(ctx.actor, "lanterna", 1);
    ctx.events.emit("lanterna_recolhida", { id: luz.id });
    ctx.audio.play("seal_collected", ctx.actor);
    const completa = lanternas.every(item => guardada(ctx, item.id));
    if (completa && ctx.inventory.count(ctx.actor, "lanterna") === lanternas.length) {
      orientar(ctx, "O pórtico voltou a brilhar!");
      ctx.flags.set("victory", true);
      ctx.events.emit("victory");
    } else {
      orientar(ctx, "Luz de " + luz.nome + " guardada. Medalhão aceso!");
      ctx.state.set("mensagem_ate", ctx.tick + 66);
    }
  },
});
