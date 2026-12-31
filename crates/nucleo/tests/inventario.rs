//! Artículos, compras, conteos, mermas, producción, ventas y modelos.

#[path = "comun/taller.rs"]
mod ayudas;

use ayudas::*;
use nucleo::Error;
use nucleo::repos::*;

#[test]
fn el_costo_sigue_las_compras_mas_recientes_que_cubren_la_existencia() {
    let mut t = taller();
    let tela = material(&mut t, "Tela");
    comprar(&mut t, &tela, 10_000, 10_000, "2026-01-10");
    comprar(&mut t, &tela, 10_000, 20_000, "2026-02-10");
    let clave = id();
    t.merma(&clave, &tela, 5_000, dia("2026-02-11"), "se manchó")
        .unwrap();
    assert_eq!(existencia(&t, &tela), 15_000);
    assert_eq!(t.costo_de(&tela, 1_000).unwrap(), 1_667);
    let merma = &t.movimientos_articulo(&tela).unwrap()[0];
    assert_eq!(
        (merma.tipo, merma.cantidad, merma.costo),
        (TipoStock::Merma, -5_000, 7_500)
    );
}

#[test]
fn repetir_la_clave_no_duplica() {
    let mut t = taller();
    let tela = material(&mut t, "Tela");
    let falda = prenda(&mut t, "Falda");
    let (c, i, m, p, v) = (id(), id(), id(), id(), id());
    let usado = [CantidadArticulo {
        articulo_id: tela.clone(),
        cantidad: 1_000,
    }];
    for _ in 0..2 {
        t.cargar_inicial(&i, &tela, 5_000, 5_000, dia("2026-03-01"))
            .unwrap();
        t.comprar(&c, &tela, 2_000, 4_000, dia("2026-03-01"), "")
            .unwrap();
        t.merma(&m, &tela, 500, dia("2026-03-02"), "").unwrap();
        t.producir(&p, &falda, 1_000, &usado, dia("2026-03-03"))
            .unwrap();
        t.vender(&v, &falda, 1_000, 8_000, dia("2026-03-04"), "")
            .unwrap();
    }
    assert_eq!(existencia(&t, &tela), 5_500);
    assert_eq!(existencia(&t, &falda), 0);
    assert_eq!(t.movimientos_articulo(&tela).unwrap().len(), 4);
    assert_eq!(marzo(&t).caja, 4_000);
}

#[test]
fn contar_ajusta_por_la_diferencia() {
    let mut t = taller();
    let tela = material(&mut t, "Tela");
    t.cargar_inicial(&id(), &tela, 10_000, 10_000, dia("2026-03-01"))
        .unwrap();
    let clave = id();
    for _ in 0..2 {
        t.contar(&clave, &tela, 8_000, dia("2026-03-02"), "")
            .unwrap();
    }
    assert_eq!(existencia(&t, &tela), 8_000);
    t.contar(&id(), &tela, 9_000, dia("2026-03-03"), "")
        .unwrap();
    // Contar lo que ya había no anota nada.
    t.contar(&id(), &tela, 9_000, dia("2026-03-04"), "")
        .unwrap();
    assert_eq!(t.movimientos_articulo(&tela).unwrap().len(), 3);
    let r = marzo(&t);
    assert_eq!(r.datos.ajustes, -1_000);
    assert_eq!((r.ganancia, r.caja), (-1_000, 0));
}

#[test]
fn producir_y_vender_una_prenda() {
    let mut t = taller();
    let tela = material(&mut t, "Tela");
    let hilo = material(&mut t, "Hilo");
    let falda = prenda(&mut t, "Falda");
    comprar(&mut t, &tela, 2_000, 4_000, "2026-03-01");
    comprar(&mut t, &hilo, 1_000, 1_000, "2026-03-01");
    let usado = [
        CantidadArticulo {
            articulo_id: tela.clone(),
            cantidad: 1_500,
        },
        CantidadArticulo {
            articulo_id: hilo.clone(),
            cantidad: 500,
        },
    ];
    t.producir(&id(), &falda, 2_000, &usado, dia("2026-03-02"))
        .unwrap();
    assert_eq!(existencia(&t, &tela), 500);
    assert_eq!(existencia(&t, &falda), 2_000);
    assert_eq!(t.movimientos_articulo(&falda).unwrap()[0].costo, 3_500);
    t.vender(&id(), &falda, 1_000, 8_000, dia("2026-03-05"), "feria")
        .unwrap();
    let r = marzo(&t);
    assert_eq!((r.datos.ventas, r.datos.costo_ventas), (8_000, 1_750));
    assert_eq!((r.ganancia, r.caja), (6_250, 3_000));
    assert_eq!((r.desglose.ventas, r.desglose.compras), (8_000, 5_000));
}

