//! Escenarios de la segunda revisión: inventario y operaciones recibidas.

#[path = "comun/taller.rs"]
mod ayudas;
mod comun;

use ayudas::*;
use comun::{EQUIPO_A, filas, op};
use nucleo::calculo::Estado;
use nucleo::repos::*;
use nucleo::{Cambio, Error};
use serde_json::json;

fn quitar_item(t: &mut nucleo::Taller, item: &str) {
    t.registrar(vec![Cambio {
        tabla: "pedido_item",
        id: item.into(),
        campos: vec![("quitado", json!(1))],
    }])
    .unwrap();
}

/// Al unir equipos puede quedar un material sin quitar en un ítem quitado.
#[test]
fn un_material_no_quitado_reserva_aunque_su_item_lo_este() {
    let mut t = taller();
    let tela = material(&mut t, "Tela");
    comprar(&mut t, &tela, 1_000, 1_000, "2026-03-01");
    let ana = clienta(&mut t, "Ana");
    let p = borrador(
        &ana,
        vec![item("Falda", 9_000, vec![material_de(&tela, 2_000)])],
    );
    t.guardar_pedido(&p).unwrap();
    pasar(&mut t, &p.id, Estado::Confirmado, "2026-03-02");
    quitar_item(&mut t, &p.items[0].id);
    assert_eq!(disponible(&t, &tela), -1_000);
    // No se propone cortar para un ítem que ya no está.
    assert!(t.consumo_previsto(&p.id).unwrap().is_empty());
    pasar(&mut t, &p.id, Estado::Entregado, "2026-03-03");
    assert!(matches!(
        detalle(&t, &p.id).motivos.as_slice(),
        [Motivo::FaltaConsumo { .. }]
    ));
}

#[test]
fn las_cifras_enormes_no_dejan_sin_inventario_ni_resumen() {
    let mut t = taller();
    let tela = material(&mut t, "Tela");
    let enorme = 9_000_000_000_000_000_000;
    assert!(matches!(
        t.comprar(&id(), &tela, enorme, 1, dia("2026-03-01"), ""),
        Err(Error::DatoInvalido(_))
    ));
    assert!(matches!(
        t.gastar(&id(), enorme, dia("2026-03-01"), ""),
        Err(Error::DatoInvalido(_))
    ));
    // De otro equipo puede llegar cualquier entero.
    for n in ["1", "2"] {
        t.aplicar(&[
            op(
                &format!("s{n}"),
                EQUIPO_A,
                1,
                "mov_stock",
                &format!("m{n}"),
                json!({"articulo_id": tela, "tipo": "compra", "cantidad": enorme, "costo": 1,
                       "fecha": "2026-03-01", "pedido_id": null, "pedido_item_id": null,
                       "grupo_id": "g", "nota": "", "creado_en": 1}),
            ),
            op(
                &format!("d{n}"),
                EQUIPO_A,
                2,
                "mov_dinero",
                &format!("d{n}"),
                json!({"tipo": "gasto", "importe": enorme, "fecha": "2026-03-01",
                       "pedido_id": null, "grupo_id": "g", "nota": "", "creado_en": 1}),
            ),
        ])
        .unwrap();
    }
    assert_eq!(
        t.articulos(None, false, "").unwrap()[0].existencia,
        i64::MAX
    );
    assert_eq!(existencia(&t, &tela), i64::MAX);
    assert!(t.falta_comprar().unwrap().is_empty());
    let r = marzo(&t);
    assert_eq!((r.datos.gastos, r.desglose.gastos), (i64::MAX, i64::MAX));
}

#[test]
fn un_archivado_que_un_pedido_necesita_sigue_en_lo_que_falta() {
    let mut t = taller();
    let tela = articulo(&mut t, "Tela", TipoArticulo::Material, 500);
    let ana = clienta(&mut t, "Ana");
    let p = borrador(
        &ana,
        vec![item("Falda", 9_000, vec![material_de(&tela, 3_000)])],
    );
    t.guardar_pedido(&p).unwrap();
    pasar(&mut t, &p.id, Estado::Confirmado, "2026-03-02");
    t.guardar_articulo(&ArticuloEditable {
        id: tela.clone(),
        nombre: "Tela".into(),
        tipo: TipoArticulo::Material,
        unidad: "m".into(),
        minimo: 500,
        precio_venta: 0,
        archivado: true,
    })
    .unwrap();
    let faltantes = t.falta_comprar().unwrap();
    assert_eq!(faltantes.len(), 1);
    // De un archivado solo se compra lo que el pedido necesita.
    assert_eq!(faltantes[0].falta, 3_000);
}

