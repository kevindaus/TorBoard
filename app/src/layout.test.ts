import { expect, test } from "vitest";
import { layOut } from "./layout";

function overlaps(points: { x: number; y: number }[]) {
  let found = 0;
  points.forEach((a, n) =>
    points.slice(n + 1).forEach((b) => {
      if (Math.abs(a.x - b.x) < 110 && Math.abs(a.y - b.y) < 80) found++;
    }),
  );
  return found;
}

test("linked communities sit together without covering each other", () => {
  const ids = [..."abcdefghijkl"];
  const links = ids.slice(1).map((id, n) => [ids[Math.floor(n / 3)]!, id] as [string, string]);
  const map = layOut(ids, links);
  expect(overlaps([...map.values()])).toBe(0);
  expect(layOut(ids, links)).toEqual(map);
});

test("two hundred communities are placed quickly", () => {
  const ids = Array.from({ length: 200 }, (_, n) => `c${n}`);
  const links = ids.slice(1).map((id, n) => [ids[Math.floor(n / 4)]!, id] as [string, string]);
  const started = performance.now();
  const points = [...layOut(ids, links).values()];
  expect(performance.now() - started).toBeLessThan(2000);
  expect(points.every((p) => Number.isFinite(p.x) && Number.isFinite(p.y))).toBe(true);
  expect(overlaps(points)).toBeLessThan(10);
});

test("a community without links stays close", () => {
  const map = layOut(
    [..."abcd"],
    [
      ["a", "b"],
      ["b", "c"],
    ],
  );
  const { x, y } = map.get("d")!;
  expect(Math.hypot(x, y)).toBeLessThan(400);
});

test("nothing and one community are fine too", () => {
  expect(layOut([], []).size).toBe(0);
  expect(layOut(["a"], [["a", "a"]]).size).toBe(1);
});
