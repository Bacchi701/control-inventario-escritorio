# Contrato de datos, versión 1

Este documento y los archivos de `casos/` definen lo que las apps de Android y de Windows deben hacer igual. El número de versión está en `VERSION` y es el campo `v` de cada operación.

## 1. Convenciones

| Cosa | Representación |
|---|---|
| Dinero | entero de 64 bits con signo, en pesos chilenos (CLP), sin decimales |
| Cantidad | entero de 64 bits con signo, en milésimas de la unidad (1,5 m = `1500`; 1 prenda = `1000`) |
| Fecha de negocio | texto `AAAA-MM-DD`, fecha local |
| Marca de tiempo | entero, milisegundos desde 1970 en UTC |
| Lógico | entero `0` o `1` |
| Identificador | UUID en texto, en minúsculas, con guiones |
| Comparación de textos (fechas, identificadores, relojes) | byte a byte |

Está prohibido usar punto flotante para dinero o cantidades.

`pedido_item.cantidad` es la única cantidad que va en unidades enteras. Para compararla con el stock se multiplica por 1000.

### Redondeo

Todo redondeo es al peso. Hay dos:

- **Mitades alejándose de cero** (el normal): 5/2 → 3, −5/2 → −3, 7/3 → 2.
- **Hacia arriba** (hacia más infinito): 7/3 → 3, −7/3 → −2. Solo lo usa el anticipo sugerido.

Los productos intermedios se calculan con enteros sin límite de tamaño (o de 128 bits): un importe por una cantidad puede no caber en 64 bits.

## 2. Operación

Cada cambio es una operación en JSON:

```json
{"v":1,"op_id":"…","equipo":"…","reloj":"…","tabla":"clienta","id":"…","campos":{"nombre":"Ana","telefono":""}}
```

| Campo | Contenido |
|---|---|
| `v` | versión del contrato, entero |
| `op_id` | UUID v7 de la operación |
| `equipo` | UUID del equipo que la creó |
| `reloj` | reloj de la operación (sección 3) |
| `tabla` | una de las tablas de la sección 5 |
| `id` | identificador de la fila |
| `campos` | objeto `{columna: valor}`; los valores son texto, entero o `null` |

`campos` se guarda con las claves en orden alfabético y sin espacios (salvo en una operación recibida que no se aplica, que se guarda tal como llegó; sección 6). No incluye `id`. Una ficha nueva lleva todos sus campos conocidos, con `creado_en`; una edición lleva solo los que cambian. Un movimiento lleva siempre su fila completa. Los lógicos viajan como `0` o `1`.

## 3. Reloj

Texto que se ordena como texto:

```
<milisegundos, 13 dígitos>-<contador, 4 hexadecimales en minúsculas>-<UUID del equipo>
```

Ejemplo: `1798100000000-000a-aaaaaaaa-0000-7000-8000-000000000001`.

Cada equipo guarda el último reloj (`actual`), del que salen `ultimo_ms` y `ultimo_contador`.

**Crear uno:**
1. `ms = max(hora del equipo, ultimo_ms)`.
2. Si `ms` avanzó respecto de `ultimo_ms` (o no hay último), `contador = 0`.
3. Si no avanzó, `contador = ultimo_contador + 1`. Si el contador ya era `ffff`, `ms = ms + 1` y `contador = 0`.
4. El reloj nuevo, con el UUID propio, pasa a ser `actual`.

El UUID va en minúsculas y los dígitos son solo ASCII. Una hora del equipo anterior a 1970 cuenta como 0.

**Recibir uno:**
1. Si no tiene el formato exacto, se rechaza.
2. Si es menor o igual que `actual` (comparado como texto), se acepta sin mirar la hora y no cambia nada. Así un equipo nunca rechaza sus propios relojes.
3. Si sus milisegundos superan en más de 86.400.000 (24 horas) la hora local, se rechaza. Justo 24 horas se acepta.
4. Si no, se adopta completo como `actual`, incluido el UUID ajeno.

**Respaldo restaurado.** Al importar un respaldo, el equipo toma un UUID nuevo (conserva el último reloj). Si no, podría volver a emitir un reloj que ya usó antes del respaldo.

