const number = (n, digits) => n.toLocaleString("es", { minimumFractionDigits: digits, maximumFractionDigits: digits });
export function bytes(n) {
    const units = ["bytes", "KB", "MB", "GB", "TB"];
    let u = 0;
    while (n >= 1000 && u < units.length - 1) {
        n /= 1024;
        u++;
    }
    return `${number(n, u > 1 && n < 100 ? 1 : 0)} ${units[u]}`;
}
export const speed = (n) => `${number(n / 1048576, n < 10485760 ? 1 : 0)} MB/s`;
export function remaining(seconds) {
    if (seconds < 60)
        return `quedan ${Math.max(1, Math.round(seconds))} s`;
    if (seconds < 3600)
        return `quedan ${Math.round(seconds / 60)} min`;
    return `quedan ${Math.floor(seconds / 3600)} h ${Math.round((seconds % 3600) / 60)} min`;
}
export const count = (n, one, many) => `${n.toLocaleString("es")} ${n === 1 ? one : many}`;
export const baseName = (path) => path.split(/[\\/]/).filter(Boolean).pop() ?? path;
export const when = (ms) => new Date(ms).toLocaleString("es", { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });
