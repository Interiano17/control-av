# Publicar versiones de Control AV

La app busca actualizaciones en los releases de este repositorio. Cada instalador va firmado con una **llave privada**, y la app lo comprueba con la **llave pública** que lleva dentro. Si la firma no corresponde, no instala nada.

## Preparar la firma (una sola vez)

### 1. Generar la llave

En tu computadora, dentro del proyecto:

```sh
npm run tauri -- signer generate -w ~/.tauri/control-av.key
```

Te pide una contraseña. Usa una larga y guárdala en tu gestor de contraseñas. Se crean dos archivos:

| Archivo | Qué es | Dónde va |
|---|---|---|
| `~/.tauri/control-av.key` | Llave **privada** | Solo en los Secrets de GitHub y en tu respaldo |
| `~/.tauri/control-av.key.pub` | Llave **pública** | En `src-tauri/tauri.conf.json` |

No pegues la llave privada ni su contraseña en un chat, un correo o un archivo del repositorio.

### 2. Poner la llave pública en la app

Copia todo el contenido de `control-av.key.pub` (es una sola línea) en `src-tauri/tauri.conf.json`:

```json
"updater": {
  "pubkey": "AQUÍ",
```

Este cambio sí se sube al repositorio.

### 3. Guardar los Secrets en GitHub

En el repositorio: **Settings → Secrets and variables → Actions → New repository secret**. Crea estos dos:

| Nombre | Valor |
|---|---|
| `TAURI_SIGNING_PRIVATE_KEY` | Todo el contenido de `control-av.key` |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | La contraseña de la llave |

GitHub no vuelve a mostrar un Secret después de guardarlo, así que **no sirve como respaldo**.

### 4. Hacer el respaldo

Guarda `control-av.key`, `control-av.key.pub` y la contraseña en dos lugares fuera de esta computadora. Por ejemplo, en un gestor de contraseñas y en una memoria USB guardada en un lugar seguro. No dejes la contraseña en la misma memoria que la llave.

Para comprobar el respaldo, compara la copia con el original. Si son iguales, el comando no muestra nada:

```sh
cmp ~/.tauri/control-av.key /ruta/del/respaldo/control-av.key
```

### Si algo sale mal

- **Se pierde la llave o la contraseña:** las apps ya instaladas no aceptarán más actualizaciones. Hay que generar otra llave, cambiar la pública, publicar una versión e instalarla a mano en la laptop. La configuración se conserva.
- **Alguien más obtiene la llave privada:** haz lo mismo cuanto antes y reemplaza los dos Secrets.

## Publicar una versión

1. Cambia `version` en `src-tauri/Cargo.toml`. Es el único lugar donde se escribe. Debe ser mayor que la anterior: `0.1.0` → `0.1.1`.
2. Actualiza `Cargo.lock` y corre las pruebas:

   ```sh
   npm run test:rust
   ```

3. Haz commit de los dos archivos y súbelos a `main`. Espera a que las pruebas pasen en la pestaña **Actions**.
4. Crea el tag con la misma versión y súbelo:

   ```sh
   git tag v0.1.1
   git push origin v0.1.1
   ```

GitHub repite las pruebas, compila en Windows, firma y prepara el release como borrador. Solo lo publica si `latest.json` está completo y la firma corresponde a la llave pública.

Si falla por un problema pasajero, usa **Re-run failed jobs**. Si hay que corregir algo en el código, borra el borrador si quedó uno y publica con un número de versión nuevo.

## Versión de pruebas

La app publicada funciona en modo simulado. El control del equipo real está detrás de la opción de compilación `real-equipment`, que solo se activa en otra app: **Control AV Pruebas**. La publicación se detiene si esa opción aparece en la versión normal.

| | Control AV | Control AV Pruebas |
|---|---|---|
| Cómo se genera | Con un tag `v*` | A mano, en **Actions** |
| Controla equipo real | No | Sí, lo que ya está programado |
| Teclas rápidas | No | Sí, en todo Windows mientras está abierta |
| Se actualiza sola | Pregunta al abrirse | No. Hay que instalar otra encima |
| Configuración | Carpeta `com.controlav.app` | Carpeta `com.controlav.app.trial` |

Se pueden tener las dos instaladas a la vez.

Para generarla:

