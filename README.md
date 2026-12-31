# Control AV

App de escritorio para Windows que reúne en un solo botón los pasos que un equipo de audio y video hace a mano entre **JW Library**, **OBS** y **Zoom**. Está pensada para voluntarios nuevos: muestra en qué estado está todo y, si un paso falla, se detiene y dice qué falta por hacer.

> **En desarrollo.** La versión publicada funciona en **modo simulado**: se puede instalar y probar, pero no controla nada de verdad. El control de OBS, las ventanas y Zoom ya está programado, pero solo en la [versión de pruebas](docs/releasing.md#versión-de-pruebas), y todavía se está probando en Windows.

## Qué hace

- **Discursante por Zoom:** lo pone en las teles, muestra una imagen y vuelve a como estaba.
- **Asignaciones por Zoom:** espera a que una o dos personas enciendan su cámara, las destaca y las pone en las teles.
- **Revisar sistema:** comprueba antes de empezar que todo esté conectado y en su lugar.
- **Restaurar:** regresa todo al estado normal desde cualquier punto.
- **Avisos:** si se cierra el proyector, cambia lo que se ve en las teles o alguien de la asignación apaga su cámara, lo dice. No lo corrige sola.
- **Si se cierra a la mitad:** al volver a abrirla, dice qué estaba pasando y con quién.
- **Teclas rápidas:** de F1 a F4 para las acciones más usadas, aunque otro programa esté al frente. Cada botón muestra la suya. «Poner discursante» y «Restaurar» también pueden tener una. Por ahora solo en la versión de pruebas.
- **Registro e informe:** guarda lo que hace en un archivo por día, durante 30 días. **Copiar informe** prepara un texto para enviar cuando algo falla.

## Instalar

Necesitas Windows 10 u 11.

1. Descarga el archivo que termina en `-setup.exe` de la [última versión](https://github.com/Interiano17/control-av/releases/latest).
2. Ábrelo. Windows puede mostrar una advertencia de SmartScreen, porque la app no tiene un certificado de firma de código. Para continuar, elige **Más información → Ejecutar de todas formas**.

La app busca versiones nuevas al abrirse y siempre pregunta antes de instalarlas. Sin internet funciona igual.

## Qué necesita para controlar el equipo

Solo hace falta con la versión de pruebas, porque la publicada lo simula todo:

- **OBS** 30.2 o posterior, con el servidor WebSocket activado y la cámara virtual iniciada.
- **Zoom** de escritorio, con la opción «Usar monitores duales», el panel de participantes separado y la laptop como anfitrión de la reunión.
- **JW Library**, con su ventana multimedia abierta en la pantalla de las teles.

La [guía de pruebas](docs/pruebas-laptop-propia.md) explica cómo preparar cada uno.

## Privacidad

- La configuración, los nombres de las asignaciones y el registro se quedan en la computadora. El registro puede tener nombres de participantes.
- El informe cambia los nombres que la app conoce por «Persona 1», «Persona 2»… Aun así, léelo antes de enviarlo.
- No pide la cuenta de Zoom ni usa su API: controla el programa que ya está abierto.
- Solo se conecta a internet para buscar y descargar versiones nuevas en GitHub.

## Desarrollo

Está hecha con [Tauri 2](https://tauri.app), Rust, Svelte 5 y TypeScript. Se puede desarrollar en Linux, porque JW Library, OBS y Zoom están simulados.

Necesitas Node.js 24, Rust 1.92 o posterior y los [requisitos de Tauri](https://tauri.app/start/prerequisites/) para tu sistema.

```sh
npm install
npm run tauri dev
```

Para controlar el equipo real, consulta [la versión de pruebas](docs/releasing.md#versión-de-pruebas). En Linux solo OBS puede ser real; las ventanas y Zoom necesitan Windows.

En desarrollo aparece un panel de simulador para apagar cámaras, desconectar OBS o provocar fallos.

| Comando | Para qué sirve |
|---|---|
| `npm run check` | Revisa los tipos de la interfaz |
| `npm test` | Pruebas de la interfaz |
| `npm run test:rust` | Pruebas de Rust |
| `npm run bindings` | Regenera los tipos de TypeScript a partir de Rust |
| `cargo clippy --all-targets --manifest-path src-tauri/Cargo.toml -- -D warnings` | Revisa el código de Rust, igual que en GitHub |

El estado y todas las decisiones viven en Rust (`src-tauri/`). La interfaz (`src/`) solo muestra ese estado y envía las acciones.

### Documentos

- [Publicar versiones](docs/releasing.md): la firma, los releases y la versión de pruebas.
- [Guía de pruebas](docs/pruebas-laptop-propia.md): qué comprobar en Windows con el equipo real.
- [Análisis del 25 de diciembre](docs/analisis-2026-12-25.md): los problemas encontrados y qué falta por hacer.

---

Proyecto independiente, sin relación oficial con JW Library, OBS ni Zoom.
