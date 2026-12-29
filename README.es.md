<p align="center">
  <img src="app/icons/128x128@2x.png" alt="Logo de NexoDrop" width="128">
</p>

<h1 align="center">NexoDrop</h1>

<p align="center">
  Envía archivos y carpetas entre equipos Windows de la misma red local.<br>
  Sin cuentas, sin nube y sin servidores.
</p>

<p align="center">
  <a href="https://github.com/vgarcias/NexoDrop/releases/latest"><strong>Descargar NexoDrop</strong></a>
</p>

<p align="center"><a href="README.md">English</a> · <strong>Español</strong></p>

## Cómo se usa

1. Abre NexoDrop en los dos equipos. Aparecerán solos en unos segundos.
2. Arrastra archivos o carpetas a la ventana y elige el equipo de destino.
3. Acepta en el otro equipo. Lo recibido se guarda en `Descargas\NexoDrop`.

## Descarga

Para Windows 10 y 11 de 64 bits. Está en la [última versión publicada](https://github.com/vgarcias/NexoDrop/releases/latest):

| Archivo | Para qué sirve |
|---|---|
| `NexoDrop_…_instalador.exe` | Se instala en el equipo y configura el firewall. Pide permiso de administrador. |
| `NexoDrop_…_portable.zip` | No se instala. Descomprímelo en una carpeta o un USB y abre `NexoDrop.exe`. |

El programa no lleva firma digital, así que Windows avisará de que el editor es
desconocido. Para continuar, pulsa **Más información → Ejecutar de todas formas**.

Si algo más lo impide, mira [Problemas al instalar](#problemas-al-instalar). El
resto está en la [guía de instalación](app/docs/INSTALACION.md).

## Qué ofrece

- Envío de archivos y carpetas completas, en ambos sentidos a la vez.
- Pausa, cancelación y reanudación si se corta la red.
- Comprobación de cada archivo con SHA-256 al recibirlo.
- Elección ante archivos repetidos: conservar ambos, reemplazar u omitir.
- Historial, notificaciones y tema claro u oscuro.
- Diez idiomas, que se cambian al momento.
- Nada en segundo plano: al cerrar la ventana, se cierra del todo.

## Idiomas

NexoDrop se abre en inglés. Para cambiarlo, pulsa **Settings** (arriba a la
derecha) y elige el idioma en **Language**, el primer ajuste.

English · Español · 简体中文 · हिन्दी · العربية · Português (Brasil) · Français · Русский · Deutsch · 日本語

Cada equipo puede usar un idioma distinto. Los textos están en
[`app/locales`](app/locales), un archivo por idioma: las correcciones son bienvenidas.

## Privacidad y seguridad

- Los archivos van directamente de un equipo a otro, cifrados con TLS 1.3.
- Por defecto, cada envío necesita tu aprobación.
- La primera vez con un equipo, ambas pantallas muestran un código de 6 cifras para confirmar que es el correcto.
- Solo se aceptan conexiones de la red local.
- Nadie puede ver ni pedir tus archivos: el protocolo solo permite ofrecer envíos.

El modelo de seguridad completo está en el [documento de diseño](app/docs/SDD.md#6-modelo-de-seguridad).

## Problemas al instalar

NexoDrop no lleva firma digital, y Windows desconfía de los programas nuevos sin
firmar. Casi todos estos avisos vienen de ahí. Sáltalos solo con archivos
descargados de la [página de versiones](https://github.com/vgarcias/NexoDrop/releases)
de este repositorio.

- **El navegador no guarda la descarga.** En Edge, abre **Descargas**, pulsa
  **···** junto al archivo y elige **Conservar → Mostrar más → Conservar de todos modos**.
- **«Windows protegió su PC».** Pulsa **Más información → Ejecutar de todas formas**.
- **Smart App Control (Control inteligente de aplicaciones) bloquea el programa.**
  Esta protección de Windows 11 no deja abrir programas sin firma ni admite
  excepciones, así que NexoDrop no funciona mientras esté activada. Se desactiva
  en **Seguridad de Windows → Control de aplicaciones y navegador**, pero eso
  afecta a todos los programas y en algunos equipos no se puede volver a activar
  sin restablecer Windows. Valóralo antes.
- **El antivirus borra o bloquea el archivo.** La versión 1.2.0 daba un falso
  positivo en Microsoft Defender (`Trojan:Win32/Bearfoos.A!ml`): usa la 1.2.1 o
  una posterior. Si te ocurre con una versión más reciente, no desactives el
  antivirus: [abre una incidencia](https://github.com/vgarcias/NexoDrop/issues)
  con el nombre de la detección.
- **No tienes cuenta de administrador.** El instalador la necesita. Usa la
  versión portable, que no se instala.
- **Falta WebView2.** Windows 11 lo incluye; algunos Windows 10, no. El
  instalador lo descarga, así que en ese caso necesita Internet. La versión
  portable muestra un aviso y no se abre: instala WebView2 desde la
  [web de Microsoft](https://developer.microsoft.com/microsoft-edge/webview2/).
- **La versión portable no guarda los ajustes en su carpeta.** Descomprime el
  ZIP entero antes de abrir `NexoDrop.exe`, no borres `portable.txt` y usa una
  carpeta en la que puedas escribir.
- **Windows pregunta por el firewall al abrir la versión portable.** Permite el
  acceso en redes privadas; si no, los demás equipos no podrán enviarte archivos.
  Volverá a preguntar si mueves la carpeta.
- **«Esta aplicación no se puede ejecutar en el equipo».** NexoDrop solo
  funciona en Windows 10 y 11 de 64 bits.

En un equipo administrado por una empresa, algunas de estas opciones pueden no
aparecer: consúltalo con quien lo administra.

## Si no aparece el otro equipo

- Comprueba que NexoDrop está abierto y visible en los dos.
- Conéctalos al mismo router. Las redes de invitados suelen aislar los equipos.
- Si aparece un aviso del firewall, pulsa **Permitir**.
- Desactiva la VPN un momento.

Los equipos que están en subredes distintas no se descubren entre sí.

## Compilar desde el código

Necesitas Windows, [Rust](https://rustup.rs) y [Node.js](https://nodejs.org).

```powershell
cd app
npm install
npm run entrega
```

El instalador y el ZIP quedan en `app/entrega/`. Para ejecutar las pruebas, usa
`cargo test`; el resto está en [PRUEBAS.md](app/docs/PRUEBAS.md).

Hecho con [Tauri 2](https://tauri.app), Rust y TypeScript.

## Licencia

[MIT](LICENSE)
