// Un falso positivo de Defender borraría el programa en el PC de quien lo
// descarga: se analiza aquí, sin aplicar ninguna acción, antes de publicar.
import { execFileSync } from "node:child_process";
import { existsSync } from "node:fs";
import { resolve } from "node:path";

export function scan(...files) {
  const defender = `${process.env.ProgramFiles}/Windows Defender/MpCmdRun.exe`;
  if (!existsSync(defender)) {
    console.warn("No se ha encontrado Defender: analiza los archivos de entrega/ antes de publicar.");
    return;
  }
  for (const file of files) {
    try {
      execFileSync(defender, ["-Scan", "-ScanType", "3", "-File", resolve(file), "-DisableRemediation"], { stdio: "pipe" });
    } catch (e) {
      console.error(`\nDefender marca ${file}. No lo publiques.\n${e.stdout ?? e.message}`);
      process.exit(1);
    }
  }
  console.log(`Defender: sin amenazas en ${files.join(" ni en ")}.`);
}