1. Sube los cambios a `main`.
2. Espera a que **CI** termine **en verde** para ese commit, en la pestaña **Actions**. Trial app no corre las pruebas: si CI falló o no ha terminado, generaría una app con errores.
3. En GitHub: **Actions → Trial app → Run workflow**. La primera vez tarda más; las siguientes aprovechan lo ya compilado.
4. Al terminar, abre esa ejecución y descarga `control-av-pruebas` en **Artifacts**. Dura 7 días. El repositorio es público, así que cualquier persona con cuenta de GitHub también puede descargarla.

No la uses en una reunión hasta haberla probado en una reunión de prueba.

### Configurarla por primera vez

Empieza vacía. Si ya la configuraste en otra laptop, o en la otra versión, expórtala allí e impórtala aquí en **Configuración → Avanzada → Respaldo**. Después elige otra vez las pantallas, escribe la contraseña de OBS, que no va en el archivo, y guarda. Si no, en **Configuración**:

1. Elige las pantallas por su posición y escribe cuántas debe haber.
2. Elige el **programa del timer**. Sin su pantalla y su programa, la app no mueve ninguna ventana. Si el equipo no tiene timer, marca la casilla que lo dice; solo existe en esta versión.
3. Escribe los datos de OBS, guarda y vuelve a entrar para elegir las escenas.
4. Abre las ventanas de Zoom y de JW Library y, en la parte **Avanzada**, elígelas de la lista de ventanas abiertas. Si una parte del título cambia cada vez, bórrala. La ventana multimedia de JW Library debe estar en la pantalla de las teles y la principal en otra. La app le pone el título «JW Library - Teles», que se elige en todas las fuentes de OBS que la capturan. A la segunda ventana de Zoom le pone «Zoom Reunión - Teles», y la fuente del discursante debe buscar ese título.
5. Revisa las **teclas rápidas**. Mientras la app esté abierta, esas teclas dejan de funcionar en los demás programas. Deja vacías las que no quieras usar; «Poner discursante en las teles» y «Restaurar» empiezan vacías. Sin Ctrl ni Alt solo se aceptan F1 a F24. Evita Ctrl+Alt con números o letras: en un teclado en español equivale a AltGr, y dejarías de poder escribir símbolos como @.
6. Usa **Revisar sistema** para ver qué falta.
7. Cuando todo funcione, expórtala para tener un respaldo.

El panel **Probar ventanas**, abajo en la pantalla principal, pone encima, mueve y regresa una sola ventana. También dice qué ventana ve la app en las teles.

El panel **Probar Zoom** lee la lista de participantes y dice cuánto tardó. También prueba una sola acción con una persona: ver si está destacada, destacarla, añadirla o quitarle el destacado. Las acciones solo funcionan cuando el estado es «Todo normal».

En desarrollo, lo mismo se abre así:

```sh
npm run tauri dev -- --features real-equipment
```

En Linux, OBS es real y las ventanas siguen simuladas. En Windows también son reales las pantallas y las ventanas. Necesita OBS 30.2 o posterior, con el servidor WebSocket activado en **Herramientas → Ajustes del servidor WebSocket**.

El código de Windows se puede revisar desde Linux con `mingw-w64` y `rustup target add x86_64-pc-windows-gnu`:

```sh
cargo clippy --all-targets --target x86_64-pc-windows-gnu --features real-equipment --manifest-path src-tauri/Cargo.toml
```

Para revisar la conexión con un OBS abierto (cambia de escena y la regresa):

```sh
CONTROL_AV_OBS_PASSWORD=... cargo test --manifest-path src-tauri/Cargo.toml --features real-equipment real_obs -- --ignored
```

## Instalar por primera vez

1. En la laptop, abre la página de **Releases** y descarga el archivo que termina en `-setup.exe`.
2. Windows mostrará una advertencia de SmartScreen, porque la app no tiene un certificado de firma de código. Es lo esperado: **Más información → Ejecutar de todas formas**.

## Comprobar que las actualizaciones funcionan

Hazlo una vez, fuera de una reunión:

1. Publica una versión e instálala en la laptop.
2. Publica otra con un número mayor.
3. Cierra y abre la app. Debe aparecer el aviso de la versión nueva.
4. Pulsa **Instalar**. La app se cierra, se actualiza y se vuelve a abrir.
5. Cierra y abre otra vez: el registro de acciones debe decir que la app está al día, con la versión nueva.
6. Desconecta internet y abre la app: debe funcionar igual y anotar en el registro que no pudo buscar actualizaciones.

## Compilar sin la llave

`npm run tauri build` termina con error si no encuentra la llave privada. Para una compilación de prueba en tu computadora:

```sh
npm run tauri build -- --no-sign
```
