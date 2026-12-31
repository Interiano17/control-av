# Pruebas en la laptop propia (Windows 10)

Con esto quedan probadas en tu laptop las fases 3 y 4: ventanas, teclas rápidas, renombre de la segunda ventana de Zoom, teles con el proyector, lectura de Zoom y destacar desde la app. También se resuelven varios pendientes de la especificación. Lo que solo se puede ver en la congregación (4 pantallas, el timer, el extensor HDMI, muchos participantes y los nombres reales de las escenas) queda para la Fase 5.

Marca cada punto con ✅ si salió como dice o con ❌ si no, y anota lo que viste. Cuando algo falle, copia el mensaje exacto de la app y anota la hora: el archivo de registro (punto 12.6) guarda todo lo demás.

Tiempo aproximado: 2 a 3 horas, sin contar la prueba larga del punto 12.4.

---

## 0. Antes de empezar

### 0.1 La versión de pruebas
- [ ] Haz push de lo que esté pendiente en `main`.
- [ ] En GitHub, **Actions → CI**: espera a que ese commit termine en verde.
- [ ] **Actions → Trial app → Run workflow**. Al terminar, descarga `control-av-pruebas` en **Artifacts** e instálala. Si ya tenías una versión de pruebas, la nueva se instala encima.
- [ ] Al abrirla, arriba dice que es la versión de pruebas y que controla el equipo real.

### 0.2 Lo que necesitas
- La laptop con el **monitor externo conectado**. En esta guía, ese monitor hace de "teles". También puede ser al revés, con la pantalla de la laptop como "teles": lo importante es que ahí estén el proyector, la ventana multimedia de JW Library y la segunda ventana de Zoom, y que en Configuración elijas esa misma pantalla.
- **Dos participantes más con cámara**, por ejemplo el teléfono y otro dispositivo. Para la asignación de dos personas hacen falta los dos.
- OBS, JW Library y Zoom en su última versión, y Zoom en español.

### 0.3 OBS
- [ ] **Herramientas → Ajustes del servidor WebSocket**: activado, con su puerto y su contraseña.
- [ ] **Configuración → General → Proyectores:**
  - "Limitar un proyector de pantalla completa por pantalla": **encendida**.
  - "Proyectores siempre en primer plano": **encendida**.
  - "Ocultar el cursor sobre proyectores": **encendida**.
  - "Guardar los proyectores al salir": **apagada**.
- [ ] **Tres escenas:**
  - **Escena del proyector** (la que se ve en las teles), con tres capturas de ventana, método "Moderno (WGC)":
    - la ventana multimedia de JW Library, buscada por el título **"JW Library - Teles"** con la opción de que el título debe coincidir. Ese título aparece en la lista de OBS cuando la app ya se lo puso (punto 3);
    - la segunda ventana de Zoom, buscada por el título **"Zoom Reunión - Teles"** con la opción de que el título debe coincidir;
    - la ventana de Zoom de la asignación. Por ahora puede ser la misma segunda ventana; el punto 7.3 ayuda a decidir.
  - **Escena con la imagen** (la que va a Zoom al mostrar una imagen): captura la ventana multimedia de JW Library, **también por el título "JW Library - Teles"**. Con el título de antes, a Zoom iría la ventana principal.
  - **Escena de la cámara**: la webcam.
- [ ] La **cámara virtual de OBS** está iniciada.

### 0.4 Zoom
- [ ] Opción **"Usar monitores duales"** activada.
- [ ] Una reunión de prueba con la laptop como **anfitrión** y la cámara virtual de OBS como cámara.
- [ ] Entran el teléfono y el otro dispositivo, con la cámara encendida.
- [ ] El **panel de participantes separado** ("Separar"), en la **pantalla de la laptop**, lejos del borde con el monitor externo.
- [ ] La **segunda ventana de Zoom** en el monitor externo.

### 0.5 JW Library
- [ ] Una playlist con 2 o 3 imágenes.
- [ ] La **ventana multimedia** abierta en la pantalla que hace de teles, y la **principal en la otra**. Así sabe la app cuál es cuál.

---

## 1. Configuración de la app

Abre **Configuración**. Tiene dos partes, **Básica** y **Avanzada**. Las ventanas y los textos de Zoom están en **Avanzada**; lo demás de esta lista, en **Básica**:
- [ ] **Pantallas:** la laptop es la pantalla de la app, y el monitor externo es la de las teles. Escribe que debe haber **2** pantallas.
- [ ] **Timer:** marca **"Este equipo no tiene timer"**.
- [ ] **OBS:** escribe la dirección, el puerto y la contraseña, y guarda. Vuelve a entrar y elige las tres escenas y las tres fuentes de la escena del proyector: la de JW Library, la del discursante y la de la asignación.
- [ ] **OBS cerrado:** cierra OBS y entra otra vez en Configuración. Junto a las escenas dice en rojo por qué no se pudieron leer, y lo que ya habías elegido sigue ahí, también después de guardar. Vuelve a abrir OBS.
- [ ] **Ventana de Zoom que usa la fuente de las asignaciones:** elige la misma ventana que captura la fuente de la asignación en OBS.
- [ ] **Ventanas:** elige de la lista la ventana principal de Zoom, la segunda ventana, el panel de participantes y la ventana multimedia de JW Library.
  - En la multimedia de JW Library sirve cualquiera de sus dos ventanas, porque son iguales. El título que le pone la app es "JW Library - Teles".
  - En el panel no importa el número del título ("Participantes (3)"): la app lo quita al guardar.
- [ ] **Textos de Zoom:** déjalos como vienen. En "Cómo cerrar el menú sin elegir nada" debe decir **"Cerrar la ventana del menú"**.
- [ ] **Teclas rápidas:** deja F1 a F4 por ahora. "Poner discursante en las teles" y "Restaurar" empiezan sin tecla.
- [ ] Guarda, cierra la app y vuelve a abrirla: todo lo que elegiste sigue ahí.
- [ ] **Cambios sin guardar:** entra en Configuración, cambia la dirección de OBS y pulsa **Esc dos veces seguidas**. La primera vez pregunta si descartas los cambios; la segunda regresa al formulario, con el cambio todavía ahí. Pulsa **Cancelar** y luego **Descartar cambios**: al volver a entrar está lo que habías guardado. Sin cambiar nada, Esc y Cancelar cierran sin preguntar.
- [ ] **Un error en la parte que no se ve:** en **Avanzada**, borra "Máximo por paso", vuelve a **Básica** y pulsa **Guardar**. La app cambia sola a Avanzada y señala ese campo. Sal sin guardar.
- [ ] **Respaldo:** en **Avanzada**, pulsa **Exportar configuración**. La app dice dónde quedó el archivo, en la carpeta de descargas. Ábrelo con el Bloc de notas: `"password"` está vacío.
  - Cambia algo y guarda. Luego pulsa **Importar configuración** y elige ese archivo. El formulario muestra lo de antes, pero nada cambia hasta pulsar **Guardar**. La contraseña de OBS sigue siendo la que ya tenías.
  - Abre la ventana para elegir el archivo y ciérrala sin elegir nada: Configuración sigue abierta.
  - Intenta importar `assignments.json` u otro `.json` cualquiera: la app dice que no es una configuración y no cambia nada.
- [ ] **Archivos dañados.** Los datos de la app de pruebas están en `%APPDATA%\com.controlav.app.trial` (pega esa ruta en el Explorador). Con la app cerrada, guarda antes una copia de `config.json` y de `assignments.json` en otra carpeta.
  - **Valor no válido:** en `config.json`, cambia el número de `"stepSeconds"` por `0` y abre la app. El aviso dice que el archivo no se ha tocado. Guarda la configuración: el aviso se quita y **Lo que ha hecho la app** dice dónde quedó la copia. Comprueba que está ahí.
  - **Nombres dañados:** borra la mitad de `assignments.json` y abre la app. Dice "El archivo de nombres guardados está dañado", y la lista sale vacía. Guarda unos nombres: dice dónde quedó la copia.
  - Cierra la app y regresa los dos archivos.

---

## 2. Revisar sistema

Con OBS, Zoom (en la reunión) y JW Library abiertos, pulsa **Revisar sistema**. Si el proyector no está abierto, primero pulsa **Abrir proyector**.

- [ ] **Abrir proyector** lo abre en el **monitor externo**, no en la laptop. Así se comprueba que funciona con la pantalla interna al 125 %.
- [ ] Todo sale en verde:
  - Configuración, Pantallas, Timer ("Este equipo no tiene timer");
  - OBS, Escenas de OBS, Cámara virtual de OBS, Fuentes del proyector, Proyector de OBS ("Abierto en las teles");
  - Capturas de Zoom en OBS y Capturas de JW Library en OBS;
  - Ventana principal de Zoom, Segunda ventana de Zoom, Ventana multimedia de JW Library;
  - Reunión de Zoom, Panel de participantes ("Abierto, en la pantalla 1", con cuántos participantes lee), Nuestra cámara en Zoom;
  - **Menú de Zoom:** "Se abre y se cierra. Nuestra cámara no está destacada".
- [ ] Mientras revisa, en Zoom se abre y se cierra solo el menú de la fila de la laptop. **No se elige nada.**
- [ ] El ratón no se mueve.
- [ ] Los resultados aparecen **uno por uno**, y arriba dice qué está revisando. "Todo está listo" sale solo al final.
- [ ] **Cámara virtual apagada:** en OBS pulsa "Detener cámara virtual" y revisa otra vez. Sale en rojo y dice cómo encenderla. La app no la enciende. Vuelve a iniciarla.
- [ ] **Interrumpir la revisión:** con la ventana de la revisión abierta solo funcionan las teclas rápidas. Primero pulsa **Poner discursante en las teles**, luego **Revisar sistema** y, cuando diga "Menú de Zoom", pulsa **F1**. La imagen se muestra y **no queda abierto ningún menú** en Zoom. La ventana conserva lo que ya había revisado y dice que se detuvo porque empezó una acción. Repítelo cuando diga "Panel de participantes", y al final pulsa **Terminar discurso**.
- [ ] Mientras corre una acción, **Revisar sistema** y **Leer participantes** no se pueden pulsar.