**Hora adelantada.** Un equipo que tuvo la hora adelantada sigue emitiendo relojes adelantados después de corregirla, y los demás los rechazan hasta que llegue esa fecha. El reloj no se puede bajar sin romper "gana el más reciente". Si `ultimo_ms` supera en más de 24 horas la hora local (`adelantado`), la app lo avisa antes de anotar, sin bloquear. Cómo volver a emitir lo ya anotado está en `SINCRONIZACION.md` §8.

## 4. Identificadores

Filas y operaciones nuevas: **UUID v7** (48 bits de milisegundos, resto al azar).

Calculados: **UUID v5** (SHA-1 de los 16 bytes del espacio seguidos del nombre en UTF-8) con espacio `6f1c0b52-4f0e-5c0a-9b57-2d3f6a8e1c01`.

| Uso | Nombre |
|---|---|
| consumo inicial | `consumo\|<pedido>\|<item>\|<articulo>\|<ciclo>` |
| anulación de un movimiento | `anula\|<movimiento>` |
| reemplazo de un movimiento | `corrige\|<movimiento>` |
| movimiento acompañante de una acción | `grupo\|<clave>\|<n>` |

(En el nombre van barras verticales `|` simples; `<ciclo>` es el número en decimal.)

Una acción con varios movimientos (compra, venta, producción) nace con una `clave`, un UUID v7 creado al abrir el formulario. El movimiento principal, que es la entrada de stock o la salida de la venta, lleva `id = clave`; los demás llevan el identificador calculado con `<n>` = 1, 2, 3… en decimal, en el orden en que se crean. Todos llevan `grupo_id = clave`. Repetir la acción con la misma clave no hace nada.

Los UUID v7 no se ordenan entre sí dentro de un mismo milisegundo, y un v5 no dice nada de cuándo se creó. No ordenar por `id` para saber qué fue primero.

## 5. Tablas y campos

Texto salvo indicación. `?` = puede ser nulo. `int` = entero de 64 bits. `bool` = 0/1. Toda tabla tiene `id` (texto).

| Tabla | Campos |
|---|---|
| `clienta` | `nombre`, `telefono`, `medidas` (texto JSON `[{"nombre","valor"}]`), `notas`, `archivada` bool, `creado_en` int? |
| `articulo` | `nombre`, `tipo` (`material`, `prenda`), `unidad` (`m`, `cm`, `unidad`, `kg`, `g`, `rollo`, `cono`), `minimo` int, `precio_venta` int, `archivado` bool, `creado_en` int? |
| `modelo` | `nombre`, `minutos` int, `precio` int, `archivado` bool, `creado_en` int? |
| `modelo_material` | `modelo_id`, `articulo_id`, `cantidad` int (por prenda), `quitado` bool, `creado_en` int? |
| `pedido` | `clienta_id`, `estado`, `anticipo` int, `entrega_prometida` ?, `fecha_cierre` ?, `notas`, `ciclo` int, `conserva_consumo` bool, `creado_en` int? |
| `pedido_item` | `pedido_id`, `descripcion`, `modelo_id` ?, `prenda_id` ?, `cantidad` int (unidades enteras), `precio_unitario` int, `minutos` int (por unidad), `orden` int, `quitado` bool, `creado_en` int? |
| `pedido_material` | `pedido_id`, `pedido_item_id`, `articulo_id`, `cantidad` int (total), `aporta_clienta` bool, `quitado` bool, `creado_en` int? |
| `ajustes` | fila única con `id` = `ajustes`: `valor_hora` int, `margen` int (%), `anticipo_pct` int, `dias_aviso` int, `creado_en` int? |
| `mov_stock` | `articulo_id`, `tipo`, `cantidad` int con signo, `costo` int ≥ 0 (total), `fecha`, `pedido_id` ?, `pedido_item_id` ?, `grupo_id`, `nota`, `creado_en` int |
| `mov_dinero` | `tipo`, `importe` int > 0, `fecha`, `pedido_id` ?, `grupo_id`, `nota`, `creado_en` int |
| `anulacion` | `tabla` (`mov_stock` o `mov_dinero`), `movimiento_id`, `creado_en` int |

- `estado`: `presupuesto`, `confirmado`, `en_confeccion`, `listo`, `entregado`, `cancelado`.
- `mov_stock.tipo`: `inicial`, `compra`, `consumo`, `produccion`, `venta`, `ajuste`, `recuperado`, `merma`.
- `mov_dinero.tipo`: `pago_pedido`, `pago_previo`, `venta`, `compra`, `gasto`, `devolucion`.

