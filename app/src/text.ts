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