Si algo sale en rojo, anota el texto exacto.

---

## 3. Renombre de la segunda ventana de Zoom

- [ ] Al abrir la app, la segunda ventana pasa a llamarse **"Zoom Reunión - Teles"** (se ve en la barra de tareas al pasar el ratón), y el registro lo anota.
- [ ] La **principal** conserva su título "Zoom Reunión".
- [ ] En OBS, la fuente de la segunda ventana muestra la segunda ventana, y la de la asignación muestra la que elegiste.
- [ ] **Con OBS ya abierto** (como en una reunión), cierra y vuelve a abrir la app. Cada captura de Zoom sigue mostrando su ventana. *Pendiente de la especificación.*
- [ ] **Cierra OBS y vuelve a abrirlo.** Cada captura toma su ventana correcta, no las dos la misma.
- [ ] **Desactiva y vuelve a activar "Usar monitores duales"** en Zoom, o sal de la reunión y vuelve a entrar. La app le vuelve a poner el título a la segunda ventana en unos 2 segundos, y lo anota.
- [ ] Al **cerrar la app**, la segunda ventana se queda con su título "Zoom Reunión - Teles".
- [ ] **El título durante un botón:** Zoom le quita el título a la segunda ventana varias veces en los segundos después de destacar o quitar un destacado. **Poner discursante**, **Quitar imagen** e **Iniciar asignación** se lo vuelven a poner antes de cambiar las teles. Se comprueba en los puntos 6 y 7.3.

**Ventana multimedia de JW Library:**
- [ ] Con la app abierta, la multimedia pasa a llamarse **"JW Library - Teles"** en unos 2 segundos, y el registro lo anota. La principal sigue llamándose "JW Library".
- [ ] **Cambia de imagen y pon un video.** El título se queda, y el registro no anota otro cambio.
- [ ] **Cierra la multimedia y vuelve a abrirla.** La app le vuelve a poner el título y lo anota. Mientras está cerrada, el indicador de JW Library se apaga.
- [ ] **Minimiza la principal.** El indicador sigue encendido y no aparece ningún aviso.
- [ ] **Mueve la principal a la pantalla de las teles.** Sale un aviso en rojo que pide moverla a otra pantalla, y la app no le cambia el título. Al regresarla, el aviso desaparece.
- [ ] **Cierra OBS y vuelve a abrirlo, con la principal visible y al frente.** La fuente de JW Library muestra la multimedia, en el proyector y en la escena con la imagen. Si OBS no toma ninguna, anota qué ventanas estaban minimizadas y guarda el registro de OBS.

---

## 4. Probar ventanas (Fase 3)

En el panel **Probar ventanas**, elige la ventana principal de Zoom en "Ventana que se prueba". La multimedia de JW Library solo se reconoce en la pantalla de las teles, así que con ella prueba únicamente **Poner encima**:
- [ ] **Poner encima:** queda encima de las demás sin tomar el foco.
- [ ] **Mover a las teles:** pasa al monitor externo.
- [ ] **Regresar a su lugar:** vuelve exactamente a donde estaba.
- [ ] "La app ve en las teles:" dice lo que hay de verdad en el monitor externo.
- [ ] Repite con el Bloc de notas.
- [ ] **Una ventana que no responde:** si tienes algún programa que se congele, la app dice que no responde y no hace nada después.

---

## 5. Probar Zoom (Fase 4, partes 3 y 4)

El estado debe estar en "Todo normal". Si no, pulsa **Restaurar**.

### 5.1 Leer
- [ ] **Leer participantes** lista a los tres con su cámara (encendida o apagada), marca a la laptop y dice cuánto tardó.
- [ ] El número coincide con el de "Participantes (N)" en Zoom. Saca al teléfono de la reunión, lee, vuelve a meterlo y lee otra vez: la app encuentra el panel aunque cambie el número de su título.
- [ ] Apaga la cámara del teléfono y vuelve a leer: el teléfono sale con la cámara apagada. Vuelve a encenderla.
- [ ] **Nadie sale "con dudas"**, y **solo** la laptop sale marcada como "(esta laptop)". Mueve la lista de Zoom arriba y abajo y lee otra vez: debe seguir siendo una sola. Si sale más de una, o ninguna, anótalo. Si alguien sale con dudas, copia el texto exacto de "Aviso". Si la app dice que **no reconoció a nadie**, copia ese mensaje completo: no lleva nombres.

### 5.2 Actuar
En "Persona que se prueba", elige el **teléfono**:
- [ ] **¿Está destacado?** → "No está destacado, según su menú." El menú se abre y se cierra solo.
  - Si dice que **Zoom no abrió el menú**, cambia en **Configuración → Avanzada → Textos y menús de Zoom** "Cómo abrir el menú de un participante" a **UI Automation**, repite y anota cuál de las dos funcionó.
- [ ] **Destacar** → Zoom destaca al teléfono, y la app dice "Está destacado, según su menú."
- [ ] **¿Está destacado?** → "Está destacado".
- [ ] Elige ahora **el otro dispositivo** → **Añadir destacado** → quedan **dos** destacados en Zoom.
  - *Pendiente de la especificación:* abre a mano el menú de uno de los dos destacados y anota qué opciones de destacado ofrece.
- [ ] **Quitar destacado** en el otro dispositivo, y luego en el teléfono → Zoom ya no destaca a nadie.
- [ ] Elige a **la laptop** → **Destacar** → **Quitar destacado**. Es lo que hace el caso 1.
- [ ] Con el teléfono destacado a mano en Zoom, elige a la laptop y pulsa **Destacar**: la laptop **reemplaza** al teléfono ("Reemplazar destacado").
- [ ] En ninguna acción se movió el ratón, se tocó otra opción del menú ni se sacó a nadie de la reunión.
- [ ] Si una acción dice que **no se comprobó a tiempo** aunque Zoom sí hizo el cambio, anótalo. Se arregla subiendo el "tiempo de comprobación" en **Configuración → Avanzada → Tiempos, en segundos** (hoy es 3).
- [ ] **Tiempos para una laptop lenta:** en **Configuración → Avanzada → Tiempos, en segundos** están "Para que Zoom responda cada vez que se lee" (10) y "Para que Zoom abra o cierre un menú" (6).
- [ ] **Con la laptop cargada** *(pendiente)*: abre varios programas pesados a la vez y repite **Destacar** y **Quitar destacado**. Anota si funciona, y el texto exacto si falla: debe decir cuántos segundos esperó y que Zoom o la computadora van lentos.
  - Después de un fallo así, espera un momento y repite la acción. Debe funcionar sin cerrar la app.
  - Si el menú de Zoom se abre después del mensaje, déjalo abierto y repite la acción: la app lo cierra antes de abrir otro.

### 5.3 Casos raros
- [ ] **Cámara apagada estando destacado** *(pendiente)*: destaca al teléfono, apaga su cámara y pulsa **¿Está destacado?**. Anota lo que dice la app y si Zoom lo sigue mostrando destacado.
- [ ] **Persona con la cámara apagada:** con la cámara del teléfono apagada, **Destacar** no lo intenta y dice que la cámara está apagada.
- [ ] **Panel tapado** *(pendiente)*: pon otra ventana encima del panel de participantes, sin minimizarlo, y pulsa **Leer participantes** y **¿Está destacado?**. Anota si funciona.
- [ ] **Panel minimizado:** la app dice que no encuentra el panel o que está minimizado, y no hace nada en Zoom.
- [ ] **Panel en las teles:** mueve el panel al monitor externo. La app no hace nada en Zoom y dice que hay que moverlo, y "Revisar sistema" lo muestra en rojo. Regrésalo.
- [ ] **Menú junto al borde** *(pendiente)*: pon el panel pegado al borde de la laptop que da al monitor externo y pulsa **¿Está destacado?**. Si el menú cae sobre las teles, la app lo cierra y pide mover el panel. Anota dónde se abrió el menú.
- [ ] **Menú ya abierto:** abre a mano el menú de alguien y pulsa **¿Está destacado?**. La app no hace nada y lo dice.
- [ ] **Nombres repetidos** (opcional): si puedes, pon a dos dispositivos el mismo nombre en Zoom. Esas dos personas salen "con dudas" y no aparecen en "Persona que se prueba".

---

## 6. Caso 1: discursante por Zoom con imágenes

Para la prueba, el teléfono hace de discursante: **ánclalo en la segunda pantalla** de Zoom, con la cámara encendida. En la playlist de JW Library debe estar elegida una imagen.

- [ ] **Poner discursante en las teles:** el proyector muestra la segunda ventana de Zoom con el discursante. El estado dice "Mostrando discursante".
- [ ] **Mostrar imagen:**
  - el proyector muestra JW Library;
  - OBS cambia a la escena con la imagen;
  - Zoom destaca a la laptop, y en el teléfono se ve la imagen en grande.
- [ ] **Quitar imagen:**
  - Zoom quita el destacado de la laptop;
  - OBS vuelve a la escena de la cámara;
  - el proyector muestra otra vez al discursante.
  - *Pendiente de la especificación:* ¿el discursante sigue viéndose bien, o habría que volver a destacarlo? ¿El anclado se mantuvo con la cámara encendida?
- [ ] Repite **Mostrar imagen → Quitar imagen** dos o tres veces seguidas: siempre sale igual.
- [ ] **El título de la segunda ventana** (arreglo del 2026-12-28; antes "Quitar imagen" falló 5 de 5 veces):
  - Haz **Mostrar imagen → Quitar imagen** unas **10 veces**: 5 esperando unos 15 segundos entre los dos botones y 5 pulsando **Quitar imagen** en cuanto se habilite. Anota cuántas fallan. Las 10 deben terminar en "Mostrando discursante".
  - Mira el proyector en cada una: debe mostrar la **segunda** ventana de Zoom, nunca la principal.
  - Si alguna falla con "todavía no se llama…", las teles deben seguir en JW Library. Anota la hora. Puede pasar si Zoom quita el título justo entre ponerlo y revisarlo; falta saber cada cuánto.
  - Al final, copia lo que salga en PowerShell. **Puede tener nombres:** revísalo antes de enviarlo.

    ```powershell
    Select-String -Path "$env:APPDATA\com.controlav.app.trial\logs\*.txt" -Pattern "se llamaba|Falló|Acción «|Paso «"
    ```
