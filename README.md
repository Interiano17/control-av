# Control AV

App de escritorio para Windows que reúne en un solo botón los pasos que un equipo de audio y video hace a mano entre **JW Library**, **OBS** y **Zoom**. Está pensada para voluntarios nuevos: muestra en qué estado está todo y, si un paso falla, se detiene y dice qué falta por hacer.

> **En desarrollo.** Por ahora funciona en **modo simulado**: se puede instalar y probar, pero todavía no controla JW Library, OBS ni Zoom.

## Qué hace

- **Discursante por Zoom:** lo pone en las teles, muestra una imagen y vuelve a como estaba.
- **Asignaciones por Zoom:** espera a que una o dos personas enciendan su cámara, las destaca y las pone en las teles.
- **Revisar sistema:** comprueba antes de empezar que todo esté conectado y en su lugar.
- **Restaurar:** regresa todo al estado normal desde cualquier punto.

## Instalar

Necesitas Windows 10 u 11.

1. Descarga el archivo que termina en `-setup.exe` de la [última versión](https://github.com/Interiano17/control-av/releases/latest).
2. Ábrelo. Windows puede mostrar una advertencia de SmartScreen, porque la app no tiene un certificado de firma de código. Para continuar, elige **Más información → Ejecutar de todas formas**.

La app busca versiones nuevas al abrirse y siempre pregunta antes de instalarlas. Sin internet funciona igual.

## Desarrollo

Está hecha con [Tauri 2](https://tauri.app), Rust, Svelte 5 y TypeScript. Se puede desarrollar en Linux, porque JW Library, OBS y Zoom están simulados.

Necesitas Node.js 24, Rust 1.92 o posterior y los [requisitos de Tauri](https://tauri.app/start/prerequisites/) para tu sistema.

```sh
npm install
npm run tauri dev
```

Para trabajar con un OBS real, consulta [la versión de pruebas](docs/releasing.md#versión-de-pruebas).

En desarrollo aparece un panel de simulador para apagar cámaras, desconectar OBS o provocar fallos.

| Comando | Para qué sirve |
|---|---|
| `npm run check` | Revisa los tipos de la interfaz |
| `npm test` | Pruebas de la interfaz |
| `npm run test:rust` | Pruebas de Rust |
| `npm run bindings` | Regenera los tipos de TypeScript a partir de Rust |

El estado y todas las decisiones viven en Rust (`src-tauri/`). La interfaz (`src/`) solo muestra ese estado y envía las acciones.

Para publicar una versión, consulta [docs/releasing.md](docs/releasing.md).

---

Proyecto independiente, sin relación oficial con JW Library, OBS ni Zoom.
