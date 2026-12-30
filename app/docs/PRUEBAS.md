# Pruebas

## Automáticas (hechas en un solo PC)

| Orden | Qué comprueba |
|---|---|
| `cargo test` | Rutas peligrosas, duplicados, hash, tramas; dos nodos por TCP+TLS: carpetas y nombres especiales, rechazo, reintento, pausa, cancelación, corte y reanudación, cierre a mitad, equipo suplantado, archivo alterado, límite de tamaño, ambos sentidos a la vez; idiomas completos |
| `node tests/ventana.mjs` | Dos ventanas reales: encontrarse, enviar, aceptar, rechazar, pausar, historial, ajustes, cierre completo y los diez idiomas (nada sin traducir ni fuera de la ventana) |
| `node tests/portable.mjs` | La versión portable: se abre, guarda los datos a su lado y se cierra |
| `cargo test --test red_real -- --ignored` | mDNS por la tarjeta de red real y lectura del firewall |

## Antes de publicar

`npm run entrega` se detiene con un error si ocurre alguna de estas dos cosas:

- El ejecutable contiene la ruta de la carpeta de usuario de quien compila
  (`installer/build.mjs` la sustituye por `~` con `--remap-path-prefix`).
- Defender marca el instalador o el ZIP (`installer/portable.mjs`).

Para analizar un archivo a mano, sin que Defender lo borre:
`& "$env:ProgramFiles\Windows Defender\MpCmdRun.exe" -Scan -ScanType 3 -File "<ruta completa>" -DisableRemediation`

## Pendientes: necesitan dos PC

- [ ] Instalar en ambos; se ven en pocos segundos.
- [ ] Botón «Permitir» en una red pública.
- [ ] Arrastrar desde el Explorador a la zona central y a una tarjeta.
- [ ] Wi-Fi ↔ Wi-Fi, Ethernet ↔ Ethernet y combinado.
- [ ] Apagar el Wi-Fi durante un envío y volver a conectarlo (cambio de IP incluido).
- [ ] Aviso de Windows al recibir con la ventana minimizada.
- [ ] Instalar desde Microsoft Store y enviar en ambos sentidos.
- [ ] Desinstalar: no quedan ni programa ni regla de firewall.

Límite conocido: entre subredes distintas los equipos no se descubren.
