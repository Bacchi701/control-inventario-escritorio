//! Las reglas de `contrato/FORMATO.md` que los casos compartidos no alcanzan a probar.

#[path = "comun/taller.rs"]
mod ayudas;

use ayudas::*;
use nucleo::calculo::Estado;
use nucleo::formato::{leer_cantidad, leer_pesos};
use nucleo::repos::*;
use nucleo::{Error, Taller, identificadores};
use uuid::Uuid;

/// `grupo|<clave>|<n>` calculado aparte, según la sección 4.
fn acompanante(clave: &str, n: u32) -> String {
    let espacio: Uuid = "6f1c0b52-4f0e-5c0a-9b57-2d3f6a8e1c01".parse().unwrap();
    Uuid::new_v5(&espacio, format!("grupo|{clave}|{n}").as_bytes()).to_string()
}

/// Los `id` del stock de un grupo (entradas al final) y los del dinero.
fn ids_del_grupo(t: &Taller, clave: &str) -> (Vec<String>, Vec<String>) {
    let suceso = t
        .historial(100, 0)
        .unwrap()
        .into_iter()
        .find(|s| s.grupo_id == clave)
        .unwrap();
    let mut stock = suceso.stock;
    stock.sort_by_key(|m| m.cantidad);
    (
        stock.into_iter().map(|m| m.id).collect(),
        suceso.dinero.into_iter().map(|m| m.id).collect(),
    )
}

#[test]
fn los_movimientos_de_una_accion_llevan_identificadores_calculados() {
    let mut t = taller();
    let tela = material(&mut t, "Tela");
    let hilo = material(&mut t, "Hilo");
    let falda = prenda(&mut t, "Falda");
    let (compra, produccion, venta) = (id(), id(), id());
    t.comprar(&compra, &tela, 5_000, 5_000, dia("2026-03-01"), "")
        .unwrap();
    let usado = [(&tela, 2_000), (&hilo, 1_000)].map(|(a, cantidad)| CantidadArticulo {
        articulo_id: a.clone(),
        cantidad,
    });
    t.producir(&produccion, &falda, 1_000, &usado, dia("2026-03-02"))
        .unwrap();
    t.vender(&venta, &falda, 1_000, 8_000, dia("2026-03-03"), "")
        .unwrap();

    assert_eq!(
        ids_del_grupo(&t, &compra),
        (vec![compra.clone()], vec![acompanante(&compra, 1)])
    );
    // La tela (−2000) antes que el hilo (−1000) y la prenda, que es la principal, al final.
    assert_eq!(
        ids_del_grupo(&t, &produccion).0,
        [
            acompanante(&produccion, 1),
            acompanante(&produccion, 2),
            produccion.clone()
        ]
    );
    assert_eq!(
        ids_del_grupo(&t, &venta),
        (vec![venta.clone()], vec![acompanante(&venta, 1)])
    );
}

#[test]
fn el_pago_que_nace_al_corregir_una_compra_lleva_su_identificador() {
    let mut t = taller();
    let tela = material(&mut t, "Tela");
    let compra = comprar(&mut t, &tela, 1_000, 0, "2026-03-01");
    t.corregir_cantidad(&compra, 1_000, 5_000).unwrap();
    let reemplazo = identificadores::reemplazo(&compra);
    assert_eq!(
        ids_del_grupo(&t, &compra),
        (vec![reemplazo.clone()], vec![acompanante(&reemplazo, 1)])
    );
}

#[test]
fn una_merma_corregida_sale_en_el_lugar_de_la_original() {
    let mut t = taller();
    let tela = material(&mut t, "Tela");
    comprar(&mut t, &tela, 10_000, 50_000, "2026-03-01");
    comprar(&mut t, &tela, 5_000, 50_000, "2026-03-02");
    let merma = id();
    t.merma(&merma, &tela, 15_000, dia("2026-03-03"), "")
        .unwrap();
    t.corregir_cantidad(&merma, 14_000, 0).unwrap();
    let movimiento = t
        .movimiento_stock(&identificadores::reemplazo(&merma))
        .unwrap()
        .unwrap();
    assert_eq!(movimiento.costo, 93_333);
}

#[test]
fn lo_que_falta_comprar_es_el_minimo_menos_lo_disponible() {
    let mut t = taller();
    let tela = articulo(&mut t, "Tela", TipoArticulo::Material, 2_000);
    comprar(&mut t, &tela, 500, 500, "2026-03-01");
    assert_eq!(t.falta_comprar().unwrap()[0].falta, 1_500);
    // Archivado y sin pedidos que lo necesiten, no aparece.
    t.guardar_articulo(&ArticuloEditable {
        id: tela,
        nombre: "Tela".into(),
        tipo: TipoArticulo::Material,
        unidad: "m".into(),
        minimo: 2_000,
        precio_venta: 0,
        archivado: true,
    })
    .unwrap();
    assert!(t.falta_comprar().unwrap().is_empty());
}

#[test]
fn leer_tiene_tope() {
    assert_eq!(leer_pesos("1.000.000.000.000"), Some(1_000_000_000_000));
    assert_eq!(leer_pesos("1000000000001"), None);
    assert_eq!(leer_cantidad("1000000000"), Some(1_000_000_000_000));
    assert_eq!(leer_cantidad("1000000000,001"), None);
}

#[test]
fn los_topes_de_un_item_y_de_los_minutos() {
    let mut t = taller();
    let ana = clienta(&mut t, "Ana");
    let pedido = |cantidad: i64, minutos: i64, precio: i64| {
        let mut linea = item("Falda", precio, vec![]);
        linea.cantidad = cantidad;
        linea.minutos = minutos;
        borrador(&ana, vec![linea])
    };
    t.guardar_pedido(&pedido(1_000_000, 1_000_000, 1_000_000))
        .unwrap();
    for malo in [
        pedido(1_000_001, 0, 0),
        pedido(1, 1_000_001, 0),
        pedido(2, 0, 500_000_000_001),
    ] {
        assert!(matches!(
            t.guardar_pedido(&malo),
            Err(Error::DatoInvalido(_))
        ));
    }
    let modelo = ModeloEditable {
        id: id(),
        nombre: "Falda".into(),
        minutos: 1_000_001,
        ..ModeloEditable::default()
    };
    assert!(matches!(
        t.guardar_modelo(&modelo),
        Err(Error::DatoInvalido(_))
    ));
}

#[test]
fn la_hoja_con_consumo_previo_trae_lo_que_falta_y_lo_descuenta_con_id_calculado() {
    let mut t = taller();
    let tela = material(&mut t, "Tela");
    comprar(&mut t, &tela, 3_000, 9_000, "2026-03-01");
    let ana = clienta(&mut t, "Ana");
    let p = borrador(
        &ana,
        vec![item("Falda", 9_000, vec![material_de(&tela, 2_000)])],
    );
    t.guardar_pedido(&p).unwrap();
    let linea = p.items[0].id.clone();
    pasar(&mut t, &p.id, Estado::Confirmado, "2026-03-02");
    confeccionar(&mut t, &p.id, Estado::EnConfeccion, "2026-03-03");
    for destino in [Estado::Cancelado, Estado::Confirmado] {
        t.cambiar_estado(&p.id, destino, &[], true, dia("2026-03-04"))
            .unwrap();
    }
    let mut editable = detalle(&t, &p.id).editable();
    editable.items[0].materiales[0].cantidad = 2_500;
    t.guardar_pedido(&editable).unwrap();
    assert_eq!(t.consumo_previsto(&p.id).unwrap()[0].cantidad, 500);
    confeccionar(&mut t, &p.id, Estado::EnConfeccion, "2026-03-05");
    assert_eq!(existencia(&t, &tela), 500);
    // El del ciclo 0 estaba tomado: el pedido sube al 1.
    assert_eq!(detalle(&t, &p.id).ciclo, 1);
    let nuevo = identificadores::consumo(&p.id, &linea, &tela, 1);
    assert_eq!(t.movimiento_stock(&nuevo).unwrap().unwrap().cantidad, -500);

    // Corregir un consumo también sube el ciclo.
    t.corregir_cantidad(&nuevo, 400, 0).unwrap();
    assert_eq!(detalle(&t, &p.id).ciclo, 2);
}

#[test]
fn volver_a_listo_anula_lo_recuperado_de_las_mismas_prendas() {
    let mut t = taller();
    let blusa = prenda(&mut t, "Blusa");
    t.cargar_inicial(&id(), &blusa, 2_000, 10_000, dia("2026-03-01"))
        .unwrap();
    let eva = clienta(&mut t, "Eva");
    let mut linea = item("Blusa", 12_000, vec![]);
    linea.prenda_id = Some(blusa.clone());
    let p = borrador(&eva, vec![linea]);
    t.guardar_pedido(&p).unwrap();
    for destino in [Estado::Confirmado, Estado::Listo, Estado::Entregado] {
        pasar(&mut t, &p.id, destino, "2026-03-02");
    }
    t.recuperar(&id(), &p.id, &blusa, 1_000, dia("2026-03-03"))
        .unwrap();
    pasar(&mut t, &p.id, Estado::Listo, "2026-03-04");
    assert_eq!(existencia(&t, &blusa), 2_000);
    assert_eq!(detalle(&t, &p.id).costo_materiales, 0);
}
