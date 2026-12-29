const number = (n: number, digits: number) =>
  n.toLocaleString("es", { minimumFractionDigits: digits, maximumFractionDigits: digits });

export function bytes(n: number): string {
  const units = ["bytes", "KB", "MB", "GB", "TB"];
  let u = 0;
  while (n >= 1000 && u < units.length - 1) {
    n /= 1024;
    u++;
  }
  return `${number(n, u > 1 && n < 100 ? 1 : 0)} ${units[u]}`;
}

export const speed = (n: number) => `${number(n / 1048576, n < 10485760 ? 1 : 0)} MB/s`;

export function remaining(seconds: number): string {
  if (seconds < 60) return `quedan ${Math.max(1, Math.round(seconds))} s`;
  if (seconds < 3600) return `quedan ${Math.round(seconds / 60)} min`;
  return `quedan ${Math.floor(seconds / 3600)} h ${Math.round((seconds % 3600) / 60)} min`;
}

export const count = (n: number, one: string, many: string) => `${n.toLocaleString("es")} ${n === 1 ? one : many}`;

export const baseName = (path: string) => path.split(/[\\/]/).filter(Boolean).pop() ?? path;

export const when = (ms: number) =>
  new Date(ms).toLocaleString("es", { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });
