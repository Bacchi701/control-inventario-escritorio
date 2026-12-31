# Sincronización, versión 1

Cómo intercambian operaciones las dos apps por medio del servidor. Lo que significa cada operación está en `FORMATO.md`; aquí solo está cómo viaja. Casos de prueba: `casos/sincronizacion.json`.

## 1. Piezas

| Nombre | Qué es | Quién lo conoce |
|---|---|---|
| espacio | UUID v4 del taller | equipos y servidor |
| clave | 32 bytes al azar, cifra el contenido | solo los equipos y la hoja de recuperación |
| credencial | UUID v4 del acceso de un equipo, distinto del `equipo` de los relojes | ese equipo y el servidor |
| secreto | 32 bytes al azar por credencial | ese equipo; el servidor guarda su huella |
| invitación | 32 bytes al azar, sirve una vez y dura 10 minutos | quien lee el QR; el servidor guarda su huella |
| código de recuperación | 32 bytes al azar | solo la hoja impresa; el servidor guarda su huella |
| código de instalación | texto que permite crear un espacio | quien instala; el servidor guarda su huella |
| generación | entero desde 1; sube cuando un equipo reemplaza los datos de todos | equipos y servidor |

- **base64url:** sin relleno (`=`). Los 32 bytes son siempre 43 caracteres.
- **Huella:** SHA-256 en hexadecimal minúsculo del **texto** del secreto (sus 43 caracteres en base64url, o el código de instalación tal cual), en UTF-8.
- Todo lo aleatorio sale del generador criptográfico del sistema.

## 2. Cifrado

AES-256-GCM con la clave del espacio, nonce de 12 bytes al azar por cifrado y etiqueta de 16 bytes.

`cifrado = base64url(nonce ‖ texto cifrado ‖ etiqueta)`

| Qué | Texto claro (UTF-8) | Datos autenticados (UTF-8) |
|---|---|---|
| operación | el JSON de la operación, tal como está guardado | `taller\|1\|op\|<espacio>\|<op_id>` |
| nombre de un equipo | el nombre, de 1 a 60 caracteres | `taller\|1\|equipo\|<espacio>\|<credencial>` |

(En los datos autenticados van barras `|` simples.) Al descifrar, el `op_id` de dentro debe ser igual al de fuera. Una operación que no se puede descifrar se salta y se cuenta; la app lo avisa y no se detiene.

## 3. Códigos que se leen con la cámara o se pegan

`taller:1:` seguido del base64url de un JSON en UTF-8 con las claves en este orden y sin espacios:

- **Vincular:** `{"t":"v","u":"<dirección>","e":"<espacio>","k":"<clave>","i":"<invitación>"}`
- **Recuperar:** `{"t":"r","u":"<dirección>","e":"<espacio>","k":"<clave>","r":"<código de recuperación>"}`
- **Activar** (para crear el espacio, una sola vez): `{"t":"a","u":"<dirección>","c":"<código de instalación>"}`

La dirección empieza con `https://` y no termina en `/`. Se acepta `http://` solo hacia `127.0.0.1` o `localhost`, y solo en compilaciones de prueba. Al leer se quitan los espacios y saltos de línea; cualquier otra cosa que no calce exactamente se rechaza.

## 4. Rutas

JSON en UTF-8. Las rutas con llave (🔑) llevan `Authorization: Bearer <credencial>.<secreto>`. `EQUIPO` es `{"id":"<credencial>","huella":"<huella del secreto>","nombre":"<cifrado>"}`: el equipo crea su propio secreto y nunca lo envía al registrarse.

