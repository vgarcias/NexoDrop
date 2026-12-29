import { lang, number, t } from "./i18n.js";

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
  if (seconds < 60) return t("eta.s", { s: Math.max(1, Math.round(seconds)) });
  if (seconds < 3600) return t("eta.min", { m: Math.round(seconds / 60) });
  return t("eta.h", { h: Math.floor(seconds / 3600), m: Math.round((seconds % 3600) / 60) });
}

export const baseName = (path: string) => path.split(/[\\/]/).filter(Boolean).pop() ?? path;

export const withMore = (name: string, n: number) => (n > 0 ? t("more", { name, n }) : name);

export const when = (ms: number) =>
  new Date(ms).toLocaleString(lang, { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });
