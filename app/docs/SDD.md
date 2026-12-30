# NexoDrop — Documento de diseño (SDD)

Versión del protocolo: 1 · Plataforma: Windows 10/11 x64

## 1. Resumen

NexoDrop envía archivos y carpetas directamente entre dos PC con Windows de la
misma red local. Abrir, arrastrar, aceptar, guardar. No hay servidor, cuenta ni
servicio residente: si la ventana está cerrada, no existe ningún proceso ni socket.

## 2. Análisis de requisitos: conflictos resueltos

| Punto de la especificación | Conflicto | Decisión |
|---|---|---|
| «El receptor debe aprobar cada solicitud» y ajuste «Confirmación de recepción» | Un ajuste que la desactive contradice la regla | Por defecto se pregunta siempre. El ajuste solo permite omitir la pregunta a equipos **ya aceptados antes**, reconocidos por su certificado |
| «Eliminar temporales ante errores» y «Reanudar / recuperarse de desconexiones» | Borrar impide reanudar | Cancelación, error de integridad y cierre: se borran al momento. Corte de red: se conservan 10 minutos para continuar y luego se borran |
| «Evitar escaneos constantes» y «eliminar equipos desconectados» | Hay que saber si siguen ahí | Nunca se recorre la red. Solo se envía un paquete UDP mínimo cada 10 s a los equipos **ya visibles** |
| «Redes privadas de Windows» y sencillez | Muchos PC domésticos tienen la red marcada como pública | El instalador abre el firewall solo en redes privadas y de dominio. En una red pública la aplicación lo explica y ofrece un botón que abre la página del firewall de Windows. El programa nunca se eleva ni cambia el firewall |

## 3. Arquitectura

```mermaid
flowchart TB
  subgraph WebView[Frontend: TypeScript + HTML + CSS]
    V[Vistas y arrastrar/soltar]
  end
  subgraph Bin[Ejecutable]
    UI[ui: comandos y eventos Tauri]
    NOT[notifications]
  end
  subgraph Lib[Biblioteca nexodrop, sin dependencia de Tauri]
    NODE[node: estado y ciclo de vida]
    DISC[device_discovery]
    CONN[connection_manager]
    ENG[transfer_engine]
    PROTO[protocol]
    SEC[security]
    ID[device_identity]
    FM[file_manager]
    INT[integrity]
    NET[network_monitor]
    FW[firewall]
    SET[settings]
  end
  V <--> UI
  UI --> NODE
  UI --> NOT
  NODE --> DISC & CONN & ENG & NET & SET & FW
  CONN --> SEC --> ID
  ENG --> PROTO & FM & INT
```

La biblioteca no conoce la interfaz: emite eventos por un canal. Por eso las pruebas
pueden arrancar dos nodos completos en un mismo proceso.

### Estados

```mermaid
stateDiagram-v2
  [*] --> INACTIVE
  INACTIVE --> READY: abrir / activar
  READY --> CONNECTED: conexión TLS
  CONNECTED --> TRANSFERRING: aceptada
  CONNECTED --> READY: rechazada
  TRANSFERRING --> COMPLETED: SHA-256 correcto
  TRANSFERRING --> READY: cancelada o fallida
  COMPLETED --> READY
  READY --> INACTIVE: cerrar / desactivar
```

## 4. Descubrimiento

- **Principal, mDNS/DNS-SD**: servicio `_nexodrop._tcp.local.` con TXT `v`, `id`, `name`, `user`.
- **Complementario, UDP 47654**: al abrir y al cambiar la red se envía un `hello` por
  difusión; quien lo oye responde `here` directamente. Al cerrar se envía `bye`.
- Un equipo que no responde a 3 comprobaciones desaparece de la lista.
- La identidad es la huella del certificado, no la IP: si cambia la IP, el equipo sigue siendo el mismo.

## 5. Protocolo

TCP (puerto 47654, u otro libre si está ocupado; se anuncia solo) → TLS 1.3 con
certificado en ambos lados → tramas `[tipo u8][longitud u32 BE][contenido]`.
Tipo 1 = control en JSON; tipo 2 = datos.

```mermaid
sequenceDiagram
  participant E as Emisor
  participant R as Receptor
  E->>R: TCP + TLS 1.3 (certificados mutuos)
  E->>R: Offer (id, nombre, lista de archivos, tamaños, fechas)
  R->>R: valida nombres, límites, espacio y duplicados
  R-->>E: Answer (rechazada) o Answer (plan por archivo: posición inicial u omitir)
  loop cada archivo
    E->>R: FileStart, Data..., FileEnd (SHA-256)
    R->>R: compara hash y mueve de temporal a definitivo
    R-->>E: FileResult
  end
  Note over E,R: Pause / Resume / Cancel en ambos sentidos
  E->>R: Finish
  R-->>E: Finish
```

Reanudación: tras un corte, el emisor vuelve a conectar (4 intentos espaciados, con la
IP más reciente) usando el mismo identificador de transferencia. El receptor solo
continúa sin preguntar si el certificado y la lista de archivos son idénticos a los aprobados.

## 6. Modelo de seguridad

| Amenaza | Medida |
|---|---|
| Escucha en la red | TLS 1.3 |
| Suplantación de un equipo anunciado | La huella del certificado debe coincidir con la anunciada |
| Intermediario en el primer contacto | Código de 6 cifras derivado de la sesión TLS, visible en ambas pantallas |
| Rutas maliciosas (`..`, `C:\`, `a:b`, `CON`) | Se rechaza la oferta completa antes de preguntar |
| Enlaces o uniones dentro de la carpeta de destino | Se comprueba la ruta real de cada carpeta antes de escribir |
| Sobrescritura | Política explícita; por defecto se pregunta |
| Llenar disco o memoria | Límite configurable, espacio libre comprobado, tramas y manifiesto acotados, máximo de solicitudes pendientes |
| Acceso desde Internet | Solo se aceptan direcciones locales |
| Acceso remoto a archivos | El protocolo no tiene ninguna orden para leer o listar: solo se puede ofrecer |

## 7. Decisiones tecnológicas

| Dependencia | Por qué |
|---|---|
| Tauri 2, Tokio, TypeScript | Exigidas. TypeScript se compila con `tsc`, sin empaquetador: no hace falta |
| `mdns-sd` | mDNS/DNS-SD en Rust puro, sin instalar Bonjour |
| `rustls` + `ring`, `rcgen` | TLS 1.3 sin OpenSSL; certificado propio generado en el primer inicio |
| `sha2` | SHA-256 con aceleración por hardware |
| `windows` | Firewall, espacio en disco y aviso de cambio de red del propio sistema |
| Complementos oficiales de Tauri: diálogos, notificaciones, instancia única | Funciones nativas sin código propio |

### Idiomas

Un archivo por idioma en `locales/`, incrustado en el programa y común a la ventana y a los
avisos de Windows (`i18n`). El núcleo y el protocolo siguen hablando en español y cada equipo
traduce al suyo justo antes de mostrar: dos equipos con idiomas distintos se entienden, y
también con la versión 1.1.0. Un mensaje nuevo del núcleo necesita su clave `core.*` en todos los archivos.

## 8. Riesgos

| Riesgo | Respuesta |
|---|---|
| Firewall o red pública | Detección, explicación y botón «Permitir», que abre la página de Windows |
| Falso positivo del antivirus | Sin elevación ni cambios de firewall en el programa, datos de versión completos, análisis con Defender antes de publicar. La solución de fondo es la firma digital |
| Router con aislamiento de clientes | No se puede evitar por software; se explica |
| Subredes distintas | mDNS y difusión no cruzan routers: limitación documentada |
| Sin certificado de firma | Windows SmartScreen avisará al instalar. La copia de Microsoft Store la firma Microsoft |
| Windows 10 sin WebView2 | El instalador incluye el instalador de WebView2 (necesita Internet solo en ese caso) |

## 9. MVP y fases

MVP: instalar, descubrir, identificar, conectar, arrastrar, aceptar, guardar, progreso, SHA-256 y cierre limpio.
Después: carpetas, duplicados, pausa, reintento, historial, notificaciones e instalador.

## 10. Estrategia de pruebas

1. **Unitarias**: nombres y rutas, duplicados, tramas, hash.
2. **Integración**: dos nodos reales por TCP+TLS: archivos, carpetas, rechazo, cancelación, pausa, corte y reanudación, suplantación, archivo alterado, cierre a mitad.
3. **Interfaz**: dos ventanas reales de la aplicación en un mismo PC.
4. **Manual, en dos PC**: Wi-Fi, Ethernet, cambio de IP e instalación (ver `PRUEBAS.md`).
