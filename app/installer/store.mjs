// Crea en entrega/ el paquete MSIX para Microsoft Store. Va sin firmar: la Store
// lo firma al publicarlo. Necesita winapp (winget install Microsoft.WinAppCli).
import { execFileSync } from "node:child_process";
import { copyFileSync, cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { scan } from "./defender.mjs";

const { version } = JSON.parse(readFileSync("tauri.conf.json", "utf8"));
const work = "target/store";
const msix = `entrega/NexoDrop_${version}_store.msix`;
rmSync(work, { recursive: true, force: true });
rmSync(msix, { force: true });
mkdirSync(work, { recursive: true });
mkdirSync("entrega", { recursive: true });
copyFileSync("target/release/nexodrop.exe", `${work}/NexoDrop.exe`);
copyFileSync("../LICENSE", `${work}/LICENSE.txt`);
cpSync("store/Assets", `${work}/Assets`, { recursive: true });
// La Store exige cuatro cifras y se reserva la última, que debe ser 0.
const manifest = readFileSync("store/Package.appxmanifest", "utf8");
writeFileSync(`${work}/AppxManifest.xml`, manifest.replace('Version="0.0.0.0"', `Version="${version}.0"`));
execFileSync("winapp", ["package", work, "--manifest", `${work}/AppxManifest.xml`, "--no-sign", "--output", msix], {
  stdio: "inherit",
  env: { ...process.env, WINAPP_CLI_TELEMETRY_OPTOUT: "1" },
});
scan(msix);