- [ ] **Terminar discurso:** el proyector muestra JW Library.
- [ ] Cada paso queda anotado en el registro, con su hora.
- [ ] *Opcional (pendiente):* compara con la otra forma, dejar OBS en la escena con la imagen y solo encender o apagar la cámara en Zoom. Anota cuál te parece más simple.

---

## 7. Caso 2: asignaciones por Zoom

### 7.1 Una persona
- [ ] En **Asignación por Zoom**, escribe el nombre del teléfono **sin acentos ni mayúsculas, con "Hno." delante**. Por ejemplo, si en Zoom se llama "Teléfono", escribe "hno. telefono". Pulsa **Preparar**.
- [ ] La app lo encuentra y lo marca en verde con la cámara encendida.
- [ ] Apaga la cámara del teléfono: **Iniciar asignación** se deshabilita. Vuelve a encenderla: se habilita.
- [ ] **Iniciar asignación:** Zoom destaca al teléfono y el proyector muestra la fuente de la asignación. El estado dice "Asignación en curso".
- [ ] **Terminar asignación:** el proyector muestra JW Library **primero**, y después Zoom quita el destacado.

### 7.2 Dos personas
- [ ] Escribe los dos nombres y pulsa **Preparar**. Los dos salen en verde.
- [ ] **Iniciar asignación:** Zoom destaca al primero y **añade** al segundo. Quedan dos destacados.
- [ ] **La pausa entre las dos personas:** en **Configuración → Avanzada → Pausas en Zoom, en milisegundos**, "Antes de añadir a la segunda persona" debe decir **4000**. Si la app ya tenía su configuración guardada, sigue en 1000: cámbialo a mano y guarda.
- [ ] **Repítelo unas 10 veces en cada orden** (*pendiente*): primero una persona y luego la otra, y después al revés. Anota cuántas veces falla. Si falla alguna, sube las **Pausas en Zoom** en Configuración → Avanzada y repite. Si nunca falla, puedes bajarlas poco a poco.
- [ ] **Terminar asignación:** primero cambian las teles y después quita los dos. Anota cuántos segundos tarda.
- [ ] Escribe los nombres y pulsa **Guardar para esta semana**. Aparecen en **Guardadas esta semana**, y siguen ahí al cerrar y abrir la app.
- [ ] **Coincidencias dudosas:** si cambias en Zoom el nombre del otro dispositivo para que se parezca al del teléfono, la app pregunta en lugar de elegir sola.
- [ ] Con **"(iPhone)"** u otro sufijo en el nombre de Zoom, la app lo encuentra igual.
- [ ] **La persona elegida se va:** con dos nombres parecidos, elige a una y sácala de la reunión. La app dice que "ya no aparece en la reunión" y ofrece a la otra con un botón, pero **no la pone sola**. Cuando la primera vuelve a entrar, se marca sola otra vez.
- [ ] **No se puede leer Zoom al preparar:** con las personas en verde, minimiza el panel de participantes. Sale "No se pudo revisar la lista de Zoom" con la razón, y las personas se quedan como estaban. Unos segundos después, **Iniciar asignación** se deshabilita. Al regresar el panel, el aviso se quita y el botón se habilita.
- [ ] Deja la asignación preparada unos 2 minutos. Anota si Zoom se siente más lento y cuánto tarda la app en notar que alguien encendió la cámara.

### 7.3 Qué ventana captura la asignación *(pendiente)*
- [ ] Con dos destacados y **nadie anclado**, mira qué muestra la **segunda ventana** de Zoom: ¿a los dos? Mira también la principal. Anota cuál conviene para la fuente de la asignación.
- [ ] **Si eliges la segunda ventana** para la asignación, repite **Iniciar asignación → Terminar asignación** unas 5 veces. Siempre debe empezar y mostrar la segunda ventana, aunque Zoom le quite el título al destacar.
- [ ] **Si eliges la principal**, con su propia fuente: cierra y abre OBS, y haz **Iniciar asignación** con la segunda ventana también abierta. El proyector debe mostrar la **principal**, nunca la segunda. Repítelo unas 5 veces, reabriendo OBS cada vez: OBS solo busca la ventana la primera vez que la muestra. Si falla con "No se pudo poner el título", anota la hora.

---

## 8. Terminar con Zoom y cerrar la app

- [ ] Con algo en curso (por ejemplo, una imagen mostrada), pulsa **Terminar con Zoom**:
  - el proyector muestra JW Library;
  - quita los destacados que puso la app;
  - OBS vuelve a la escena de la cámara;
  - el proyector **se cierra**;
  - la **ventana multimedia de JW Library queda encima** en el monitor externo, no la segunda ventana de Zoom.