Valores por defecto de una ficha: texto vacío, `0`, falso y nulo en los campos con `?`. En `ajustes`: `valor_hora` 0, `margen` 30, `anticipo_pct` 50, `dias_aviso` 3.

Una ficha con `creado_en` nulo llegó incompleta: se guarda, pero ninguna pantalla la muestra. No hay llaves foráneas obligatorias, porque las operaciones pueden llegar en cualquier orden. Las fichas no se borran: se archivan o se marcan `quitado`. Los movimientos no se editan ni se borran.

Un movimiento está **vigente** si ninguna fila de `anulacion` apunta a él.

**Largo máximo al escribir**, en caracteres Unicode: `nombre` y `descripcion` 200; `telefono` 100; `nota` 1.000; `notas` 4.000; `medidas` 6.000 (el JSON completo). La app no deja escribir más, y ninguna operación propia puede pasar de 48.000 bytes en UTF-8. Al recibir no se rechaza ni se recorta por el largo.

`grupo_id` une los movimientos creados juntos, que se anulan juntos:

| Acción | Movimientos |
|---|---|
| comprar | `mov_stock` `compra` (cantidad +) y `mov_dinero` `compra` |
| vender una prenda | `mov_stock` `venta` (cantidad −) y `mov_dinero` `venta` |
| producir | `mov_stock` `produccion`: uno por material (cantidad −) y uno de la prenda (cantidad +, con la suma de los costos de los materiales) |

## 6. Mezcla

Una vez aplicadas todas, el resultado no depende del orden de llegada ni de las repeticiones.

De cada operación recibida se lee primero la envoltura (los campos de la sección 2). Las claves de primer nivel desconocidas se ignoran. Si `v` es mayor que 1 basta con `v` y `op_id`: lo demás puede haber cambiado. Un texto del que no se puede leer la envoltura no se guarda, la app lo informa y las demás operaciones de la recepción se procesan igual.

Cada operación recibida pasa por estas comprobaciones, en este orden:

1. Un `op_id` ya recibido no hace nada, se haya aplicado o no.
2. **Versión:** si `v` es mayor que 1, no se mira nada más.
3. **Contenido:** `v` es 1; la tabla y **todos** los campos son conocidos (`id` dentro de `campos` no lo es); cada valor cumple el tipo y la lista de la sección 5 (`null` solo en campos con `?`, `bool` solo `0` o `1`, `importe` > 0, `costo` ≥ 0); un movimiento trae todas sus columnas; en `ajustes` el `id` es `ajustes`; el reloj tiene el formato de la sección 3 y termina en el UUID que dice `equipo`.

   Los tipos se comprueban sin convertir: un texto es un texto JSON; un entero o un lógico es un número JSON sin decimales ni exponente que cabe en 64 bits, escrito como `0|-?[1-9][0-9]*` (ni `"3"`, ni `true`, ni `-0`); una fecha (`fecha`, `entrega_prometida`, `fecha_cierre`) es un texto `AAAA-MM-DD` de un día que existe.
4. **Reloj:** se recibe según la sección 3.

Si falla la 2, la 3 o la 4, la operación entera se guarda en `operacion` con `aplicada = 0`, no toca las tablas y **no se adopta su reloj**. No se descarta nunca y se guarda el texto tal como llegó, sin volver a codificar sus números: las guardadas así se vuelven a comprobar al abrir la app (también tras actualizarla) y después de cada recepción. El reloj se adopta solo al aplicar.

Las operaciones aplicadas se mezclan así:

5. **Fichas** (todas las tablas salvo `mov_stock`, `mov_dinero` y `anulacion`): por cada campo gana el mayor par (`reloj`, `op_id`), comparando primero el reloj, y se guarda en `campo_version(tabla, id, campo, reloj, op_id)`. Un campo ausente no se toca; `null` es un valor como los demás y compite igual. La fila se crea con los valores por defecto aunque la primera operación que llegue sea una edición.
6. **Movimientos** (`mov_stock`, `mov_dinero`, `anulacion`): con `id` repetido queda la operación de menor par (`reloj`, `op_id`). Hay conflicto si alguna otra operación de ese `id` difiere de la que quedó en lo que ella decidió:

   | Tabla | Campos que cuentan |
   |---|---|
   | `mov_stock` | `articulo_id`, `tipo`, `cantidad`, `pedido_id`, `pedido_item_id`; además `costo` si `tipo` es `inicial` o `compra` |
   | `mov_dinero` | `tipo`, `importe`, `pedido_id` |
   | `anulacion` | ninguno: nunca hay conflicto |

   Se ignoran `creado_en`, `grupo_id`, `fecha`, `nota` y los costos calculados. La versión que no quedó se conserva en `operacion`, dentro de su `contenido`; de ahí salen las dos cifras que se le muestran.
