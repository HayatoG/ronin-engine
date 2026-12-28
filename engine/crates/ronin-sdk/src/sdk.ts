// Compiled together with the generated protocol and api.ts by ronin-sdk.
function identifier(name: string): Id {
  if (typeof name !== "string" || !/^[a-zA-Z0-9_-]{1,64}$/.test(name) ||
      ["__proto__", "prototype", "constructor"].includes(name))
    throw new Error("E_SDK_ID: expected 1..64 ASCII letters, digits, _ or -");
  return name;
}

// Scene IDs may contain Unicode or prefab-instance paths, unlike script keys.
function entityId(name: string): EntityId {
  if (typeof name !== "string" || !name.trim() || /[\x00-\x1f\x7f-\x9f]/.test(name))
    throw new Error("E_SDK_ENTITY: invalid scene ID");
  return name;
}

// Snapshot at the time of the write. JSON.stringify on its own would quietly
// turn nonfinite numbers into null and omit unsupported object properties.
function copyJson(value: Json, depth = 1): Json {
  if (depth > 24) throw new Error("E_SDK_DEPTH: JSON exceeds 24 levels");
  if (typeof value === "number" && Number.isFinite(value)) return value;
  if (value === null || typeof value === "boolean" || typeof value === "string") return value;
  if (Array.isArray(value)) {
    if (value.length > 1024) throw new Error("E_SDK_ARRAY: more than 1024 elements");
    return Object.freeze(Array.from(value, v => copyJson(v, depth + 1)));
  }
  if (typeof value === "object" &&
      (Object.getPrototypeOf(value) === Object.prototype || Object.getPrototypeOf(value) === null)) {
    const result: Record<string, Json> = Object.create(null);
    const fields = Object.entries(value);
    if (fields.length > 1024) throw new Error("E_SDK_JSON: more than 1024 object keys");
    for (const [key, member] of fields)
      result[key] = copyJson(member, depth + 1);
    return Object.freeze(result);
  }
  throw new Error("E_SDK_JSON: expected finite JSON data");
}

function generator(seed: number, tick: number): Context["rng"] {
  const word = (n: number) => (n >>> 0) ^ Math.imul(Math.floor(n / 4294967296), 0x9e3779b1);
  let state = Math.imul(word(seed), 0x7feb352d) ^ Math.imul(word(tick), 0x846ca68b);
  const next = () => {
    state = (state + 0x9e3779b9) | 0;
    let x = Math.imul(state ^ (state >>> 16), 0x21f0aaad);
    x = Math.imul(x ^ (x >>> 15), 0x735a2d97);
    return ((x ^ (x >>> 15)) >>> 0) / 4294967296;
  };
  return {
    next,
    int(max) {
      if (!Number.isInteger(max) || max < 1 || max > 4294967296)
        throw new Error("E_SDK_RNG: invalid upper bound");
      return Math.floor(next() * max);
    }
  };
}