#[test]
fn deshacer_una_compra_anula_stock_y_dinero_una_sola_vez() {
    let mut t = taller();
    let tela = material(&mut t, "Tela");
    let compra = comprar(&mut t, &tela, 3_000, 9_000, "2026-03-01");
    assert_eq!(marzo(&t).caja, -9_000);
    t.deshacer(&compra).unwrap();
    assert_eq!((existencia(&t, &tela), marzo(&t).caja), (0, 0));
    let antes = t.historial(50, 0).unwrap();
    t.deshacer(&compra).unwrap();
    assert_eq!(t.historial(50, 0).unwrap(), antes);
    assert_eq!((existencia(&t, &tela), marzo(&t).caja), (0, 0));
}

#[test]
fn corregir_dos_veces_un_movimiento() {
    let mut t = taller();
    let tela = material(&mut t, "Tela");
    let compra = comprar(&mut t, &tela, 3_000, 9_000, "2026-03-01");
    // Se anotó mal la cantidad y el total.
    t.corregir_cantidad(&compra, 2_000, 8_000).unwrap();
    t.corregir_cantidad(&compra, 2_000, 8_000).unwrap(); // doble clic
    assert_eq!((existencia(&t, &tela), marzo(&t).caja), (2_000, -8_000));
    let dinero = t
        .movimientos_dinero(dia("2026-03-01"), dia("2026-03-31"))
        .unwrap();
    assert_eq!(dinero.len(), 1);
    // Segunda corrección, ahora desde el dinero: el costo de la compra la sigue.
    t.corregir_importe(&dinero[0].id, 7_000).unwrap();
    assert_eq!((existencia(&t, &tela), marzo(&t).caja), (2_000, -7_000));
    let movs = t.movimientos_articulo(&tela).unwrap();
    assert_eq!(movs.len(), 1);
    assert_eq!((movs[0].cantidad, movs[0].costo), (2_000, 7_000));
    assert_eq!(movs[0].grupo_id, compra);
    assert_eq!(
        t.movimiento_stock(&movs[0].id).unwrap().as_ref(),
        Some(&movs[0])
    );
    assert_eq!(t.movimiento_stock(&compra).unwrap(), None); // anulado
    assert_eq!(t.movimiento_dinero("no existe").unwrap(), None);
    t.deshacer(&compra).unwrap();
    assert_eq!((existencia(&t, &tela), marzo(&t).caja), (0, 0));
}

#[test]
fn lo_que_no_se_puede_corregir_es_un_error() {
    let mut t = taller();
    let tela = material(&mut t, "Tela");
    let falda = prenda(&mut t, "Falda");
    let carga = id();
    t.cargar_inicial(&carga, &tela, 2_000, 2_000, dia("2026-03-01"))
        .unwrap();
    let produccion = id();
    let usado = [CantidadArticulo {
        articulo_id: tela.clone(),
        cantidad: 1_000,
    }];
    t.producir(&produccion, &falda, 1_000, &usado, dia("2026-03-02"))
        .unwrap();
    assert!(matches!(
        t.corregir_cantidad(&produccion, 2_000, 0),
        Err(Error::DatoInvalido(_))
    ));
    // Un movimiento de stock no tiene importe que corregir.
    assert!(matches!(
        t.corregir_importe(&carga, 500),
        Err(Error::NoExiste(_))
    ));
    assert!(matches!(
        t.corregir_cantidad("no existe", 1, 0),
        Err(Error::NoExiste(_))
    ));
}

#[test]
fn gastar_y_el_historial_por_paginas() {
    let mut t = taller();
    let tela = material(&mut t, "Tela");
    comprar(&mut t, &tela, 1_000, 1_000, "2026-03-01");
    let gasto = id();
    for _ in 0..2 {
        t.gastar(&gasto, 2_500, dia("2026-03-09"), "agujas")
            .unwrap();
    }
    let r = marzo(&t);
    assert_eq!(
        (r.datos.gastos, r.ganancia, r.caja),
        (2_500, -2_500, -3_500)
    );
    let primera = t.historial(1, 0).unwrap();
    assert_eq!(primera.len(), 1);
    assert_eq!(primera[0].grupo_id, gasto);
    assert_eq!(primera[0].dinero[0].nota, "agujas");
    let segunda = t.historial(1, 1).unwrap();
    assert_eq!((segunda[0].stock.len(), segunda[0].dinero.len()), (1, 1));
    assert!(t.historial(1, 2).unwrap().is_empty());
}

