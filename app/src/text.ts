export function count(n: number, thing: string, things = `${thing}s`) {
  return `${n.toLocaleString()} ${n === 1 ? thing : things}`;
}

const UNITS: [Intl.RelativeTimeFormatUnit, number][] = [
  ["year", 365 * 86400],
  ["month", 30 * 86400],
  ["day", 86400],
  ["hour", 3600],
  ["minute", 60],
];
const relative = new Intl.RelativeTimeFormat("en", { numeric: "auto" });

/** Such as "5 minutes ago" or "yesterday". */
export function ago(time: string, now: number) {
  const seconds = (now - Date.parse(time)) / 1000;
  for (const [unit, size] of UNITS) {
    if (seconds >= size) return relative.format(-Math.floor(seconds / size), unit);
  }
  return "just now";
}

/** Two letters that stand for a community. */
export function initials(name: string) {
  const words = name.trim().split(/\s+/);
  const letters = words.length > 1 ? words.slice(0, 2).map((w) => [...w][0]) : [...(words[0] ?? "")].slice(0, 2);
  return letters.join("");
}

const TILES = ["#2f6f9f", "#7a4fa3", "#a8443f", "#94620f", "#3d7a4a", "#8a5136", "#5b5fa8", "#9a3f72"];

/** The colour that stands for a community. */
export const tileColor = (id: string) => TILES[parseInt(id.slice(0, 2), 16) % TILES.length];

export function size(bytes: number) {
  if (bytes < 1e6) return `${Math.max(1, Math.round(bytes / 1e3))} KB`;
  return bytes < 1e9 ? `${(bytes / 1e6).toFixed(1)} MB` : `${(bytes / 1e9).toFixed(1)} GB`;
}
