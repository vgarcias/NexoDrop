// Reúne en entrega/ el instalador y la versión portable (ZIP).
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";

const { version } = JSON.parse(readFileSync("tauri.conf.json", "utf8"));
const work = "target/portable";
rmSync(work, { recursive: true, force: true });
mkdirSync(`${work}/NexoDrop`, { recursive: true });
mkdirSync("entrega", { recursive: true });
copyFileSync("target/release/nexodrop.exe", `${work}/NexoDrop/NexoDrop.exe`);
copyFileSync("../LICENSE", `${work}/NexoDrop/LICENSE.txt`);
writeFileSync(`${work}/NexoDrop/portable.txt`, "Este archivo activa el modo portable de NexoDrop. No lo borres.\r\n");
writeFileSync(`${work}/NexoDrop/LEEME.txt`, `\uFEFF${[
  `NexoDrop ${version} portable`,
  "",
  "1. Descomprime esta carpeta en cada PC (o llévala en un USB).",
  "2. Abre NexoDrop.exe en los dos equipos. Aparecerán solos.",
  "3. Arrastra archivos o carpetas y acepta en el otro equipo.",
  "",
  "Windows avisará de que el editor es desconocido: Más información > Ejecutar de todas formas.",
  "Si el firewall pregunta, permite el acceso en tu red. Si mueves la carpeta, volverá a preguntar.",
  "Lo recibido se guarda en Descargas\\NexoDrop. Los ajustes, en la carpeta Datos.",
  "Para quitarlo, cierra NexoDrop y borra la carpeta.",
].join("\r\n")}\r\n`);
const zip = `entrega/NexoDrop_${version}_portable.zip`;
rmSync(zip, { force: true });
execFileSync("C:/Windows/System32/tar.exe", ["-a", "-c", "-f", zip, "-C", work, "NexoDrop"]);
copyFileSync(`target/release/bundle/nsis/NexoDrop_${version}_x64-setup.exe`, `entrega/NexoDrop_${version}_instalador.exe`);