#[test]
fn el_faltante_de_la_ficha_se_calcula_por_articulo() {
    let mut t = taller();
    let tela = material(&mut t, "Tela");
    comprar(&mut t, &tela, 5_000, 5_000, "2026-03-01");
    let ana = clienta(&mut t, "Ana");
    let p = borrador(
        &ana,
        vec![
            item("Falda", 9_000, vec![material_de(&tela, 2_000)]),
            item("Blusa", 9_000, vec![material_de(&tela, 2_000)]),
        ],
    );
    t.guardar_pedido(&p).unwrap();
    pasar(&mut t, &p.id, Estado::Confirmado, "2026-03-02");
    let usado = [ConsumoReal {
        item_id: p.items[0].id.clone(),
        articulo_id: tela.clone(),
        cantidad: 3_000,
    }];
    t.cambiar_estado(
        &p.id,
        Estado::EnConfeccion,
        &usado,
        false,
        dia("2026-03-03"),
    )
    .unwrap();
    for destino in [Estado::Cancelado, Estado::Confirmado] {
        t.cambiar_estado(&p.id, destino, &[], true, dia("2026-03-04"))
            .unwrap();
    }
    t.merma(&id(), &tela, 1_000, dia("2026-03-05"), "").unwrap();
    assert!(t.falta_comprar().unwrap().is_empty());
    let faltantes: Vec<i64> = detalle(&t, &p.id)
        .materiales
        .iter()
        .map(|m| m.faltante)
        .collect();
    assert_eq!(faltantes, [0, 0]);
}

#[test]
fn producir_omite_los_materiales_en_cero() {
    let mut t = taller();
    let tela = material(&mut t, "Tela");
    let hilo = material(&mut t, "Hilo");
    let falda = prenda(&mut t, "Falda");
    let linea = |articulo_id: &str, cantidad| CantidadArticulo {
        articulo_id: articulo_id.into(),
        cantidad,
    };
    t.producir(
        &id(),
        &falda,
        1_000,
        &[linea(&tela, 1_500), linea(&hilo, 0)],
        dia("2026-03-01"),
    )
    .unwrap();
    assert_eq!(existencia(&t, &falda), 1_000);
    assert!(t.movimientos_articulo(&hilo).unwrap().is_empty());
}

#[test]
fn un_numero_que_desborda_se_guarda_sin_aplicar() {
    let mut t = taller();
    let textos: Vec<String> = [(1, "o1"), (2, "o2")]
        .map(|(v, op_id)| {
            format!(
                r#"{{"v":{v},"op_id":"{op_id}","equipo":"{EQUIPO_A}","reloj":"1700000000000-0000-{EQUIPO_A}","tabla":"clienta","id":"c4","campos":{{"minimo":1e400}}}}"#
            )
        })
        .into();
    assert!(t.recibir(&textos).unwrap().is_empty());
    assert_eq!(
        filas(
            &mut t,
            "SELECT op_id, contenido FROM operacion WHERE aplicada = 0 ORDER BY op_id"
        ),
        [
            format!("op_id=o1|contenido={}", textos[0]),
            format!("op_id=o2|contenido={}", textos[1])
        ]
    );
}

#[test]
fn una_clave_repetida_en_la_envoltura_no_rompe_las_listas() {
    let mut t = taller();
    let ana = clienta(&mut t, "Ana");
    let p = borrador(&ana, vec![item("Falda", 9_000, vec![])]);
    t.guardar_pedido(&p).unwrap();
    for (n, importe) in [("1", 100), ("2", 200)] {
        let texto = format!(
            r#"{{"v":1,"v":1,"op_id":"x{n}","equipo":"{EQUIPO_A}","reloj":"170000000000{n}-0000-{EQUIPO_A}","tabla":"mov_dinero","id":"d1","campos":{{"tipo":"pago_pedido","importe":{importe},"fecha":"2026-03-01","pedido_id":"{}","grupo_id":"g","nota":"","creado_en":1}}}}"#,
            p.id
        );
        t.recibir(&[texto]).unwrap();
    }
    assert_eq!(t.conflictos().unwrap().len(), 1);
    assert!(t.pedidos(FiltroPedidos::Abiertos, "").unwrap()[0].revisar);
    assert!(!detalle(&t, &p.id).motivos.is_empty());
}