export const defineGame: DefineGame = game => request => {
  if (request.sdk_major !== 2) throw new Error("E_SDK_VERSION: expected SDK 2");
  const resources = Object.freeze(request.resources.map(r => Object.freeze({ ...r })));
  function lookup<T extends { readonly id: string }>(
    values: readonly T[], id: string, code: "E_ENTITY_EXPIRED" | "E_RESOURCE_MISSING"
  ): Lookup<T> {
    const value = values.find(v => v.id === id);
    return value === undefined ? { ok: false, error: { code, id } } : { ok: true, value };
  }
  const { tick, seed, actor, actions } = request;
  const commands: Command[] = [];
  const flags = new Map(Object.entries(request.flags));
  const inventory = new Map(Object.entries(request.inventory));
  const state = new Map(Object.entries(request.state));
  const entities = Object.freeze(request.entities.map(e =>
    Object.freeze({ ...e, ...(e.machine && { machine: Object.freeze({ ...e.machine }) }), position: Object.freeze([...e.position] as [number, number, number]) })));
  const removed = new Set<EntityId>();
  const spawned = new Set<EntityId>();
  const pending = new Set<EntityId>();
  const visible = () => removed.size ? entities.filter(e => !removed.has(e.id)) : entities;
  const find = (id: EntityId) => removed.has(id) ? undefined : entities.find(e => e.id === id);
  const hidden = new Set<EntityId>();
  const events = [...request.events];
  const records: GameEvent[] = (request.event_records ?? []).map(e =>
    Object.freeze({ ...e, data: copyJson(e.data) }));
  let currentTarget: OptionalId = null;

  // Even a caught exception in a write invalidates the entire transaction.
  let failed = false;
  function write(build: () => Command) {
    try {
      if (commands.length >= 128) throw new Error("E_SDK_COMMANDS: more than 128 commands");
      commands.push(build());
    } catch (error) {
      failed = true;
      throw error;
    }
  }

  function count(entity: EntityId, item: Id) {
    if (entity !== actor) throw new Error("E_SDK_ACTOR: inventory belongs to the active actor");
    return inventory.get(identifier(item)) ?? 0;
  }

  const ctx: Context = {
    actor, tick,
    time: { tick, seconds: tick / 60, dt: 1 / 60 },
    rng: generator(seed, tick),
    actions: {
      movement: [...actions.movement],
      look: [...actions.look],
      pressed: [...actions.pressed],
      held: [...actions.held],
      isPressed: name => actions.pressed.includes(name),
      isHeld: name => actions.held.includes(name)
    },
    resources: {
      all: () => resources,
      resolve: id => lookup(resources, id, "E_RESOURCE_MISSING")
    },
    machines: {
      get: id => find(id)?.machine,
      transition(entity, from, to, guard) {
        if (typeof guard !== "boolean") throw new Error("E_SDK_GUARD");
        if (!guard || from === to || find(entity)?.machine?.state !== from || pending.has(entity)) return false;
        write(() => ({ op: "transition", entity, from: identifier(from), to: identifier(to), guard }));
        pending.add(entity);
        return true;
      }
    },
    entities: {
      spawn: (entity, position, state, listen) => write(() => {
        if (entity === actor || entities.some(e => e.id === entity) || spawned.has(entity))
          throw new Error("E_SDK_DUPLICATE");
        if (position.length !== 3 || !position.every(Number.isFinite)) throw new Error("E_SDK_POSITION");
        spawned.add(entity);
        return { op: "spawn", entity: identifier(entity), position: [...position] as [number, number, number],
                 state: identifier(state), listen: listen === undefined ? null : identifier(listen) };
      }),
      remove: entity => write(() => {
        if (!find(entity)?.machine?.owned || entity === actor) throw new Error("E_SDK_OWNER");
        removed.add(entity);
        return { op: "remove", entity };
      }),
      resolve: id => lookup(visible(), id, "E_ENTITY_EXPIRED"),
      all: visible,
      get: find,
      hide: entity => write(() => {
        hidden.add(entityId(entity));
        return { op: "hide", entity };
      }),
      isHidden: id => hidden.has(id)
    },
    query: {
      tag: tag => visible().filter(entity => entity.tag === tag),
      near([x, y, z], radius) {
        if (!Number.isFinite(radius) || radius < 0 || ![x, y, z].every(Number.isFinite))
          throw new Error("E_SDK_QUERY: invalid centre or radius");
        return visible().filter(({ position: [a, b, c] }) =>
          (a-x)**2 + (b-y)**2 + (c-z)**2 <= radius**2);
      }
    },
    events: {
      all: () => [...events],
      details: () => [...records],
      has: name => events.includes(name),
      emit: (name, data = null) => write(() => {
        const payload = copyJson(data);
        events.push(identifier(name));
        records.push(Object.freeze({ name, source: actor, target: currentTarget, data: payload }));
        return { op: "emit", name, data: payload };
      }),
      emitFrom: (source, target, name, data = null) => write(() => {
        entityId(source);
        if (target !== null) entityId(target);
        const payload = copyJson(data);
        events.push(identifier(name));
        records.push(Object.freeze({ name, source, target, data: payload }));
        return { op: "emit_from", name, source, target, data: payload };
      })
    },
    animation: {
      play: (entity, clip) => write(() =>
        ({ op: "play", entity: entityId(entity), clip: identifier(clip) }))
    },
    audio: {
      play: (name, entity) => write(() =>
        ({ op: "sound", entity: entityId(entity), name: identifier(name) }))
    },
    ui: {
      objective: text => write(() => {
        if (typeof text !== "string" || [...text].length > 120 || /[\x00-\x1f\x7f-\x9f]/.test(text))
          throw new Error("E_SDK_OBJECTIVE: expected up to 120 characters without controls");
        return { op: "objective", text };
      })
    },
    flags: {
      get: key => flags.get(identifier(key)) ?? false,
      set: (key, value) => write(() => {
        if (typeof value !== "boolean") throw new Error("E_SDK_FLAG: expected boolean");
        flags.set(identifier(key), value);
        return { op: "flag", key, value };
      })
    },
    inventory: {
      count,
      add: (entity, item, delta) => write(() => {
        const total = count(entity, item) + delta;
        if (!Number.isInteger(delta) || total < 0 || total > 1_000_000)
          throw new Error("E_SDK_ITEM: invalid item delta or balance");
        inventory.set(item, total);
        return { op: "item", entity: actor, item, delta };
      })
    },
    state: {
      get(key) {
        const current = state.get(identifier(key));
        return current === undefined ? undefined : copyJson(current);
      },
      set: (key, value) => write(() => {
        const snapshot = copyJson(value);
        state.set(identifier(key), snapshot);
        return { op: "set", key, value: snapshot };
      })
    }
  };

  function completed(result: unknown) {
    if (result !== undefined) throw new Error("E_SDK_SYNC: callbacks must return synchronously without a value");
    if (failed) throw new Error("E_SDK_ROLLBACK: an earlier write failed");
  }
  if (request.phase === "migrate") {
    completed(game.migrate?.(ctx));
  } else if (request.phase === "tick") {
    completed(game.onTick?.(ctx));
    for (const event of request.interactions) {
      currentTarget = event.target;
      completed(game.onInteract?.(ctx, Object.freeze({ ...event })));
    }
    currentTarget = null;
    // The ECS supplies stable ID order. New events append to the bounded command batch.
    if (game.onEvent) {
      for (const event of records) {
        for (const listener of entities) {
          if (!removed.has(listener.id) && listener.machine?.listen === event.name)
            completed(game.onEvent(ctx, listener.id, event));
        }
      }
    }
  } else {
    throw new Error("E_SDK_PHASE: expected tick or migrate");
  }
  return { sdk_major: 2, commands };
};