7. Una anulación puede llegar antes que su movimiento; vale igual cuando este llegue.

Como el reloj termina en el UUID del equipo, dos equipos no empatan mientras sus UUID sean distintos. El `op_id` desempata si aun así se repite un reloj.

## 7. Cálculos

### Existencia, reservado y disponible (por artículo)

- **Existencia** = suma de `cantidad` de los `mov_stock` vigentes.
- **Reservado** =
  - por cada pedido `confirmado`: `max(0, previsto − consumido)`, donde `previsto` es la suma de sus `pedido_material` de ese artículo no quitados y no aportados por la clienta, y `consumido` es lo descontado por sus `consumo` vigentes de ese artículo (en positivo);
  - más, por cada pedido `confirmado`, `en_confeccion` o `listo`: `cantidad × 1000` de sus `pedido_item` no quitados cuyo `prenda_id` es el artículo.
- **Disponible** = existencia − reservado. Hay aviso si es menor que `minimo` o si es negativo. Nunca se bloquea.
- **Falta comprar** = `max(0, minimo − disponible)`. En un artículo archivado el mínimo no cuenta (vale 0): solo aparece si un pedido lo necesita y no alcanza.

### Costo actual

Costo de una `cantidad` pedida (≥ 0) de un artículo con cierta `existencia`. Las **entradas** son los `mov_stock` vigentes de tipo `inicial`, `compra` o `produccion` con `cantidad` mayor que cero.

1. Ordenar las entradas de la más nueva a la más vieja: por `fecha` descendente y, el mismo día, por `id` descendente.
2. Sin entradas, el costo es `0` (con aviso).
3. Si `existencia ≤ 0`: con la entrada más nueva, `redondear(costo × pedida / cantidad)`.
4. Si `existencia > 0`: empezar con `falta = existencia`, `valor = 0`, `cubierto = 0`. Para cada entrada, mientras `falta > 0`:
   - `q = min(falta, cantidad de la entrada)`
   - `valor += redondear(costo × q / cantidad)`
   - `cubierto += q`, `falta −= q`
5. Resultado: `redondear(valor × pedida / cubierto)`.

Si las entradas no alcanzan a cubrir la existencia, `cubierto` queda menor y se usa el promedio de lo cubierto.

El desempate por `id` no siempre elige la compra anotada después: un reemplazo (UUID v5) queda por delante de casi cualquier v7 del mismo día. Es una consecuencia aceptada; las dos apps coinciden.

### Costo fijado

El `costo` de un movimiento se calcula al registrarlo y no cambia después, aunque se corrija una compra anterior.

Se calcula con las entradas y la existencia que había **antes de la acción**. Todos los movimientos que crea una misma acción usan las mismas, aunque dos sean del mismo artículo.

| Movimiento | `costo` |
|---|---|
| `inicial`, `compra` | lo que ella pagó o anotó |
| `consumo`, `venta`, `merma`, `ajuste`, y los materiales de una `produccion` | costo actual del valor absoluto de `cantidad` |
| prenda de una `produccion` | suma de los costos de sus materiales |
| `recuperado` | `min(redondear(costo consumido × cantidad recuperada / cantidad consumida), max(0, costo consumido − ya recuperado))`, con los `consumo` y `recuperado` **vigentes** de ese artículo en ese pedido; sin consumo, costo actual |

El signo del efecto lo da `cantidad`; `costo` nunca es negativo.

**Al corregir** la cantidad de un movimiento con costo calculado, el reemplazo se calcula con la existencia **sin** el movimiento original, como si saliera en su lugar. Ejemplo: compras de 10 m y 5 m a $50.000 cada una; una merma de 15 m corregida a 14 m cuesta $93.333. Si la cantidad no cambia, se conserva el costo original.

### Pedido

Con los ítems no quitados:

- **Precio total** = suma de `cantidad × precio_unitario`.
- **Pagado** = `pago_pedido` + `pago_previo` − `devolucion`, vigentes y con ese `pedido_id`.
- **Saldo** = precio total − pagado; negativo es saldo a favor de la clienta. En un pedido `cancelado` es `0`.
- **Costo del pedido** = costos de sus `consumo` vigentes − costos de sus `recuperado` vigentes.
- **Solo prendas hechas**: tiene al menos un ítem y todos tienen `prenda_id`.
- **Consumo de prenda hecha**: `consumo` cuyo `articulo_id` es el `prenda_id` de su `pedido_item`. Cualquier otro es **consumo de material**.
- **Tiene consumo**: tiene algún `consumo` vigente de material.

**Anticipo sugerido** = `porcentaje × suma(cantidad × precio_unitario de los ítems sin prenda_id) / 100`, redondeado hacia arriba una sola vez, sobre la suma. `porcentaje` es `ajustes.anticipo_pct`. Ella puede cambiarlo; lo que vale es `pedido.anticipo`.

**Precio sugerido** = `redondear((costoMateriales × 60 + minutos × valorHora) × (100 + margen) / 6000)`, con un solo redondeo. Equivale a (materiales + minutos × valor hora / 60) × (1 + margen %). Para `costoMateriales` se suman primero, **por artículo**, las cantidades previstas que no aporta la clienta, y luego se suma el costo actual de cada artículo; `minutos` es la suma de `minutos × cantidad` de los ítems.

**Marcas**, calculadas de `estado`, precio total, `pedido.anticipo` y pagado:

| Marca | Regla |
|---|---|
| anticipo | `no_corresponde` si `anticipo ≤ 0`; si no, `recibido` si pagado ≥ anticipo, y `pendiente` en otro caso |
| pago completo | pagado ≥ precio total |
| prenda lista | `estado` es `listo` o `entregado` |

### Ganancia por hora

De un pedido `entregado`: `redondear((precio total − costo del pedido) × 60 / minutos)`, con `minutos` = suma de `minutos × cantidad` de sus ítems no quitados. Con `minutos` 0 no se muestra.

### Ganancia y caja de un período

```
ganancia = pedidosEntregados + retenidoCancelados + ventas
           − costoPedidos − costoVentas − gastos − mermas + ajustes
```

| Componente | Suma de | Cae en el período según |
|---|---|---|
| `pedidosEntregados` | precio total de los pedidos `entregado` | `fecha_cierre` |
| `retenidoCancelados` | pagado de los pedidos `cancelado` | `fecha_cierre` |
| `costoPedidos` | costo de los pedidos `entregado` y `cancelado` | `fecha_cierre` |
| `ventas` | `importe` de `mov_dinero` `venta` | `fecha` |
| `costoVentas` | `costo` de `mov_stock` `venta` | `fecha` |
| `gastos` | `importe` de `mov_dinero` `gasto` | `fecha` |
| `mermas` | `costo` de `mov_stock` `merma` | `fecha` |
| `ajustes` | `costo` de `mov_stock` `ajuste`, positivo si `cantidad > 0` y negativo si `cantidad < 0` | `fecha` |

Solo cuentan movimientos vigentes. Comprar material no es una pérdida: se vuelve costo al usarlo. `inicial` no es gasto ni ganancia. El valor de la hora no se resta.

**Caja** = (`pago_pedido` + `venta`) − (`compra` + `gasto` + `devolucion`), por `fecha`. `pago_previo` no entra en la caja.

### Leer lo que ella escribe

Las dos funciones quitan los espacios de cualquier tipo. Un resultado sobre el tope, un texto vacío o cualquier otro carácter dan error.

**Pesos.** Quita además un `$` inicial. Acepta solo dígitos, o grupos separados por puntos: el primero de 1 a 3 dígitos sin cero inicial y los demás de exactamente 3 (`1.500`, `12.500.000`). `1.5`, `1.50`, `15.00`, `0.500`, las comas y los signos dan error: leer `1.5` como 15 pesos sería peligroso.

**Cantidad.** El resultado va en milésimas.
1. Con una coma, la coma es el decimal. Después van de 1 a 3 dígitos; antes, dígitos o grupos como los de pesos, y puede no haber nada (`,5`). Más de una coma es error.
2. Sin coma y con puntos: si es un número agrupado como los de pesos, los puntos son de miles (`1.500` = 1500 unidades).
3. Si no, con un solo punto, el punto es el decimal, con las mismas reglas que la coma (`1.5`, `0.500`, `.5`).
4. Lo demás es error.

