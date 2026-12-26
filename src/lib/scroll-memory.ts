// Per-route scroll memory. Navigation remounts views from scratch (main.ts
// mountRoute), so each view remembers its body scroller's offset on the way
// out and restores it after its first content render — going back (or
// forward) lands where the user left off instead of at the top.

const positions = new Map<string, number>();

/** Remember `scroller`'s current offset under `key`; a zero offset forgets it. */
export function rememberScroll(key: string, scroller: HTMLElement | null | undefined): void {
  if (!scroller) return;
  const top = scroller.scrollTop;
  if (top > 0) positions.set(key, top);
  else positions.delete(key);
}

/**
 * Apply the remembered offset for `key`. The browser clamps it to the current
 * content height, so views call this right after their first data render.
 */
export function recallScroll(key: string, scroller: HTMLElement | null | undefined): void {
  if (!scroller) return;
  const top = positions.get(key);
  if (top === undefined || top <= 0) return;
  scroller.scrollTop = top;
}