- [ ] La **ventana principal de OBS no se cerró**.
- [ ] Después de terminar se puede volver a empezar: **Poner discursante** o **Preparar** vuelven a abrir el proyector.
- [ ] En "Zoom terminado", abre el proyector desde **Revisar sistema** y pulsa **Terminar con Zoom**: lo cierra otra vez.
- [ ] **Cerrar la app con el proyector abierto:** pregunta "¿Cerrar el proyector y dejar JW Library en las teles?".
  - "Sí, cerrar el proyector" hace lo mismo que Terminar con Zoom y luego se cierra.
  - "No, dejarlo abierto" se cierra y deja el proyector.
- [ ] **Cerrar a media acción:** pulsa **Iniciar asignación** y enseguida cierra la app con la X. Dice "La app se cerrará al terminar esta acción", ningún otro botón empieza, y al terminar pregunta por el proyector.
  - Repítelo con **Terminar con Zoom**: al terminar se cierra sola, sin preguntar, y en Zoom no queda ningún menú abierto.
  - Provoca un fallo (por ejemplo, cierra OBS a media acción): la app **no se cierra** y muestra qué faltó. Si la cierras otra vez, se cierra o pregunta.
- [ ] **La app se cierra con algo en curso:** con una asignación de dos en las teles, ciérrala desde el **Administrador de tareas** (Finalizar tarea) y vuelve a abrirla:
  - dice en rojo "La app se cerró durante una asignación con…", con los dos nombres y la hora;
  - no cambia nada en las teles ni en Zoom hasta que pulses un botón;
  - **Restaurar** quita **los dos destacados** y deja JW Library en las teles.
- [ ] Repite lo anterior con **Terminar con Zoom**, y otra vez con **Ya está todo normal** (este no cambia nada; quita los destacados a mano).
- [ ] Ciérrala igual **a media acción**, justo después de pulsar **Iniciar asignación**. Al abrirla también avisa, y Restaurar deja todo normal.
- [ ] **Abrir la app dos veces:** con la app minimizada, ábrela otra vez. No aparece una segunda ventana: se muestra la que ya estaba.
- [ ] **JW Library "siempre encima"** *(pendiente)*: mientras el proyector está abierto, ¿la ventana multimedia de JW Library se ve alguna vez por encima de él? Debe quedar tapada.
- [ ] **Proyector fuera de las teles:** abre a mano en OBS un proyector a pantalla completa en la laptop. "Revisar sistema" avisa ("Hay un proyector de OBS en … Ciérralo con Esc"), y la app no lo cierra. Ciérralo tú.

---

## 9. Errores, "Intentar este paso otra vez", Restaurar y "Ya lo terminé a mano"

- [ ] **OBS cerrado a media sesión:** cierra OBS y pulsa **Poner discursante en las teles**. La app se detiene, dice qué paso falló y muestra lo que falta. El indicador de OBS sale en rojo. Vuelve a abrir OBS: se reconecta solo.
- [ ] **Por qué está en rojo un indicador:** con OBS cerrado, pulsa el indicador de OBS. La razón sale debajo. Prueba también con el teclado (Tab y la barra espaciadora). Haz lo mismo con Zoom cerrado, y con la ventana multimedia de JW Library cerrada. Los indicadores en verde no se pueden pulsar.
- [ ] **Intentar otra vez:** en ese mismo fallo, con OBS abierto otra vez y su indicador en verde, pulsa **Intentar este paso otra vez**. La app repite el paso, sigue con los que faltan y termina en "Mostrando discursante".
  - Púlsalo también **antes** de abrir OBS: vuelve a fallar en el mismo paso y el botón sigue ahí.
  - Con una asignación de dos: si falla al destacar a la segunda persona *(pendiente)*, pulsa el botón. La primera sigue destacada, se añade la segunda y las teles cambian. Anota si a la segunda vez funciona.
  - Haz a mano el paso que falló y pulsa el botón: no cambia nada en ese paso y sigue con los demás.
- [ ] **Terminar a mano:** provoca un fallo, haz a mano lo que la app dice que falta y pulsa **Ya lo terminé a mano**. La app sigue en el estado al que iba.
- [ ] **Restaurar:** desde un fallo, o en medio de un caso, deja JW Library en las teles, quita los destacados y pone OBS en la escena de la cámara.
- [ ] **Falta la ventana que se va a mostrar:** la app no cambia nada en las teles, en OBS ni en Zoom, y dice en rojo qué hacer. Al abrir la ventana, espera unos segundos y pulsa otra vez: funciona.
  - **Poner discursante en las teles**, con la segunda ventana de Zoom cerrada (por ejemplo, apagando "Usar monitores duales"), y luego minimizada.
  - **Mostrar imagen**, con la ventana multimedia de JW Library cerrada, y luego minimizada.
  - **Iniciar asignación**, con la ventana que usa la asignación minimizada.
  - Anota si se nota una espera entre pulsar el botón y el cambio.