| Ruta | Cuerpo | Respuesta |
|---|---|---|
| `POST /v1/espacios` | `{"codigo","espacio","recuperacion","equipo":EQUIPO}`; `recuperacion` es una huella | 201 `{"generacion":1,"hora"}` |
| 🔑 `POST /v1/invitaciones` | `{"huella"}`; reemplaza la invitación anterior del espacio | 201 `{"vence"}` |
| `POST /v1/equipos` | `{"espacio","invitacion","equipo":EQUIPO}` | 201 `{"generacion","hora"}` |
| `POST /v1/recuperar` | `{"espacio","codigo","equipo":EQUIPO}` | 201 `{"generacion","hora"}` |
| 🔑 `GET /v1/equipos` | | 200 `{"equipos":[{"id","nombre","creado","visto"}]}`, sin los revocados |
| 🔑 `DELETE /v1/equipos/<credencial>` | | 204; se puede revocar a sí mismo |
| 🔑 `POST /v1/operaciones` | `{"generacion","operaciones":[{"id":"<op_id>","c":"<cifrado>"}]}` | 200 `{"generacion","hora"}` |
| 🔑 `GET /v1/operaciones?generacion=G&desde=N` | | 200 `{"generacion","hora","operaciones":[{"id","c"}],"hasta","mas"}` |
| 🔑 `POST /v1/generaciones` | `{"generacion":G}`, la vigente que el equipo conoce | 201 `{"generacion":G+1}`: queda **en preparación**, abierta por esta credencial |
| 🔑 `POST /v1/generaciones/<G+1>/confirmar` | `{}` | 200 `{"generacion":G+1,"hora","posteriores"}`: pasa a ser la vigente |

- `hora`, `vence`, `creado` y `visto`: milisegundos desde 1970 en UTC. `visto` puede tener hasta una hora de atraso.
- **Errores:** `{"error":"<código>"}` con 400 `pedido_invalido`, 401 `sin_acceso`, 404 `no_existe`, 409 `generacion` (agrega `"generacion"` con la vigente), 409 `reemplazo`, 409 `ya_existe`, 413 `muy_grande`, 429 `espera`, 500 `interno`. Código, invitación o credencial equivocados, vencidos, usados o revocados dan el mismo 401.
- **Repetir es seguro:** enviar otra vez una operación con el mismo `id` no hace nada, y repetir el registro con la misma credencial y huella da la misma respuesta (201), aunque la invitación ya se haya usado con ella.
- **Generación en preparación:** hay una por espacio como máximo. Solo quien la abrió puede enviar a ella; nadie puede recibirla. Los demás siguen en la vigente, sin error. Abrirla otra vez con la misma credencial devuelve lo mismo y conserva lo ya enviado; abrirla con otra credencial **descarta** la anterior y lo que tenía. `GET /v1/operaciones` de quien la abrió también la descarta, aunque responda 409. Enviar o confirmar una que ya no es de quien pregunta da 409 `reemplazo`. También si otro equipo ya confirmó la suya con ese mismo número: quien perdió la preparación recibe 409 `reemplazo` al enviar a ella hasta que vuelve a pedir `GET /v1/operaciones`. Confirmar otra vez con la misma credencial una que ella confirmó y sigue vigente da la misma respuesta. `posteriores` es cuántas operaciones llegaron a la vigente anterior desde que se abrió la preparación.
- **Topes:** 200 operaciones y 1.000.000 de bytes por envío; 65.536 caracteres por `c`; 1.000 para `nombre`. Una entrega trae solo la generación vigente, hasta 200 operaciones y hasta 1.000.000 de caracteres de `c`, siempre al menos una si hay. `mas` dice si queda más; `hasta` es el `desde` siguiente. `desde` empieza en 0.
- **Formas exactas:** `espacio` y `credencial` son UUID v4, `op_id` es UUID v7, todos en minúsculas; `c` y `nombre` solo tienen caracteres de base64url; el cuerpo trae exactamente las claves de la tabla (confirmar envía `{}`). Lo demás es 400. Pasarse de cualquier tope de tamaño es 413. Si el servidor ya no admite más espacios, crear uno da 409 `ya_existe`.
- El servidor entrega **todas** las operaciones de la generación, también las que envió quien pregunta.

## 5. Qué guarda cada equipo

**Fuera de la base**, protegido por el sistema (Android Keystore, DPAPI) y nunca en un respaldo: dirección, espacio, clave, credencial y secreto. Se guardan marcados como *pendientes* **antes** de crear el espacio, vincular o recuperar, junto con la huella ya calculada y, al crear, el código de recuperación. Tras un corte se repite la misma petición con lo mismo. Al recibir el 201 dejan de ser pendientes; el código de recuperación se borra cuando ella confirma que guardó la hoja.

