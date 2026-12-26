type Listener<T> = (state: T) => void;

export interface Store<T> {
  get(): T;
  set(patch: Partial<T> | ((state: T) => Partial<T>)): void;
  replace(next: T): void;
  subscribe(listener: Listener<T>): () => void;
}

/** Tiny synchronous pub/sub store — the app's whole state layer. */
export function createStore<T extends object>(initial: T): Store<T> {
  let state = initial;
  const listeners = new Set<Listener<T>>();

  return {
    get: () => state,
    set(patch) {
      const part = typeof patch === "function" ? patch(state) : patch;
      const next = { ...state, ...part };
      if (shallowEqual(state, next)) return;
      state = next;
      for (const listener of [...listeners]) listener(state);
    },
    replace(next) {
      if (shallowEqual(state, next)) return;
      state = next;
      for (const listener of [...listeners]) listener(state);
    },
    subscribe(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };
}

function shallowEqual<T extends object>(a: T, b: T): boolean {
  const keysA = Object.keys(a) as (keyof T)[];
  const keysB = Object.keys(b) as (keyof T)[];
  if (keysA.length !== keysB.length) return false;
  for (const key of keysA) {
    if (!Object.is(a[key], b[key])) return false;
  }
  return true;
}
