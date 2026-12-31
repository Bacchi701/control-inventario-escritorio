//! Usa la app como ella: abre diálogos, escribe en los campos y mira lo que muestra la
//! ventana, sobre una base real en una carpeta temporal.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod comun;

use comun::abrir;
use slint::{ComponentHandle, Model, SharedString};
use ventana::interfaz::*;

#[test]
fn un_mes_en_el_taller() {
    let p = abrir();
    let v = &p.v;
    let hoy = v.global::<Hoy>();
    assert!(hoy.get_primera_vez());
    p.foto("hoy-vacio");

    // --- Lo que ya tiene: 5 m de lino que costaron $20.000.
    hoy.invoke_accion("material".into());
    assert_eq!(v.get_d_titulo(), "Nuevo material");
    p.foto("nuevo-material");
    p.aceptar();
    assert_eq!(p.campo("nombre", 0).2.error, "Falta completar este dato");
    p.escribir("nombre", 0, "Lino crudo");
    p.escribir("hay", 0, "5");
    p.escribir("costo", 0, "20.000");
    assert_eq!(p.campo("costo", 0).2.ayuda, "= $20.000");
    p.aceptar_y_cerrar();
    assert_eq!(p.disponible("Lino crudo", 0), "5 m");
    p.foto("inventario");

    // --- Pedido por confeccionar: $50.000, con 2,5 m de lino.
    v.invoke_ir(1);
    p.pedido("nuevo");
    assert!(v.global::<Pedidos>().get_editando());
    p.elegir("clienta", 0, "Carolina Muñoz", "Carolina Muñoz");
    p.escribir("que", 0, "Vestido de lino");
    p.escribir("precio", 0, "50000");
    p.tocar("mas", 0);
    p.elegir("mat", 0, "lino", "Lino crudo");
    p.escribir("matc", 0, "2,5");
    assert_eq!(p.valor("anticipo", 0), "$25.000");
    // Borrar el anticipo no lo rellena solo; el sugerido vuelve con su botón.
    p.escribir("anticipo", 0, "");
    assert_eq!(p.valor("anticipo", 0), "");
    p.tocar("sugerido", 0);
    assert_eq!(p.valor("anticipo", 0), "$25.000");
    p.foto("editor");
    p.aceptar();
    assert!(
        !v.global::<Pedidos>().get_editando(),
        "aviso: {}",
        v.get_aviso()
    );
    let d = p.detalle();
    assert_eq!(
        (
            d.clienta.as_str(),
            d.paso,
            d.saldo.as_str(),
            d.marca_anticipo
        ),
        ("Carolina Muñoz", 1, "$50.000", 0)
    );
    assert_eq!(d.accion_principal, "Recibí el anticipo");
    assert_eq!(p.disponible("Lino crudo", 0), "2,5 m");
    v.invoke_ir(1);
    p.foto("pedido-confirmado");

    // --- Empezar sin anticipo avisa, pero no impide. Aquí se arrepiente.
    p.pedido("segunda");
    assert!(
        v.get_d_texto()
            .contains("todavía no paga el anticipo: faltan $25.000"),
        "{}",
        v.get_d_texto()
    );
    p.foto("sin-anticipo");
    v.global::<Formularios>().invoke_cerrar();
    assert_eq!(p.detalle().paso, 1);

    // --- Anticipo. Aceptar dos veces seguidas registra un solo pago.
    p.pedido("principal");
    assert_eq!(p.valor("importe", 0), "$25.000");
    p.aceptar_y_cerrar();
    p.aceptar();
    assert_eq!(
        (p.detalle().pagado.as_str(), p.detalle().marca_anticipo),
        ("$25.000", 1)
    );

    // Pagar de más se avisa en el mismo formulario.
    p.pedido("pagar");
    p.escribir("importe", 0, "30.000");
    assert!(p.campo("nota", 0).2.etiqueta.starts_with("Son $5.000 más"));
    v.global::<Formularios>().invoke_cerrar();

    // --- Confección: usó 3 m en vez de 2,5.
    p.pedido("principal");
    assert_eq!(p.valor("uso", 0), "2,5");
    p.escribir("uso", 0, "3");
    p.aceptar_y_cerrar();
    assert_eq!(p.detalle().paso, 2);
    assert_eq!(p.disponible("Lino crudo", 0), "2 m");
    v.invoke_ir(1);
    // Agrega otra prenda con el trabajo empezado: al terminar se pregunta por su material.
    p.pedido("editar");
    p.tocar("prenda", 0);
    p.escribir("que", 1, "Bolsillo");
    p.escribir("precio", 1, "0");
    p.tocar("mas", 1);
    p.elegir("mat", 1, "lino", "Lino crudo");
    p.escribir("matc", 1, "1");
    p.aceptar();
    let avisos = v.global::<Pedidos>().get_materiales();
    assert!(avisos.iter().any(|m| m.aviso == "Sin anotar lo usado"));
    p.pedido("principal");
    assert_eq!(p.valor("falta", 0), "1");
    p.foto("falta-anotar");
    p.escribir("falta", 0, "0,5");
    p.aceptar_y_cerrar();
    assert_eq!(p.disponible("Lino crudo", 0), "1,5 m");
    let h = v.global::<Inventario>();
    h.set_elegido(0);
    h.invoke_elegir(0);
    let extra = h
        .get_movimientos()
        .iter()
        .find(|m| m.derecha == "−0,5 m")
        .expect("consumo extra");
    h.invoke_deshacer(extra.id);
    p.aceptar_y_cerrar();
    assert_eq!(p.disponible("Lino crudo", 0), "2 m");
    v.invoke_ir(1);
    assert_eq!(p.detalle().paso, 3);
    assert_eq!(p.detalle().accion_principal, "Pagó todo");
    p.pedido("principal");
    p.aceptar_y_cerrar();
    p.pedido("principal");
    // Deshizo lo del bolsillo: al entregar se vuelve a preguntar, y 0 vale.
    p.escribir("falta", 0, "0");
    p.aceptar_y_cerrar();
    let d = p.detalle();
    assert_eq!(
        (d.paso, d.marca_pago, d.saldo_etiqueta.as_str()),
        (4, 1, "nada por cobrar")
    );
    p.foto("pedido-entregado");
    // 3 m a $4.000. Lo que ya tenía no es gasto.
    assert_eq!(p.dinero(), ("$38.000".into(), "$50.000".into()));

    // --- Compra, y deshacerla desde el aviso.
    hoy.invoke_accion("compra".into());
    p.elegir("material", 0, "lin", "Lino crudo");
    p.escribir("cantidad", 0, "3");
    p.escribir("costo", 0, "15000");
    assert_eq!(p.campo("costo", 0).2.ayuda, "= $15.000, a $5.000 por metro");
    p.foto("compra");
    p.aceptar_y_cerrar();
    assert_eq!(p.dinero().1, "$35.000");
    v.invoke_deshacer_ultimo();
    assert_eq!(p.dinero().1, "$50.000");
    assert_eq!(p.disponible("Lino crudo", 0), "2 m");

    // --- Prenda ya hecha: se vende del stock, sin anticipo.
    v.global::<Inventario>().set_tipo(1);
    v.global::<Inventario>().invoke_accion("nuevo".into());
    p.escribir("nombre", 0, "Blusa blanca");
    p.escribir("precio", 0, "30000");
    p.escribir("hay", 0, "2");
    p.escribir("costo", 0, "16000");
    p.aceptar_y_cerrar();
    v.global::<Clientas>().invoke_accion("nueva".into());
    p.escribir("nombre", 0, "Inés Peña");
    p.escribir("mv", 0, "92 cm");
    p.aceptar_y_cerrar();
    v.invoke_ir(3);
    p.foto("clientas");
    v.global::<Clientas>().invoke_accion("pedido".into());
    p.elegir("que", 0, "blusa", "Blusa blanca");
    assert_eq!(
        (p.valor("precio", 0), p.valor("anticipo", 0)),
        ("$30.000".into(), String::new())
    );
    p.foto("editor-prenda-hecha");
    // Completar la descripción no la convierte en prenda por confeccionar.
    p.escribir("que", 0, "Blusa blanca talla M");
    assert!(p.valor("anticipo", 0).is_empty());
    p.aceptar();
    let d = p.detalle();
    assert_eq!(
        (
            d.clienta.as_str(),
            d.marca_anticipo,
            d.accion_principal.as_str()
        ),
        ("Inés Peña", 2, "Está lista")
    );
    p.pedido("principal");
    // Entregar sin cobrar pide confirmación.
    p.pedido("segunda");
    assert!(
        v.get_d_texto().contains("todavía debe $30.000"),
        "{}",
        v.get_d_texto()
    );
    v.global::<Formularios>().invoke_cerrar();
    p.pedido("principal");
    p.aceptar_y_cerrar();
    p.pedido("principal");
    assert_eq!(p.disponible("Blusa blanca", 1), "1 unidad");
    assert_eq!(p.dinero(), ("$60.000".into(), "$80.000".into()));

    // Cambiar las prendas de un pedido entregado ofrece volver a Listo, no lo impide.
    v.invoke_ir(1);
    p.pedido("editar");
    p.escribir("cant", 0, "2");
    p.aceptar();
    assert_eq!(v.get_d_titulo(), "El pedido ya se entregó");
    p.foto("entregado-editar");
    p.aceptar_y_cerrar();
    assert!(!v.global::<Pedidos>().get_editando());
    assert_eq!(
        (p.detalle().paso, p.detalle().saldo.as_str()),
        (3, "$30.000")
    );
    p.pedido("editar");
    p.escribir("cant", 0, "1");
    p.aceptar();
    p.pedido("principal");
    assert_eq!(p.dinero(), ("$60.000".into(), "$80.000".into()));

    // --- Cancelar con material cortado y recuperar una parte.
    p.pedido("nuevo");
    p.elegir("clienta", 0, "ines", "Inés Peña");
    p.escribir("que", 0, "Falda");
    p.escribir("precio", 0, "20000");
    p.tocar("mas", 0);
    p.elegir("mat", 0, "lino", "Lino crudo");
    p.escribir("matc", 0, "1");
    p.escribir("pagado", 0, "10000");
    p.aceptar();
    p.pedido("principal");
    p.aceptar_y_cerrar();
    p.pedido("cancelar");
    assert!(
        v.get_d_texto().contains("Lo que ya cortaste, $4.000"),
        "{}",
        v.get_d_texto()
    );
    p.foto("cancelar");
    p.aceptar_y_cerrar();
    assert!(p.detalle().cancelado);
    p.pedido("recuperar");
    p.escribir("rec", 0, "2");
    p.aceptar();
    assert!(p.campo("rec", 0).2.error.contains("Solo se usaron 1 m"));
    p.escribir("rec", 0, "0,5");
    p.aceptar_y_cerrar();
    assert_eq!(p.disponible("Lino crudo", 0), "1,5 m");
    // +10.000 retenidos − 2.000 de tela perdida.
    assert_eq!(p.dinero(), ("$68.000".into(), "$90.000".into()));
    p.foto("dinero");
    v.invoke_ir(5);
    let h = v.global::<Historial>();
    assert!(
        h.get_sucesos()
            .iter()
            .any(|s| s.titulo == "Pago de Inés Peña")
    );
    p.foto("historial");

    // --- Salir de un pedido a medio escribir pregunta; volver lo conserva.
    v.invoke_ir(1);
    p.pedido("nuevo");
    p.escribir("que", 0, "Abrigo");
    v.invoke_ir(0);
    v.invoke_ir(1);
    assert_eq!(p.valor("que", 0), "Abrigo");
    v.global::<Formularios>().invoke_cerrar();
    assert_eq!(v.get_d_titulo(), "¿Salir sin guardar?");
    p.aceptar();
    assert!(!v.global::<Pedidos>().get_editando());

    // --- Copia con contraseña, un gasto de más y recuperar.
    *p.archivo.borrow_mut() = Some(p.dir.path().join("mia.taller"));
    let a = v.global::<Ajustes>();
    a.invoke_accion("exportar".into());
    p.escribir("una", 0, "aguja e hilo");
    p.escribir("dos", 0, "aguja e hilo");
    p.aceptar();
    p.esperar();
    assert!(
        v.get_aviso().starts_with("Copia guardada"),
        "{}",
        v.get_aviso()
    );
    hoy.invoke_accion("gasto".into());
    p.escribir("importe", 0, "5000");
    p.escribir("nota", 0, "Luz");
    p.aceptar_y_cerrar();
    assert_eq!(p.dinero(), ("$63.000".into(), "$85.000".into()));
    for (clave, aviso, caja) in [
        ("otra clave", "La contraseña no es esa", "$85.000"),
        ("aguja e hilo", "Datos recuperados", "$90.000"),
    ] {
        a.invoke_accion("importar".into());
        p.escribir("clave", 0, clave);
        p.aceptar();
        p.esperar();
        assert!(v.get_aviso().starts_with(aviso), "{}", v.get_aviso());
        assert_eq!(p.dinero().1, caja);
    }
    *p.archivo.borrow_mut() = Some(p.dir.path().join("pedidos.csv"));
    a.invoke_accion("csv".into());
    p.aceptar_y_cerrar();
    assert!(
        std::fs::read_to_string(p.dir.path().join("pedidos.csv"))
            .unwrap()
            .contains("Carolina Muñoz")
    );
    p.app.copia_diaria();
    v.invoke_ir(6);
    assert!(a.get_ultima_copia().contains("de hoy"));
    p.foto("ajustes");
    v.invoke_ir(0);
    p.foto("hoy");
    let _: SharedString = v.get_aviso();
}
