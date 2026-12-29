// Reúne en entrega/ el instalador y la versión portable (ZIP).
import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";

const { version } = JSON.parse(readFileSync("tauri.conf.json", "utf8"));
const work = "target/portable";
rmSync(work, { recursive: true, force: true });
mkdirSync(`${work}/NexoDrop`, { recursive: true });
mkdirSync("entrega", { recursive: true });
copyFileSync("target/release/nexodrop.exe", `${work}/NexoDrop/NexoDrop.exe`);
copyFileSync("../LICENSE", `${work}/NexoDrop/LICENSE.txt`);
writeFileSync(`${work}/NexoDrop/portable.txt`, "This file turns on NexoDrop's portable mode. Do not delete it.\r\nEste archivo activa el modo portable de NexoDrop. No lo borres.\r\n");
const text = (name, lines) => writeFileSync(`${work}/NexoDrop/${name}`, `\uFEFF${lines.join("\r\n")}\r\n`);
text("README.txt", [
  `NexoDrop ${version} portable`,
  "",
  "1. Unzip this folder on each PC (or carry it on a USB drive).",
  "2. Open NexoDrop.exe on both computers. They will find each other.",
  "3. Drag files or folders, and accept on the other computer.",
  "",
  "To change the language, open Settings (top right) and choose it at the top.",
  "Windows will warn that the publisher is unknown: More info > Run anyway.",
  "If the firewall asks, allow access on your network. If you move the folder, it will ask again.",
  "Received files are saved in Downloads\\NexoDrop. Settings are kept in the Datos folder.",
  "To remove it, close NexoDrop and delete the folder.",
]);
text("LEEME.txt", [
  `NexoDrop ${version} portable`,
  "",
  "1. Descomprime esta carpeta en cada PC (o llévala en un USB).",
  "2. Abre NexoDrop.exe en los dos equipos. Aparecerán solos.",
  "3. Arrastra archivos o carpetas y acepta en el otro equipo.",
  "",
  "Para cambiar el idioma, abre Settings (arriba a la derecha) y elígelo en Language.",
  "Windows avisará de que el editor es desconocido: Más información > Ejecutar de todas formas.",
  "Si el firewall pregunta, permite el acceso en tu red. Si mueves la carpeta, volverá a preguntar.",
  "Lo recibido se guarda en Descargas\\NexoDrop. Los ajustes, en la carpeta Datos.",
  "Para quitarlo, cierra NexoDrop y borra la carpeta.",
]);
const zip = `entrega/NexoDrop_${version}_portable.zip`;
rmSync(zip, { force: true });
execFileSync("C:/Windows/System32/tar.exe", ["-a", "-c", "-f", zip, "-C", work, "NexoDrop"]);
const installer = `entrega/NexoDrop_${version}_instalador.exe`;
copyFileSync(`target/release/bundle/nsis/NexoDrop_${version}_x64-setup.exe`, installer);

// Un falso positivo de Defender borraría el programa en el PC de quien lo
// descarga: se analiza aquí, sin aplicar ninguna acción, antes de publicar.
const defender = `${process.env.ProgramFiles}/Windows Defender/MpCmdRun.exe`;
if (existsSync(defender)) {
  for (const file of [zip, installer]) {
    try {
      execFileSync(defender, ["-Scan", "-ScanType", "3", "-File", resolve(file), "-DisableRemediation"], { stdio: "pipe" });
    } catch (e) {
      console.error(`\nDefender marca ${file}. No lo publiques.\n${e.stdout ?? e.message}`);
      process.exit(1);
    }
  }
  console.log("Defender: sin amenazas en el instalador ni en el ZIP.");
} else {
  console.warn("No se ha encontrado Defender: analiza los archivos de entrega/ antes de publicar.");
}