**Dentro de la base**, en la tabla `sincronizacion`, de una sola fila: `espacio`, `generacion`, `desde` y `reemplazo` (nulo, o la generación que este equipo está preparando). Va en los respaldos, así una copia trae el punto en que estaba. Además cada operación tiene `enviada`: las propias nacen en 0 y las recibidas en 1.

**Al empezar a sincronizar** se compara el `espacio` de la base con el del equipo:

- Es el mismo: se sigue desde su punto. Si la copia restaurada es de una generación anterior, llega un 409 y se vacía sola.
- Es otro o no hay: se decide como al vincular (sección 7).

## 6. Sincronizar

Una sola sincronización a la vez por equipo:

1. **Recibir:** pedir desde `desde` hasta que `mas` sea falso. Cada entrega se aplica según `FORMATO.md` §6 y se guarda su `desde` **en la misma transacción**.
2. **Enviar:** las operaciones con `enviada = 0`, en orden de reloj, en grupos dentro de los topes. Con la respuesta 200 se marcan enviadas las de ese grupo.
3. Si al enviar aparecieron operaciones ajenas, llegarán en la próxima.

Ninguna operación propia puede atascar la cola: el JSON de una operación se limita al escribirla (`FORMATO.md` §5), y eso cabe en el tope de `c`.

- **Hora:** si la hora local difiere de `hora` en más de 24 horas, no se envía nada y la app pide revisar la fecha y hora del equipo. Con la hora mal tampoco se entra a un taller (no se guarda el punto de `sincronizacion`), no se invita a otro equipo antes de haber enviado lo propio y no se sigue un reemplazo: se abandona, como en la sección 7. Si no, se terminarían sumando dos conjuntos sin preguntar, o se confirmaría después lo ya subido con relojes adelantados.
- **401:** el equipo fue revocado o el espacio no existe. Se deja de sincronizar y se avisa; los datos locales quedan.
- **409 `generacion`:** otro equipo reemplazó los datos (sección 7).
- **409 `reemplazo`:** otro equipo empezó su propio reemplazo; este abandona el suyo (sección 7).
- **Sin red, 429 o 5xx:** se reintenta con esperas de 30 s, 1, 2, 5 y 15 min, y luego cada 15. Abrir la app o pulsar "Sincronizar ahora" no espera.

**Cuándo:** al abrir, 3 segundos después del último cambio y al volver la conexión. Con la ventana activa, Windows consulta cada 60 segundos; Android, con la app a la vista, también. Android usa WorkManager solo para enviar lo pendiente si la app se cierra.

## 7. Con qué datos se queda cada equipo

**Vincular o recuperar.** Si el equipo no tiene operaciones, solo recibe. Si las tiene, pide `GET /v1/operaciones` con `desde=0`:

- El espacio está vacío: envía las suyas.
- Ambos tienen datos: ella elige. **Los del taller** (recomendado): el equipo guarda una copia local, vacía sus datos y recibe. **Los de este equipo**: reemplaza los de todos.

**Reemplazar los de todos.** La app lo confirma diciendo que cambian los datos de todos los equipos. Si hay operaciones con reloj a más de 24 horas en el futuro, antes las cuenta y ofrece reparar la hora (sección 8), porque no se pueden enviar.

1. Guardar una copia local, pedir una vez `GET /v1/operaciones` para saber la generación vigente (G) y descartar una preparación propia que hubiera quedado de otro intento, y anotar `reemplazo = G+1`. Sin red no se empieza, y si los datos vienen de una copia tampoco se importa.
2. `POST /v1/generaciones` con G.
3. Enviar a G+1 **todas** las operaciones, también las que tenían `enviada = 1` y las que se anoten entretanto. No se recibe nada (`GET /v1/operaciones` equivale a abandonar el reemplazo) ni se cambia `enviada` todavía.
4. Confirmar.
5. En una transacción: `generacion = G+1`, `desde = 0`, `reemplazo` nulo, `enviada = 1` en las que se enviaron y 0 en el resto. Seguir sincronizando.

Un reemplazo también se abandona si la hora está mal: se borra la fila y ella elige de nuevo cuando la corrija.