**Topes.** Pesos y milésimas: hasta 10^12. Más es un error. `pedido_item.cantidad` y `minutos`: hasta 10^6. `cantidad × precio_unitario` de un ítem: hasta 10^12. Son validaciones del formulario, para que ninguna suma desborde; la mezcla no rechaza operaciones por esto.

Como `1.500` puede leerse de dos formas, el campo muestra debajo lo interpretado antes de guardar.

## 8. Estados del pedido

`destinosPosibles(actual, soloPrendasHechas)`:

| Actual | Destinos | Si es solo de prendas hechas |
|---|---|---|
| `presupuesto` | `confirmado`, `cancelado` | igual |
| `confirmado` | `presupuesto`, `en_confeccion`, `entregado`, `cancelado` | `listo` en vez de `en_confeccion` |
| `en_confeccion` | `confirmado`, `listo`, `entregado`, `cancelado` | igual |
| `listo` | `en_confeccion`, `entregado`, `cancelado` | `confirmado` en vez de `en_confeccion` |
| `entregado` | `listo` | igual |
| `cancelado` | `confirmado` | igual |

### Confirmaciones

`confirmaciones(actual, destino, marcas, soloPrendasHechas, tieneConsumo)` se evalúa sobre un destino posible. Nunca impide el cambio. Devuelve un conjunto:

| Valor | Cuándo |
|---|---|
| `sin_anticipo` | `actual` = `confirmado`, `destino` = `en_confeccion` y la marca anticipo es `pendiente` |
| `sin_pago_completo` | `destino` = `entregado` y la marca pago completo es falsa |
| `registrar_consumo` | `actual` es `confirmado`, `en_confeccion` o `listo`; `destino` está más adelante en la cadena `confirmado → en_confeccion → listo → entregado`; no es solo de prendas hechas y no tiene consumo |
| `consumo_sigue_valido` | `actual` = `cancelado`, `destino` = `confirmado` y tiene consumo |

Si no hay material previsto (un arreglo), la app muestra la hoja de consumo solo cuando `destino` es `en_confeccion`, vacía y aceptable así; en los demás destinos ignora `registrar_consumo`. La función lo sigue devolviendo, porque una hoja vacía no deja consumo.

### Qué hace cada cambio

- **Consumo de materiales:** al pasar a `en_confeccion`, o al saltarla.
- **Consumo de prendas ya hechas:** al pasar a `entregado`, con `cantidad × 1000` de cada ítem.
- El consumo inicial usa el identificador calculado con `pedido.ciclo`, uno por pareja (ítem, artículo), sumando las filas repetidas. El material extra que se agrega aparte es otro consumo, con UUID v7.
- **Hoja de consumo con consumo previo** (por ejemplo, un pedido reactivado conservándolo): viene escrita con lo que falta, `max(0, previsto − consumido)`, y lo que ella confirma se descuenta como consumo adicional, con identificador calculado.
- **Ciclo ocupado:** si alguno de los identificadores `consumo|…|<ciclo>` de la acción ya existe, vigente o anulado, se sube `ciclo` hasta uno libre para todas las parejas y se escribe en el pedido, en la misma transacción.
- **Editar un pedido entregado:** no se cambia cuáles ni cuántas son sus prendas ya hechas; la app ofrece volverlo a `listo` en el mismo lugar. Si no, cambiaría el pedido sin cambiar el stock. El precio sí se puede corregir.
- **Prenda ya descontada:** si un ítem tiene un consumo vigente de su prenda ya hecha, esa prenda no se cambia por otra ni se quita del ítem, en ningún estado (puede pasar tras una entrega anotada en otro equipo). La app no guarda nada y lo dice. Quitar el ítem entero sí se puede: deja el pedido en "Revisar" por `consumo_de_quitado`.
- **Volver atrás:** `entregado → listo` anula el consumo de prendas hechas y los `recuperado` vigentes de esas mismas prendas en el pedido (hay 2 blusas, se entrega 1 y la devuelven: quedan 2 y costo 0); `en_confeccion → confirmado` anula el consumo de materiales. Al reactivar un cancelado, si ella dice que el consumo ya no es válido, se anula.
- **Lo recuperado:** cuando un cambio de estado anula el consumo de materiales, anula en la misma transacción todos los `consumo` de material y todos los `recuperado` vigentes del pedido, con `anula|<movimiento>`. Ejemplo: existencia 10 m, consumo 3 m, cancelar, recuperar 1 m y reactivar sin conservar el consumo deja 10 m, el ciclo más uno y costo del pedido 0. Deshacer un solo consumo desde el historial no aplica esta regla.
- **Ciclo:** empieza en 0 y sube en uno cada vez que se anula consumo del pedido, también al deshacerlo o corregirlo desde el historial, para que el consumo siguiente tenga otro identificador.
- **`fecha_cierre`:** se escribe al pasar a `entregado` o `cancelado` y se borra (`null`) al volver atrás, en la misma operación que `estado`.
- **`conserva_consumo`:** se escribe en `1`, en la misma operación que `estado`, al cancelar un pedido cuyo consumo ella ve en pantalla y al reactivarlo confirmando que el consumo sigue siendo válido. Cualquier otro cambio de estado lo escribe en `0`.

