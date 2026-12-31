//! 5.000 pedidos y 50.000 movimientos: las listas responden en menos de 100 ms.
//! El tiempo solo se exige en `--release`.

use std::path::PathBuf;
use std::time::Instant;

use nucleo::Taller;
use nucleo::repos::FiltroPedidos;
use rusqlite::params;
use serde_json::json;

const PEDIDOS: usize = 5_000;
const ESTADOS: [&str; 6] = [
    "presupuesto",
    "confirmado",
    "en_confeccion",
    "listo",
    "entregado",
    "cancelado",
];

fn llenar(t: &mut Taller) {
    t.registrar_con(|tx| {
        for a in 0..200 {
            tx.execute(
                "INSERT INTO articulo (id, nombre, tipo, unidad, creado_en)
                 VALUES (?1, ?2, 'material', 'm', 1)",
                params![format!("a{a}"), format!("Tela {a}")],
            )?;
        }
        for c in 0..500 {
            tx.execute(
                "INSERT INTO clienta (id, nombre, creado_en) VALUES (?1, ?2, 1)",
                params![format!("c{c}"), format!("Clienta {c}")],
            )?;
        }
        let mut stock = tx.prepare(
            "INSERT INTO mov_stock (id, articulo_id, tipo, cantidad, costo, fecha, pedido_id,
             pedido_item_id, grupo_id, creado_en) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        )?;
        let mut dinero = tx.prepare(
            "INSERT INTO mov_dinero (id, tipo, importe, fecha, pedido_id, grupo_id, creado_en)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )?;
        let mut operacion = tx.prepare(
            "INSERT INTO operacion (op_id, tabla, id_fila, reloj, contenido, aplicada, recibida_en)
             VALUES (?1, ?2, ?3, ?4, ?5, 1, 0)",
        )?;
        let mut anotar = |tabla: &str, id: &str| -> rusqlite::Result<()> {
            let contenido = json!({"campos": {"nota": ""}}).to_string();
            operacion.execute(params![format!("o-{id}"), tabla, id, id, contenido])?;
            Ok(())
        };
        for p in 0..PEDIDOS {
            let (id, item, estado) = (format!("p{p}"), format!("i{p}"), ESTADOS[p % 6]);
            let fecha = format!("2026-{:02}-{:02}", p / 6 % 12 + 1, p % 28 + 1);
            let cerrado = matches!(estado, "entregado" | "cancelado");
            tx.execute(
                "INSERT INTO pedido (id, clienta_id, estado, anticipo, entrega_prometida,
                 fecha_cierre, creado_en) VALUES (?1, ?2, ?3, 5000, ?4, ?5, ?6)",
                params![
                    id,
                    format!("c{}", p % 500),
                    estado,
                    fecha,
                    cerrado.then_some(&fecha),
                    p as i64
                ],
            )?;
            tx.execute(
                "INSERT INTO pedido_item (id, pedido_id, descripcion, cantidad, precio_unitario,
                 minutos, creado_en) VALUES (?1, ?2, 'Vestido', 1, 20000, 60, 1)",
                params![item, id],
            )?;
            let articulo = format!("a{}", p % 200);
            tx.execute(
                "INSERT INTO pedido_material (id, pedido_id, pedido_item_id, articulo_id,
                 cantidad, creado_en) VALUES (?1, ?2, ?3, ?4, 2000, 1)",
                params![format!("m{p}"), id, item, articulo],
            )?;
            // Ocho movimientos de stock y dos de dinero por pedido: 50.000 en total.
            for k in 0..8 {
                let mov = format!("s{p}-{k}");
                let (tipo, cantidad, pedido) = match k {
                    0 => ("compra", 5000, None),
                    1 => ("consumo", -2000, Some(&id)),
                    2 => ("venta", -100, None),
                    3 => ("merma", -100, None),
                    4 => ("ajuste", 100, None),
                    _ => ("compra", 100, None),
                };
                stock.execute(params![
                    mov,
                    articulo,
                    tipo,
                    cantidad,
                    1000,
                    fecha,
                    pedido,
                    pedido.map(|_| &item),
                    mov,
                    p as i64
                ])?;
                anotar("mov_stock", &mov)?;
            }
            for (k, tipo) in ["pago_pedido", "gasto"].into_iter().enumerate() {
                let mov = format!("d{p}-{k}");
                dinero.execute(params![
                    mov,
                    tipo,
                    1000,
                    fecha,
                    (k == 0).then_some(&id),
                    mov,
                    p as i64
                ])?;
                anotar("mov_dinero", &mov)?;
            }
            if p % 50 == 0 {
                tx.execute(
                    "INSERT INTO anulacion (id, tabla, movimiento_id) VALUES (?1, 'mov_stock', ?2)",
                    params![format!("x{p}"), format!("s{p}-5")],
                )?;
            }
        }
        Ok((Vec::new(), ()))
    })
    .unwrap();
}

fn medir<T>(nombre: &str, f: impl Fn() -> T) -> T {
    let inicio = Instant::now();
    let salida = f();
    let ms = inicio.elapsed().as_millis();
    println!("{nombre}: {ms} ms");
    #[cfg(not(debug_assertions))]
    assert!(ms < 100, "{nombre} tardó {ms} ms");
    salida
}

#[test]
fn las_listas_responden_a_tiempo() {
    // Con BASE_GRANDE=<ruta> la base queda en ese archivo, para probar la ventana con ella.
    let carpeta = tempfile::tempdir().unwrap();
    let ruta = match std::env::var_os("BASE_GRANDE") {
        Some(ruta) => PathBuf::from(ruta),
        None => carpeta.path().join("taller.db"),
    };
    // Nunca se escribe encima de unos datos.
    assert!(!ruta.exists(), "{} ya existe", ruta.display());
    let mut t = Taller::abrir(&ruta).unwrap();
    llenar(&mut t);
    let pedidos = medir("pedidos abiertos", || {
        t.pedidos(FiltroPedidos::Abiertos, "").unwrap()
    });
    assert_eq!(pedidos.len(), 3_334);
    let articulos = medir("articulos", || t.articulos(None, false, "").unwrap());
    assert_eq!(articulos.len(), 200);
    let resumen = medir("resumen del mes", || {
        let dia = |d: &str| d.parse().unwrap();
        t.resumen_dinero(dia("2026-03-01"), dia("2026-03-31"))
            .unwrap()
    });
    assert!(resumen.datos.pedidos_entregados > 0 || resumen.datos.retenido_cancelados > 0);

    // Las demás pantallas, con el mismo límite.
    medir("pedidos cerrados", || {
        t.pedidos(FiltroPedidos::Cerrados, "").unwrap()
    });
    medir("detalle", || t.detalle_pedido("p1").unwrap());
    medir("historial", || t.historial(50, 0).unwrap());
    medir("clientas", || t.clientas("").unwrap());
    medir("falta comprar", || t.falta_comprar().unwrap());
}