Si la app se corta, al volver y ver `reemplazo` retoma desde el paso 2; enviar otra vez no duplica. Un 409 `generacion` o `reemplazo` en cualquier paso significa que otro equipo se adelantó: se borra la fila de `sincronizacion`, se avisa y se decide como al vincular. Una excepción: si el paso 2 responde 409 `generacion` con G+1, primero se intenta confirmar G+1; si responde 200, el corte fue entre los pasos 4 y 5 y se sigue en el 5.

Si `posteriores` es mayor que 0, la app avisa que otro equipo anotó cosas mientras tanto y que quedaron en la copia de ese equipo.

**Al recibir 409 `generacion`** con una mayor que la propia: guardar una copia local de lo que hay; en una transacción, vaciar los datos y guardar la generación nueva con `desde = 0`; sincronizar, y avisar (el aviso se guarda apenas cambia la base, no al terminar, para que un corte no lo pierda) que otro equipo reemplazó los datos, que la copia quedó guardada y cuántas anotaciones propias no se habían enviado.

**Con una menor que la propia:** la base del servidor volvió a un punto anterior. No se vacía nada; se decide como al vincular, con las mismas dos opciones, y la app dice que el servidor volvió atrás.

**Vaciar** borra las filas de todas las tablas de datos, las operaciones y las versiones por campo. Conserva el equipo, su reloj y la fila de `sincronizacion`.

**Importar o restaurar una copia con la sincronización activa.** La app pregunta: **"Solo reparar este equipo"** (se sigue desde el punto que trae la copia y todo vuelve a lo último del taller) o **"Volver todos los equipos a esta copia"** (reemplazar los de todos). En los dos casos el equipo toma un UUID nuevo, como dice `FORMATO.md` §3. Una copia nunca retoma sola un reemplazo viejo: si la fila de `sincronizacion` que trae tiene `reemplazo`, se borra la fila entera.

**Un reemplazo a medias nunca se convierte en una sincronización normal.** Siempre que se quite `reemplazo` sin haber confirmado (al dejar de sincronizar, vincular otra vez, restaurar o por un 409) se borra la fila entera, para que al volver ella elija. Si solo se pusiera en nulo, los dos conjuntos de datos se mezclarían sin preguntar.

**Dejar de sincronizar:** `DELETE` de la propia credencial y borrar lo que está fuera de la base. Los datos y la fila de `sincronizacion` quedan, así que volver a vincularse al mismo taller sigue desde ahí (salvo que hubiera un reemplazo a medias). Si no hay red, se borra igual y se avisa que conviene revocarlo desde el otro equipo.

## 8. Hora adelantada

Las operaciones con reloj a más de 24 horas en el futuro no se envían. Si el equipo está `adelantado` (`FORMATO.md` §3) y la hora local ya es correcta, la app ofrece reparar, en una transacción:

1. Tomar las operaciones propias **no enviadas** con reloj a más de 24 horas de la hora local, en orden de reloj.
2. Dejar como `actual` el mayor reloj de las demás operaciones **aplicadas**, o ninguno si no hay.
3. Darles un reloj nuevo a cada una, en ese orden, conservando su `op_id`.
4. Vaciar las tablas de datos y volver a aplicar todas las operaciones.

Antes de reparar se guarda una copia local. Las que ya se hubieran enviado no se tocan.

**Volver a una copia anterior a la reparación.** La copia trae esas operaciones sin enviar y con el reloj adelantado, y el servidor las tiene con el reloj nuevo. Excepción a `FORMATO.md` §6: si al recibir llega una operación cuyo `op_id` ya existe como propia con `enviada = 0` y con otro reloj, vale la del servidor, queda como enviada y se vuelven a armar las tablas desde las operaciones, con `actual` igual al mayor reloj de las aplicadas.

## 9. Lo que ve el servidor

Cantidad, tamaño y hora de las operaciones, su `op_id` (que contiene la hora en que se creó), y cuándo se conecta cada equipo. No ve nombres, importes, medidas ni qué tabla cambia. Puede negarse a entregar o entregar menos; no puede leer ni inventar operaciones.
