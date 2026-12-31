# Informe de diseño, versión 0.1.1

## unslop

**Diagnóstico:** pocas señales. No había degradados, brillos, emojis, mayúsculas decorativas ni textos de relleno, así que solo se corrigió lo encontrado y se mantuvo la dirección.

**Dirección:** un taller de costura. Carácter: preciso, tranquilo, de oficio. Mundo: la mesa de corte. Detalle propio: el avance del pedido es una cinta métrica.

| Señal encontrada | Arreglo |
|---|---|
| Medidas fuera de la escala de 4 px en menú, filas y campos | Ajustadas, salvo detalles pequeños como marcas, anillos de foco y la cinta compacta |
| Las filas de Hoy no se alineaban con sus títulos | Texto y líneas en la misma columna |
| Columnas del formulario de pedido corridas y «Quitar esta prenda» suelto | Columnas comunes y botones juntos |
| Punto final en frases cortas como «Todavía no hay movimientos» | Quitado |
| Dos curvas de movimiento distintas | Una sola |

**No se cambió:** los grises azulados del tema oscuro son más azules de lo que recomienda la skill, pero son los mismos de la app del celular. El logotipo de Slint en Ajustes lo exige su licencia.

## break-ui

Datos usados: nombres de una letra y de 70, sin espacios, con emoji, chinos y vietnamitas; importes de hasta diez cifras; listas vacías, de un elemento y de 1.000 pedidos; 30 días de copias; 20 medidas; un modelo con 12 materiales. En ventana normal, mínima (960 × 600) y tema oscuro; las siete pantallas principales, también al 200 %.

| Gravedad | Qué pasaba | Arreglo |
|---|---|---|
| Rota | Los filtros Abiertos y Cerrados desaparecían | Componente separado (corregido en 0.1.0) |
| Rota | Una palabra muy larga sacaba el precio de la pantalla | El texto se parte (0.1.0) |
| Rota | Un salto de línea pegado en un nombre rompía la fila | Se muestra en una línea (0.1.0) |
| Fea | El aviso nuevo estiraba el botón Cerrar a media pantalla | Ancho propio |
| Fea | Etiquetas cortadas en la ventana mínima: «Precio de cada …» | Etiquetas más cortas |
| Fea | La lista de copias, centrada, costaba de leer | Alineada a la izquierda |
| Frágil | Al cerrar un diálogo, el foco podía saltar al menú | El diálogo ya no pide el foco al cerrarse |

**Aguantó:** diálogos más altos que la ventana, títulos de varias líneas, listas largas, estados vacíos y tema oscuro.

**Decisiones tomadas:** los nombres largos se cortan en las listas y se leen completos en la ficha; los importes nunca se cortan.

## Los seis arreglos

1. Los avisos van en una franja propia abajo y no tapan nada.
2. Los importes muestran `$50.000` en el mismo campo al salir de él.
3. Al entregar o cancelar se muestra la lista de cerrados con el pedido elegido.
4. Formulario de pedido alineado.
5. Sin animaciones si Windows las tiene desactivadas. Se lee al abrir la app.
6. Las listas de opciones se recorren con las flechas y la elegida queda a la vista.

## Sin probar

- Narrador de Windows.
- Uso por una persona real.