#[test]
fn datos_que_no_sirven_se_rechazan() {
    let mut t = taller();
    let tela = material(&mut t, "Tela");
    for resultado in [
        t.comprar(&id(), &tela, 0, 100, dia("2026-03-01"), ""),
        t.comprar(&id(), &tela, 1_000, -1, dia("2026-03-01"), ""),
        t.merma(&id(), &tela, -5, dia("2026-03-01"), ""),
        t.gastar(&id(), 0, dia("2026-03-01"), ""),
    ] {
        assert!(matches!(resultado, Err(Error::DatoInvalido(_))));
    }
    assert!(matches!(
        t.merma(&id(), "no existe", 5, dia("2026-03-01"), ""),
        Err(Error::NoExiste(_))
    ));
    assert!(t.historial(10, 0).unwrap().is_empty());
}

#[test]
fn lista_de_articulos_y_busqueda() {
    let mut t = taller();
    let algodon = material(&mut t, "Algodón azul");
    material(&mut t, "Lino");
    prenda(&mut t, "Blusa de algodón");
    let nombres = |t: &nucleo::Taller, tipo, archivados, buscar| -> Vec<String> {
        t.articulos(tipo, archivados, buscar)
            .unwrap()
            .into_iter()
            .map(|a| a.nombre)
            .collect()
    };
    assert_eq!(
        nombres(&t, None, false, "ALGODON"),
        ["Algodón azul", "Blusa de algodón"]
    );
    assert_eq!(
        nombres(&t, Some(TipoArticulo::Material), false, ""),
        ["Algodón azul", "Lino"]
    );
    let mut a = ArticuloEditable {
        id: algodon,
        nombre: "Algodón azul".into(),
        tipo: TipoArticulo::Material,
        unidad: "m".into(),
        minimo: 0,
        precio_venta: 0,
        archivado: true,
    };
    t.guardar_articulo(&a).unwrap();
    assert_eq!(nombres(&t, None, false, "algod"), ["Blusa de algodón"]);
    assert_eq!(nombres(&t, None, true, "algod").len(), 2);
    a.unidad = "litro".into();
    assert!(matches!(
        t.guardar_articulo(&a),
        Err(Error::DatoInvalido(_))
    ));
}

#[test]
fn guardar_un_modelo_y_quitar_un_material() {
    let mut t = taller();
    let tela = material(&mut t, "Tela");
    let hilo = material(&mut t, "Hilo");
    comprar(&mut t, &tela, 2_000, 6_000, "2026-03-01");
    let linea = |articulo_id: &str, cantidad| MaterialModeloEditable {
        id: id(),
        articulo_id: articulo_id.into(),
        cantidad,
    };
    let mut m = ModeloEditable {
        id: id(),
        nombre: "Falda".into(),
        minutos: 90,
        precio: 18_000,
        archivado: false,
        materiales: vec![linea(&tela, 1_500), linea(&hilo, 100)],
    };
    t.guardar_modelo(&m).unwrap();
    m.materiales.pop();
    t.guardar_modelo(&m).unwrap();
    let modelo = t.modelo(&m.id).unwrap().unwrap();
    assert_eq!((modelo.minutos, modelo.precio), (90, 18_000));
    assert_eq!(modelo.materiales.len(), 1);
    assert_eq!(modelo.materiales[0].nombre, "Tela");
    assert_eq!(modelo.materiales[0].cantidad, 1_500);
    assert_eq!(t.modelos(false).unwrap(), [modelo]);
    let usado = [CantidadArticulo {
        articulo_id: tela,
        cantidad: 1_500,
    }];
    assert_eq!(t.costo_materiales(&usado).unwrap(), 4_500);
}

#[test]
fn los_ajustes_tienen_valores_al_empezar() {
    let mut t = taller();
    let mut a = t.ajustes().unwrap();
    assert_eq!(
        (a.valor_hora, a.margen, a.anticipo_pct, a.dias_aviso),
        (0, 30, 50, 3)
    );
    a.valor_hora = 4_000;
    t.guardar_ajustes(&a).unwrap();
    assert_eq!(t.ajustes().unwrap(), a);
}

#[test]
fn la_enie_se_busca_como_n_y_se_ordena_despues_de_la_n() {
    let mut t = taller();
    for nombre in ["Ñandutí", "Organza", "Nylon", "Nzinga"] {
        material(&mut t, nombre);
    }
    let nombres = |buscar| -> Vec<String> {
        t.articulos(None, false, buscar)
            .unwrap()
            .into_iter()
            .map(|a| a.nombre)
            .collect()
    };
    assert_eq!(nombres(""), ["Nylon", "Nzinga", "Ñandutí", "Organza"]);
    assert_eq!(nombres("nanduti"), ["Ñandutí"]);
    assert_eq!(nombres("ñan"), ["Ñandutí"]);
}
