// Compila el instalador sin rutas personales. Sin esto, las rutas del código
// de las dependencias (~/.cargo/registry/...) quedan dentro del ejecutable con
// el nombre de usuario de Windows de quien compila.
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { homedir } from "node:os";

const home = homedir();
const before = process.env.CARGO_ENCODED_RUSTFLAGS?.split("\x1f") ?? process.env.RUSTFLAGS?.split(/\s+/) ?? [];
const flags = [...before, `--remap-path-prefix=${home}=~`].filter(Boolean);
execFileSync(process.execPath, ["node_modules/@tauri-apps/cli/tauri.js", "build", "--bundles", "nsis"], {
  stdio: "inherit",
  env: { ...process.env, CARGO_ENCODED_RUSTFLAGS: flags.join("\x1f") },
});

const exe = readFileSync("target/release/nexodrop.exe");
const leaked = [home, home.replaceAll("\\", "/")].some((p) => exe.includes(p, 0, "latin1") || exe.includes(p, 0, "utf16le"));
if (leaked) {
  console.error(`\nEl ejecutable contiene la ruta personal ${home}. No lo publiques.`);
  process.exit(1);
}