### Correcciones

Deshacer crea una `anulacion` con identificador `anula|<movimiento>`. Corregir anula y crea un reemplazo con identificador `corrige|<movimiento>`. Corregir otra vez corrige el reemplazo. Así dos equipos que corrigen a la vez no duplican.

- El reemplazo de un movimiento en conflicto puede llevar la misma cifra que quedó: así ella la confirma y el pedido sale de "Revisar".
- Una compra se corrige completa: su stock y su dinero, cada uno con su `corrige|…`. El movimiento cuyo valor no cambia se deja como está: si solo cambia la cantidad, el dinero no se anula ni se reemplaza. Si la compra no tenía dinero vigente y ahora cuesta más que cero, el pago nuevo lleva el identificador `grupo|<id del reemplazo de stock>|1`.
- Los movimientos de una producción no se corrigen: se deshace el grupo y se repite. Corregir uno solo dejaría mal el costo de la prenda.

## 9. Pedido en "Revisar"

Un pedido está en "Revisar" si se cumple **cualquiera** de estas condiciones:

1. `estado` es `presupuesto`, `confirmado` o `cancelado`, tiene algún `consumo` vigente, **de material o de prenda hecha**, y `conserva_consumo` es falso.
2. `estado` es `en_confeccion`, `listo` o `entregado`, tiene material previsto (`pedido_material` no quitado y no aportado por la clienta) y no tiene ningún consumo vigente de material.
3. Alguno de sus movimientos vigentes tiene un conflicto de mezcla.
4. Tiene un consumo vigente de un ítem `quitado`, o de una pareja (ítem, artículo) que tiene **al menos una** fila en `pedido_material` y todas están `quitado`. Un consumo sin filas (prenda hecha o material extra) no cuenta.

Cada condición es un motivo: `consumo_sobra`, `falta_consumo`, `conflicto` y `consumo_de_quitado`.

La app explica el motivo y ofrece correcciones. Nunca inventa ni borra consumos sola.

## 10. Archivos de casos

Están en `casos/`, en UTF-8. Las dos apps los ejecutan. Cada caso es `{"nombre": …, "entrada": …, "esperado": …}`. Los enteros son números JSON, salvo `numerador` y `divisor`, que van como texto porque pueden no caber.

### `calculo.json`

Un objeto con estas listas:

| Lista | `entrada` | `esperado` |
|---|---|---|
| `redondeo` | `modo` (`mitades` o `hacia_arriba`), `numerador` texto, `divisor` texto | entero |
| `costo_actual` | `entradas` `[{id, fecha, cantidad, costo}]`, `existencia`, `cantidad` (la pedida) | costo en pesos |
| `precio_total` | `lineas` `[{cantidad, precio_unitario, es_prenda_hecha}]` | pesos |
| `anticipo_sugerido` | `lineas` (igual), `porcentaje` | pesos |
| `precio_sugerido` | `costo_materiales`, `minutos`, `valor_hora`, `margen` | pesos |
| `marcas` | `estado`, `total`, `anticipo`, `pagado` | `{anticipo, pago_completo, prenda_lista, saldo}` |
| `destinos_posibles` | `actual`, `solo_prendas_hechas` | lista de estados (el orden no importa) |
| `confirmaciones` | `actual`, `destino`, `marcas` (como arriba), `solo_prendas_hechas`, `tiene_consumo` | lista de confirmaciones (el orden no importa) |
| `costo_fijado` | `entradas`, `existencia`, `cantidades` (las de una misma acción) | lista de costos, en el mismo orden |
| `costo_materiales` | `lineas` `[{articulo, cantidad}]`, `articulos` `[{articulo, existencia, entradas}]`; uno sin datos cuesta 0 | pesos |
| `costo_recuperado` | `costo_consumido`, `cantidad_consumida` (> 0), `cantidad`, `ya_recuperado` | pesos |
| `ganancia_por_hora` | `ganancia`, `minutos` | pesos o `null` |
| `revisar` | `estado`, `conserva_consumo`, `items` `[{id, prenda_id, quitado}]`, `materiales` `[{item, articulo, aporta_clienta, quitado}]`, `consumos` `[{item, articulo}]` (vigentes), `conflicto` | lista de motivos (el orden no importa) |
| `conflicto` | `tabla`, `primero` y `segundo` (`campos` de dos operaciones con el mismo `id`; `primero` es la que quedó) | `true` o `false` |

