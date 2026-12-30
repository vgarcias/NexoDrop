# Ficha de Microsoft Store

Textos para Partner Center. Id. de la Store: `9NXS1ZBM9X2C`.

| Apartado | Valor |
|---|---|
| Precio y mercados | Gratis, todos los mercados |
| Categoría | Utilidades y herramientas → Administrador de archivos |
| Política de privacidad | https://github.com/vgarcias/NexoDrop/blob/main/PRIVACY.md |
| Sitio web | https://github.com/vgarcias/NexoDrop |
| Soporte | https://github.com/vgarcias/NexoDrop/issues |
| Paquete | `entrega/NexoDrop_<versión>_store.msix` (`npm run store`) |
| Capturas | `shots/store/en` y `shots/store/es` (`node store/capturas.mjs`) |

## Justificación de `runFullTrust`

> NexoDrop is a Win32 desktop app (Rust and WebView2) packaged as MSIX. It needs full trust to run its desktop process, to read the files and folders the user chooses to send, to save received files in the folder the user chooses, and to declare the inbound firewall rules (private and domain networks only) that let other computers on the same local network send files. It never elevates and does not run in the background.

## Notas para la certificación

> No account is needed. To test a transfer, install NexoDrop on two Windows PCs on the same local network (set as a private network). They find each other in a few seconds. Drag a file onto the window on one PC and accept it on the other. With a single PC, the app opens and shows that no other computers have been found; this is expected. If the network is set as public, the app shows a notice explaining that Windows Firewall blocks incoming files.

## English

**Description**

> Send files and folders between Windows computers on the same local network. No accounts, no cloud, no servers.
>
> Open NexoDrop on both computers and they find each other in a few seconds. Drag files or folders onto the window, choose the destination computer, and accept on the other one.
>
> Files go straight from one computer to the other, encrypted with TLS 1.3. The first time you use a computer, both screens show a 6-digit code so you can check it is the right one. By default, every transfer needs approval.
>
> NexoDrop is free and open source. When you close the window, it closes completely.

**Features**

- Send files and whole folders, in both directions at once
- Pause, cancel, and resume if the network drops
- Every file is checked with SHA-256 when it arrives
- Choose what to do with duplicates: keep both, replace or skip
- History, notifications, and light or dark theme
- Ten languages

**Keywords:** file transfer, share files, local network, LAN, Wi-Fi, send files

## Español

**Descripción**

> Envía archivos y carpetas entre equipos Windows de la misma red local. Sin cuentas, sin nube y sin servidores.
>
> Abre NexoDrop en los dos equipos y se encontrarán en unos segundos. Arrastra archivos o carpetas a la ventana, elige el equipo de destino y acepta en el otro.
>
> Los archivos van directamente de un equipo a otro, cifrados con TLS 1.3. La primera vez con un equipo, ambas pantallas muestran un código de 6 cifras para comprobar que es el correcto. Por defecto, cada envío necesita aprobación.
>
> NexoDrop es gratuito y de código abierto. Al cerrar la ventana, se cierra del todo.

**Características**

- Envío de archivos y carpetas completas, en ambos sentidos a la vez
- Pausa, cancelación y reanudación si se corta la red
- Comprobación de cada archivo con SHA-256 al recibirlo
- Elección ante archivos repetidos: conservar ambos, reemplazar u omitir
- Historial, notificaciones y tema claro u oscuro
- Diez idiomas

**Palabras clave:** enviar archivos, compartir archivos, red local, LAN, Wi-Fi, transferir
