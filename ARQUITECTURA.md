# Arquitectura: app de escritorio

El diseño completo de las dos apps, aprobado el 2026-12-24, está en `ARQUITECTURA.md` del repositorio `control-inventario-movil`. Aquí van solo las decisiones propias del escritorio.

- `crates/nucleo`: cálculos, datos y sincronización. No conoce la ventana.
- `crates/plataforma`: rutas y lo propio de Windows, incluido el llavero (DPAPI).
- `crates/red`: el transporte HTTPS de la sincronización.
- `crates/ventana`: interfaz en Slint. Conoce al núcleo, nunca al revés.
- `contrato/`: copia fijada del contrato del repositorio móvil. No se edita aquí.

## Decisiones

| Decisión | Porqué |
|---|---|
| Renderizador de Slint por software | Medido el 2026-12-24 con una lista de 5.000 pedidos: 8,7 MB de memoria privada contra 80 a 136 MB de FemtoVG. Ambos usan 0 ms de CPU en 10 s de reposo. A cambio, no se pueden rotar ni escalar elementos |
| Productos intermedios en `i128` | Evita desbordes sin agregar una biblioteca de números grandes |
| Consultas en el hilo de la ventana | Es lo más simple. Vale mientras cada una tarde menos de 100 ms con 5.000 pedidos; una prueba lo vigila |
| La decisión de arranque vive en `ventana::arranque`, con los mensajes inyectados | Se prueba sin ventanas. Un fallo del equipo no descarta copias y, si falta la base pero hay copias, se ofrecen antes de empezar vacía |
| Un reloj por minuto vigila el cambio de día | Con la app abierta días seguidos hace la copia diaria, pasa Dinero al mes nuevo y redibuja. Cuesta una comparación por minuto; el foco de ventana exigiría una API inestable de Slint |
| Volver a una copia del computador usa el mismo camino que recuperar un archivo | Así también se guarda lo actual antes de reemplazarlo y el arrepentimiento tiene vuelta |
| Manifiesto de Windows propio | Los mensajes de sistema necesitan la versión 6 de los controles comunes; sin él la app no arranca. Las pruebas sin ventana no lo detectan: hay que abrir el programa final |
| Biblioteca de C dentro del programa (`crt-static`) | Sin ella, Taller no abriría en un computador que no tenga el paquete de Visual C++ |
| Instalador con Inno Setup, por usuario | No pide permisos de administrador. Al actualizar cierra la app; al desinstalar deja los datos y las copias |
| Al empezar de cero, las copias anteriores se apartan | Las copias diarias de una base vacía borrarían las buenas en catorce días |

## Sincronización

`nucleo::sincronizacion` hace lo que dice `contrato/SINCRONIZACION.md`. No crea hilos ni toca la red: recibe un `Transporte` y un `Llavero`. Una acción es una `Tarea` que avanza con `Motor::preparar` (con la base), `Peticion::enviar` (la red, en cualquier hilo) y `Motor::aplicar` (con la base).

| Decisión | Porqué |
|---|---|
| Tres pasos en vez de una llamada que espera | Ella sigue anotando mientras la red responde, y nunca hay una transacción abierta durante la espera |
| La `Tarea` no guarda nada que no se pueda reconstruir | Tras un corte basta `Tarea::sincronizar()`: el registro pendiente está en el llavero; el reemplazo a medias, en la base |
| Cada respuesta se aplica solo si la base y las llaves siguen como al pedirla | Restaurar una copia o dejar de sincronizar a mitad de camino no mezcla datos de dos estados |
| Al quedarse con los datos del taller se baja todo antes de vaciar, y vaciar y aplicar van en una transacción | Con un corte a medias el contrato dejaría el equipo vacío hasta recuperar la red. El resultado final es el mismo |
| No se vacía si nada de lo bajado se descifra, si la hora difiere más de 24 horas, o si al elegir "los del taller" este ya quedó vacío | En los tres casos ella vería la app sin nada |
| La hora se comprueba antes de anotar un reemplazo, no al retomarlo | Con un reemplazo en curso no se puede pedir `GET /v1/operaciones` |
| Un 401 solo borra las llaves si trae `{"error":"sin_acceso"}` | Un portal de una red pública también contesta 401 |
| Lo recibido de otros que el servidor no admitiría (identificador que no es UUID v7, o demasiado grande) se aparta y se cuenta | No atasca la cola |
| Al reparar la hora, el reloj actual sale solo de operaciones aplicadas | Lo no aplicado nunca adelanta el reloj (`FORMATO.md` §6) |
| Las copias previas a un cambio usan el nombre `antes-de-importar-…` | Aparecen en la lista de copias que ya existe. Incluye la de antes de pasar al esquema 2 |
| Las pruebas usan un servidor falso estricto y cortan en cada petición, antes y después de que la procese | Es la única forma barata de recorrer todos los cortes |
| `ureq` con `native-tls` (SChannel) y los certificados de Windows | No compila una biblioteca de criptografía propia y respeta los certificados del computador |