- [ ] **Volver a JW Library sin su ventana:** con el discursante en las teles, cierra la ventana multimedia de JW Library y pulsa **Terminar discurso**. Termina bien y avisa en rojo "Las teles pueden verse vacías". Anota qué se ve en las teles: ¿nada, o la última imagen congelada? Abre la ventana: el aviso se quita solo en unos segundos.
- [ ] **El proyector se cierra a la mitad:** con el discursante en las teles, cierra el proyector con Esc. En unos 4 segundos sale en rojo "El proyector de OBS se cerró", y arriba ya no dice qué hay en las teles. Pulsa **Abrir proyector** en ese aviso: vuelve el discursante y el aviso se quita.
  - Repítelo con una imagen y con una asignación.
  - Cierra **OBS completo** y vuelve a abrirlo. Primero pide abrir OBS, y al reconectarse ofrece el botón.
- [ ] **Algo más cambia en las teles:** en cada caso sale un aviso en rojo que dice qué hacer, la app no toca nada, y al arreglarlo a mano el aviso se quita solo.
  - En OBS, oculta la fuente que se ve en la escena del proyector.
  - Minimiza la ventana que se está mostrando.
  - Con una imagen mostrada, elige otra escena en OBS: "Los de Zoom ya no ven la imagen".
- [ ] **Sin avisos falsos** *(pendiente)*: deja cada caso (discursante, imagen y asignación) unos 5 minutos sin tocar nada. No debe salir ningún aviso. Si sale, anota el texto y si se quitó solo.
- [ ] **Durante la asignación:** con una asignación de dos en las teles, apaga la cámara del teléfono. En unos 15 segundos dice "Apagó la cámara". Enciéndela y saca al teléfono de la reunión: dice "Ya no aparece en Zoom con ese nombre". La asignación sigue, y **Terminar asignación** funciona.
  - Cierra el panel de participantes: dice que no se pudo comprobar y por qué, y deja lo último que se supo.
- [ ] **Alguien destacado cambia de nombre:** con una asignación en las teles, cambia en Zoom el nombre del teléfono y pulsa **Terminar asignación**. El botón termina bien y queda el aviso "… ya no aparece en Zoom con ese nombre. Revisa que no siga destacado". Quita el destacado a mano y pulsa **Listo, ya lo hice**.
  - Repítelo sacando al teléfono de la reunión: sale el mismo aviso, y en Zoom ya no hay nada que quitar.
  - Repítelo cerrando la app con "Sí, cerrar el proyector": no se cierra todavía, para que se lea el aviso.
- [ ] **Persona que se fue:** prepara una asignación y saca al teléfono de la reunión antes de iniciarla. La app no destaca a nadie más y lo dice.
- [ ] **Texto equivocado de Zoom (seguridad):** en **Configuración → Avanzada → Textos y menús de Zoom**, cambia "Quitar destacado" por **"Quitar"** y guarda. Destaca al teléfono y luego pulsa **Quitar destacado** en Probar Zoom. La app **se detiene** y dice que «Quitar» es parte de «Quitar destacado». **El teléfono no sale de la reunión.** Después vuelve a escribir "Quitar destacado".

---

## 10. Teclas rápidas (Fase 3)

- [ ] Con la app **sin el foco** (con Zoom, JW Library u OBS al frente):
  - **F1** muestra la imagen;
  - **F2** la quita;
  - **F3** inicia la asignación;
  - **F4** la termina.
- [ ] **La tecla está escrita en su botón:** «Mostrar imagen (F1)», «Quitar imagen (F2)», «Iniciar asignación (F3)» y «Terminar asignación (F4)».
- [ ] **Poner discursante y Restaurar:** escribe una tecla para cada una en Configuración, por ejemplo F6 y Ctrl+F7, y guarda. Aparecen en sus botones y funcionan con otro programa al frente.
- [ ] Siguen las reglas de los botones: si el botón estaría deshabilitado, la tecla no hace nada.
- [ ] **Mantener presionada** la tecla no repite la acción.
- [ ] **Tecla ocupada:** si otro programa ya usa una tecla, la app dice que "seguramente la usa otro programa", y el botón ya no muestra esa tecla.
- [ ] **Teclas repetidas o no válidas:** escribe la misma tecla dos veces, o una letra sola, y la app la rechaza.
- [ ] Dejar una tecla vacía la quita.
- [ ] Cambia una tecla por otra y guarda: la anterior deja de hacer algo y no sale ningún aviso.
- [ ] Al cerrar la app, todas esas teclas vuelven a funcionar en los demás programas.
- [ ] *Para la congregación:* anota si alguna de esas teclas te hace falta en Zoom, JW Library u OBS.

---

## 11. Compartir pantalla *(pendientes)*

- [ ] **La laptop comparte pantalla en Zoom.** Mientras comparte:
  - Con el discursante en las teles, al empezar y al terminar de compartir, ¿sale algún aviso sobre las teles? ¿Era cierto?
  - ¿la segunda ventana sigue con su título? ¿La app muestra algún aviso en rojo?
  - Al dejar de compartir, ¿todo vuelve a verse en verde en "Revisar sistema"?
- [ ] **El teléfono comparte pantalla.** ¿Qué pasa con la segunda ventana de Zoom y con lo que se ve en el proyector?

---

