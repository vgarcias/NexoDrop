// Textos de la ventana en el idioma elegido. Llegan de Rust al arrancar; al
// cambiar de idioma la ventana se recarga, así que no cambian por el camino.
export let lang = "en";
let texts = {};
let plural = new Intl.PluralRules(lang);
const rtl = () => lang === "ar";
export function useLanguage(code, all) {
    lang = code;
    texts = all;
    plural = new Intl.PluralRules(code);
    document.documentElement.lang = code;
    document.documentElement.dir = rtl() ? "rtl" : "ltr";
    document.querySelectorAll("[data-t]").forEach((e) => (e.textContent = t(e.dataset.t)));
    document.querySelectorAll("[data-t-label]").forEach((e) => {
        const label = t(e.dataset.tLabel);
        e.setAttribute("aria-label", label);
        if (e.tagName === "BUTTON" && !("close" in e.dataset))
            e.title = label;
    });
    document.querySelectorAll("[data-t-title]").forEach((e) => (e.title = t(e.dataset.tTitle)));
}
export const number = (n, digits = 0) => n.toLocaleString(lang, { minimumFractionDigits: digits, maximumFractionDigits: digits });
export const percent = (part) => Math.min(part, 1).toLocaleString(lang, { style: "percent", roundingMode: "floor" });
/** Texto con sus huecos rellenos. `n` elige además la forma plural. */
export function t(key, values = {}) {
    const found = texts[key] ?? key;
    const text = typeof found === "string" ? found : (found[plural.select(Number(values.n))] ?? found.other ?? key);
    return text.replace(/\{(\w+)\}/g, (gap, name) => {
        const v = values[name];
        if (v === undefined)
            return gap;
        const shown = typeof v === "number" ? number(v) : v;
        // Un nombre latino dentro de una frase en árabe se aísla para no desordenarla.
        return rtl() ? `\u2068${shown}\u2069` : shown;
    });
}