En `marcas`, `pago_completo` y `prenda_lista` son `true` o `false` de JSON, igual que los demás lógicos de los casos.

### `ganancia.json`

Lista `ganancia`. `entrada`: `pedidos_entregados`, `retenido_cancelados`, `ventas`, `costo_pedidos`, `costo_ventas`, `gastos`, `mermas`, `ajustes`. `esperado`: pesos.

### `identificadores.json`

- `espacio`: el UUID del espacio v5.
- Lista `uuid5`. `entrada`: `tipo` = `consumo` (con `pedido`, `item`, `articulo`, `ciclo`), `anulacion` o `reemplazo` (con `movimiento`). `esperado`: el UUID.
- Lista `reloj`. `entrada`: `equipo`, `ultimo` (reloj guardado o `null`) y `pasos`, que se ejecutan en orden sobre un mismo reloj. Cada paso tiene `accion` y `ahora` (hora del equipo en ese momento):
  - `siguiente`: crea un reloj; su resultado es el texto.
  - `recibir`: además lleva `reloj`; su resultado es `true` (aceptado) o `false` (rechazado).
  - `adelantado`: su resultado es `true` si `ultimo_ms` supera en más de 24 horas a `ahora`.
  `esperado`: `resultados` (uno por paso) y `actual` al final.

### `texto.json`

Listas `pesos` y `cantidad`. `entrada`: el texto escrito. `esperado`: entero (pesos o milésimas), o `null` si es un error.

### `sincronizacion.json`

Huellas, cifrado y códigos de `SINCRONIZACION.md`. No sigue la forma `entrada`/`esperado`: cada lista trae sus campos con nombre. En `descifrado_falla` y `codigos_invalidos` todo debe rechazarse.

### `mezcla.json`

Los casos de la sección 6, en la lista `mezcla`. Cada caso parte de una base vacía.

`entrada`:

| Campo | Contenido |
|---|---|
| `equipo` | UUID del equipo que recibe |
| `ultimo` | su último reloj guardado, o `null` |
| `recepciones` | lista de `{ahora, operaciones}`, que se ejecutan en orden. `ahora` es la hora del equipo en milisegundos; `operaciones`, operaciones completas como en la sección 2 |

Cada recepción procesa sus operaciones (pasos 1 a 7 de la sección 6) y después vuelve a comprobar las guardadas sin aplicar. Una recepción sin operaciones solo hace esto último: es lo que ocurre al abrir la app.

`esperado`, después de la última recepción:

| Campo | Contenido |
|---|---|
| `tablas` | objeto `{tabla: [filas]}` con las tablas de la sección 5. Cada fila lleva `id` y **todas** sus columnas, con los lógicos como `0` o `1`. Una tabla que no aparece está vacía. El orden de las filas no importa |
| `vigentes` | `{mov_stock: [id], mov_dinero: [id]}`: los movimientos sin anulación |
| `no_aplicadas` | `op_id` de las operaciones guardadas con `aplicada = 0` |
| `conflictos` | lista de `{tabla, id}` de los movimientos con conflicto, anulados o no |
| `reloj` | el último reloj del equipo, o `null` |

El resultado de un caso no cambia si las operaciones de una misma recepción se reordenan, se repiten o se reciben de a una; cada app lo prueba así. Entre recepciones el orden sí importa (la hora avanza y un `op_id` repetido con otro contenido se ignora).
