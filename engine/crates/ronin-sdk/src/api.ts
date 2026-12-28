/** Typed, per-call snapshot. All coordinates are in metres. */
export type Lookup<T> =
  | { readonly ok: true; readonly value: T }
  | { readonly ok: false; readonly error: { readonly code: "E_ENTITY_EXPIRED" | "E_RESOURCE_MISSING"; readonly id: string } };

export interface Context {
  readonly resources: {
    all(): Resources;
    resolve(id: Id): Lookup<Resource>;
  };
  readonly actor: Actor;
  readonly tick: number;
  readonly time: { readonly tick: number; readonly seconds: number; readonly dt: number };
  readonly actions: Actions & {
    isPressed(action: Id): boolean;
    isHeld(action: Id): boolean;
  };
  readonly rng: {
    next(): number;
    int(exclusiveMax: number): number;
  };
  readonly machines: {
    get(entity: EntityId): Machine | undefined;
    transition(entity: EntityId, from: Id, to: Id, guard: boolean): boolean;
  };
  readonly entities: {
    spawn(entity: Id, position: Vec3, state: Id, listen?: Id): void;
    remove(entity: EntityId): void;
    all(): Entities;
    resolve(id: EntityId): Lookup<Entity>;
    get(id: EntityId): Entity | undefined;
    hide(id: EntityId): void;
    isHidden(id: EntityId): boolean;
  };
  readonly query: {
    tag(tag: string): Entities;
    near(center: Vec3, radius: number): Entities;
  };
  readonly events: {
    all(): Ids;
    details(): EventRecords;
    has(name: Id): boolean;
    emit(name: Id, data?: Json): void;
    emitFrom(source: EntityId, target: OptionalId, name: Id, data?: Json): void;
  };
  readonly animation: { play(entity: EntityId, clip: Id): void };
  readonly audio: { play(name: Id, entity: EntityId): void };
  readonly ui: { objective(text: string): void };
  readonly flags: {
    get(key: Id): boolean;
    set(key: Id, value: boolean): void;
  };
  readonly inventory: {
    count(entity: EntityId, item: Id): number;
    add(entity: EntityId, item: Id, delta: number): void;
  };
  readonly state: {
    get(key: Id): Json | undefined;
    set(key: Id, value: Json): void;
  };
}

export interface Game {
  onTick?(ctx: Context): undefined;
  onEvent?(ctx: Context, listener: EntityId, event: GameEvent): undefined;
  onInteract?(ctx: Context, event: Interaction): undefined;
  migrate?(ctx: Context): undefined;
}

export type Entry = (request: Request) => Response;
export type DefineGame = (game: Game) => Entry;
