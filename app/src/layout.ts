// Places communities on the map: links pull, everything else pushes apart.

export interface Point {
  x: number;
  y: number;
}

/** Room for a tile and its name. */
const WIDE = 150;
const HIGH = 120;
const ROUNDS = 300;
/** Tiles further apart than this leave each other alone. */
const FAR = 3;

/**
 * The same map always gives the same picture. `before` holds earlier
 * positions, so that communities stay about where they were when more appear.
 */
export function layOut(ids: string[], links: [string, string][], before: Map<string, Point> = new Map()) {
  // A spiral keeps everything apart from the start.
  const points = ids.map((id, n) => {
    const known = before.get(id);
    if (known) return { ...known };
    const angle = n * 2.4;
    const far = Math.sqrt(n) * 0.9;
    return { x: Math.cos(angle) * far * WIDE, y: Math.sin(angle) * far * HIGH };
  });
  const index = new Map(ids.map((id, n) => [id, n]));
  const pairs = links.map(([a, b]) => [index.get(a), index.get(b)]).filter(([a, b]) => a !== b) as [number, number][];

  for (let round = 0; round < ROUNDS; round++) {
    const step = 0.12 * (1 - round / ROUNDS);
    const moves = points.map(({ x, y }) => ({ x: -x * 0.15, y: -y * 0.15 }));
    for (let a = 0; a < points.length; a++) {
      for (let b = a + 1; b < points.length; b++) {
        // Measured in tiles, because names make them wider than high.
        const dx = (points[a]!.x - points[b]!.x) / WIDE || 0.01;
        const dy = (points[a]!.y - points[b]!.y) / HIGH || 0.01;
        const apart = dx * dx + dy * dy;
        if (apart > FAR * FAR) continue;
        const push = Math.min(4, 1 / apart);
        moves[a]!.x += dx * push * WIDE;
        moves[a]!.y += dy * push * HIGH;
        moves[b]!.x -= dx * push * WIDE;
        moves[b]!.y -= dy * push * HIGH;
      }
    }
    for (const [a, b] of pairs) {
      const dx = (points[b]!.x - points[a]!.x) * 0.8;
      const dy = (points[b]!.y - points[a]!.y) * 0.8;
      moves[a]!.x += dx;
      moves[a]!.y += dy;
      moves[b]!.x -= dx;
      moves[b]!.y -= dy;
    }
    points.forEach((point, n) => {
      point.x += moves[n]!.x * step;
      point.y += moves[n]!.y * step;
    });
  }
  // Nudge apart whatever still overlaps.
  for (let round = 0; round < 50; round++) {
    for (let a = 0; a < points.length; a++) {
      for (let b = a + 1; b < points.length; b++) {
        const dx = points[a]!.x - points[b]!.x;
        const dy = points[a]!.y - points[b]!.y;
        const x = WIDE - Math.abs(dx);
        const y = HIGH - Math.abs(dy);
        if (x <= 0 || y <= 0) continue;
        if (x / WIDE < y / HIGH) {
          points[a]!.x += (Math.sign(dx) || 1) * (x / 2 + 1);
          points[b]!.x -= (Math.sign(dx) || 1) * (x / 2 + 1);
        } else {
          points[a]!.y += (Math.sign(dy) || 1) * (y / 2 + 1);
          points[b]!.y -= (Math.sign(dy) || 1) * (y / 2 + 1);
        }
      }
    }
  }
  return new Map(ids.map((id, n) => [id, points[n]!]));
}
