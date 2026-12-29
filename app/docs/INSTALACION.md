# Instalar NexoDrop

1. Copia el instalador a los dos PC y ábrelo en cada uno.
2. Windows SmartScreen avisará de que el editor es desconocido, porque el
   instalador no lleva firma digital. Pulsa **Más información → Ejecutar de todas formas**.
3. Acepta el permiso de administrador. Se usa para instalar y para añadir una
   regla de firewall limitada a tu red local, en redes privadas y de dominio.
4. Abre NexoDrop en los dos equipos. Aparecerán solos en unos segundos.

Si Windows tiene tu red marcada como **pública**, NexoDrop lo dirá y ofrecerá
el botón **Permitir**.

**Idioma:** el instalador usa el de Windows. NexoDrop se abre en inglés; se cambia
en **Settings → Language**.

**Actualizar:** ejecuta el instalador nuevo encima; se conservan los ajustes.
**Desinstalar:** Configuración → Aplicaciones → NexoDrop. También quita la regla del firewall.

## Versión portable

No se instala. Descomprime el ZIP en una carpeta o un USB y abre `NexoDrop.exe`.
Los ajustes se guardan al lado, en `Datos`, separados por equipo. No borres
`portable.txt`: es lo que activa este modo. La primera vez, Windows puede pedir
permiso para el firewall. Necesita WebView2, incluido en Windows 11 y en casi
todos los Windows 10.

## Crear el instalador y la versión portable

Hacen falta Rust y Node. En la carpeta del proyecto: `npm install` y `npm run entrega` (los deja en `entrega/`).
Para firmarlo, añade el certificado en `bundle.windows.certificateThumbprint` de `tauri.conf.json`.
`cargo build` por sí solo basta para la aplicación; tras cambiar TypeScript, `npm run ui` antes.
