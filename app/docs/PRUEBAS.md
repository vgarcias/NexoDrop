# Pruebas

## Automáticas (hechas en un solo PC)

| Orden | Qué comprueba |
|---|---|
| `cargo test` | Rutas peligrosas, duplicados, hash, tramas; dos nodos por TCP+TLS: carpetas y nombres especiales, rechazo, reintento, pausa, cancelación, corte y reanudación, cierre a mitad, equipo suplantado, archivo alterado, límite de tamaño, ambos sentidos a la vez; idiomas completos |
| `node tests/ventana.mjs` | Dos ventanas reales: encontrarse, enviar, aceptar, rechazar, pausar, historial, ajustes, cierre completo y los diez idiomas (nada sin traducir ni fuera de la ventana) |
| `node tests/portable.mjs` | La versión portable: se abre, guarda los datos a su lado y se cierra |
| `cargo test --test red_real -- --ignored` | mDNS por la tarjeta de red real y lectura del firewall |

## Pendientes: necesitan dos PC

- [ ] Instalar en ambos; se ven en pocos segundos.
- [ ] Botón «Permitir» en una red pública.
- [ ] Arrastrar desde el Explorador a la zona central y a una tarjeta.
- [ ] Wi-Fi ↔ Wi-Fi, Ethernet ↔ Ethernet y combinado.
- [ ] Apagar el Wi-Fi durante un envío y volver a conectarlo (cambio de IP incluido).
- [ ] Aviso de Windows al recibir con la ventana minimizada.
- [ ] Desinstalar: no quedan ni programa ni regla de firewall.

Límite conocido: entre subredes distintas los equipos no se descubren.