La prueba contra un servidor de verdad está en `crates/red/tests/punta_a_punta.rs`, marcada `#[ignore]`.

| Decisión | Porqué |
|---|---|
| Un reemplazo que se deja sin confirmar borra la fila de `sincronizacion` (también al restaurar) | Si solo quedara en nulo, los dos conjuntos de datos se mezclarían sin preguntar |
| Una entrega que dice que hay más sin traer nada o sin avanzar es un fallo | Seguir pidiendo no terminaría nunca |

### En la ventana (`app/celular.rs`)

| Decisión | Porqué |
|---|---|
| Una sola tarea a la vez; lo que ella pide entra cuando vuelve la respuesta en camino | Cortar una petición a medias podría llegar al servidor después de la siguiente y abandonar un reemplazo |
| El reloj que recoge respuestas solo anda con una petición en camino; el de la próxima sincronización, solo si hay llaves | Sin configurar, la app no despierta |
| La ventana activa se pregunta a Windows (`plataforma::ventana_activa`) | Slint 1.19 no lo expone |
| Lo recibido redibuja la pantalla sin recalcular un pedido a medio escribir | Lo que ella escribe no cambia solo |
| Al guardar, lo que ella no tocó queda como está ahora (mezcla de tres vías, `app/mezcla.rs`); en un pedido además se le avisa y elige | Guardar no debe borrar en silencio lo que llegó del celular |
| Las opciones de un aviso así son segmentos con la segura ya marcada, no un botón dentro del diálogo | El foco cae en el primer control y Enter lo activaba: descartaba lo suyo |
| Al recuperar una copia se anota una marca junto a la base antes de reemplazarla | Si la app se corta, al abrir pregunta en vez de sincronizar |
| Los avisos importantes se guardan junto a la base hasta «Entendido»; abajo sale una línea corta | No se pierden al cerrar y no roban el foco |
| La hoja de recuperación es un PDF escrito a mano (`app/hoja.rs`) | Son dos fuentes estándar y rectángulos: no justifica una biblioteca |
| QR en pantalla con corrección baja y en papel con media | En pantalla no hay manchas y así cabe entero en 960 × 600 |
| Con la hora mal no se entra al taller, y antes de invitar a un celular se sincroniza | Si lo de aquí no ha llegado, el celular encontraría el taller vacío y los dos conjuntos se sumarían sin preguntar |
| Una operación propia sin enviar que el servidor tiene con otro reloj se toma del servidor y se rearman las tablas | Es lo que deja restaurar una copia anterior a «Reparar la hora»; sin esto el reloj queda en el futuro y nada más se envía |
| Un reemplazo retomado con la hora mal se abandona sin confirmar | No se puede publicar en todos relojes que no corresponden, y conservarlo confirmaría después lo ya subido |
| Los pasos largos (cambiar el taller entero, la copia y el marcado de un reemplazo) se aplican en otro hilo, que se lleva la base | Medido el 2026-12-25 en `--release` con 60.700 operaciones: hasta 4,8 s en un solo paso. Con menos de 2.000 se aplica en la ventana |
| Lo que la sincronización cambia en la base se avisa en cuanto se aplica | La tarea puede fallar o la app cerrarse antes de terminar |
| Al abrir se borran `taller.db.exportar` y `.importar` | Son copias sin cifrar que un cierre a la mitad pudo dejar |

## Mediciones

Programa final en un equipo con Windows, 2026-12-25, con 5.000 pedidos y 50.000 movimientos:

| Qué | Resultado |
|---|---|
| Abrir la ventana | 0,35 a 0,43 s; 0,2 s con la base vacía. La primera vez tras compilar tardó casi 3 s |
| Memoria privada | 11 a 15 MB; 7,5 MB con la base vacía |
| CPU en 5 s de reposo | 0 ms |
| CPU al desplazar la lista sin parar | cerca de un tercio de un núcleo |
| Consultas de cada pantalla | 10 a 84 ms (límite 100) |
| Tamaño del programa | 17 MB, un solo archivo |