## 12. Pruebas largas y finales

- [ ] **12.1** Con la app abierta, cambia la vista de Zoom (galería y orador) y que alguien entre y salga. La segunda ventana conserva su título, o lo recupera en unos 2 segundos. Anota si lo pierde.
- [ ] **12.2** Apaga y vuelve a conectar el monitor externo. La app dice que falta la pantalla de las teles y no hace nada en otra pantalla. Al reconectarlo, la vuelve a encontrar.
- [ ] **12.3** Reinicia la laptop y abre todo de nuevo. La configuración sigue completa y "Revisar sistema" sale en verde.
- [ ] **12.4** *(pendiente)* **Prueba larga:** deja la reunión y la app abiertas **30 minutos**, lo máximo que se usa en una reunión: unos 10 en "Todo normal", 10 con una asignación preparada y 10 con ella en las teles. Al final, la segunda ventana sigue con su título. En **Lo que ha hecho la app**, anota cuántas veces tuvo que volver a ponérselo: es una sola línea por ventana, con "(N veces)".
- [ ] **12.5** Al final, el caso 1 y el caso 2 completos una vez más, seguidos, sin Restaurar entre ellos.
- [ ] **12.6 El archivo de registro.** Abre `%APPDATA%\com.controlav.app.trial\logs`: hay un archivo de texto por día. Tiene todo lo que salió en **Lo que ha hecho la app**, cada renombre por separado y cuánto tardó cada paso.
- [ ] **12.7 Copiar informe.** Después de una asignación, pulsa **Copiar informe**, junto a **Lo que ha hecho la app**:
  - Lee el texto completo. Los participantes salen como "Persona 1", "Persona 2"…, y no aparece la contraseña de OBS. Anota cualquier nombre que se haya quedado.
  - Pulsa **Copiar** y pégalo en el Bloc de notas: está completo, con sus acentos. Si dice que no se pudo copiar, el texto debe quedar seleccionado y Ctrl+C debe funcionar.
- [ ] **12.8 Tiempos.** El punto R4 del análisis está descartado, salvo que esto muestre un problema. El R5 ya está programado en su mayor parte, y aquí se ve si basta. Hazlo después de la prueba larga, con la app cerrada. En PowerShell:

  ```powershell
  Select-String -Path "$env:APPDATA\com.controlav.app.trial\logs\*.txt" -Pattern "Resumen de"
  ```

  Sale una línea cada 10 minutos y otra al cerrar la app. Copia todas:
  - **Revisiones automáticas** (R4): el promedio y el máximo de lo que tarda cada una. Se hacen cada 2 segundos. Si el promedio pasa de 0.5 s, se reconsidera.
  - **Lecturas del panel de Zoom:** solo hay cuando se prepara una asignación o está en las teles.
  - **Lecturas que agotaron su tiempo** (R5): cuántas veces Zoom no contestó a tiempo. Si sale mayor que 0 varias veces, se revisa si hay que subir el límite de cada lectura o terminar lo que falta de R5.

  Para ver lo que tardó cada botón y cada paso, busca `"Acción «|Paso «"` en lugar de `"Resumen de"`.

---

## 13. En una reunión grande

La lista de participantes no debe caber en el panel. Zoom no deja hacerlo tan bajo como para esconder a alguien con solo 3 participantes, así que esto se prueba en una reunión con más gente. Mientras la app recorre la lista, no la muevas a mano.

- [ ] Primero solo **Leer participantes**: ¿lee a todos los que dice "Participantes (N)"? Anota los segundos y si aparece el aviso de que puede faltar alguien.
- [ ] Luego **¿Está destacado?** con alguien que esté al final de la lista. Anota cuánto tarda.
- [ ] Cuando eso funcione, y en un momento que no afecte la reunión, una **asignación** completa.
  - Al **Preparar** dice "Buscando en la lista de Zoom…" y encuentra a las personas.
  - Prueba también con alguien que esté **al final** de la lista. Si dice "No está en la reunión con ese nombre", espera 30 segundos por si cambia y busca en el registro del día la línea "Lista de Zoom recorrida": dice el número del título, cuántas personas vio la app y si la lista quedó completa.
  - Si alguien apaga o enciende su cámara, la app lo nota en unos segundos, moviendo la lista si hace falta.
  - Con la asignación en las teles, la app mueve la lista cada 10 segundos. Anota si le estorba a quien usa el panel.

---

## 14. Qué me mandas

- Los ✅ y ❌ de cada sección, con lo que viste en los ❌.
- El texto exacto de cualquier mensaje rojo de la app.
- El texto de **Copiar informe** (punto 12.7), sobre todo si algo falló. Léelo antes de enviarlo.
- Los archivos de la carpeta `logs` (punto 12.6). Tienen los nombres de los participantes, así que envíalos solo a quien da mantenimiento a la app.
- Lo que anotaste en los puntos marcados como *pendiente*.
- Si algo fue confuso o lento para un voluntario, aunque haya funcionado.

Con eso cierro la Fase 4 y actualizo los pendientes. Lo que no se pudo ver aquí queda para la Fase 5, en la laptop de la congregación.
