//! Un taller en memoria con ayudas cortas para las pruebas de los repositorios.

#![allow(dead_code)]

use chrono::NaiveDate;
use nucleo::Taller;
use nucleo::calculo::Estado;
use nucleo::identificadores;
use nucleo::repos::*;

pub fn dia(texto: &str) -> NaiveDate {
    texto.parse().unwrap()
}

pub fn id() -> String {
    identificadores::nuevo()
}

pub fn taller() -> Taller {
    Taller::en_memoria().unwrap()
}

pub fn clienta(t: &mut Taller, nombre: &str) -> String {
    let c = Clienta {
        id: id(),
        nombre: nombre.into(),
        ..Clienta::default()
    };
    t.guardar_clienta(&c).unwrap();
    c.id
}

pub fn articulo(t: &mut Taller, nombre: &str, tipo: TipoArticulo, minimo: i64) -> String {
    let a = ArticuloEditable {
        id: id(),
        nombre: nombre.into(),
        tipo,
        unidad: if tipo == TipoArticulo::Material {
            "m".into()
        } else {
            "unidad".into()
        },
        minimo,
        precio_venta: 0,
        archivado: false,
    };
    t.guardar_articulo(&a).unwrap();
    a.id
}

pub fn material(t: &mut Taller, nombre: &str) -> String {
    articulo(t, nombre, TipoArticulo::Material, 0)
}

pub fn prenda(t: &mut Taller, nombre: &str) -> String {
    articulo(t, nombre, TipoArticulo::Prenda, 0)
}

pub fn comprar(t: &mut Taller, art: &str, cantidad: i64, costo: i64, fecha: &str) -> String {
    let clave = id();
    t.comprar(&clave, art, cantidad, costo, dia(fecha), "")
        .unwrap();
    clave
}

pub fn material_de(articulo_id: &str, cantidad: i64) -> MaterialEditable {
    MaterialEditable {
        id: id(),
        articulo_id: articulo_id.into(),
        cantidad,
        aporta_clienta: false,
    }
}

pub fn item(descripcion: &str, precio: i64, materiales: Vec<MaterialEditable>) -> ItemEditable {
    ItemEditable {
        id: id(),
        descripcion: descripcion.into(),
        modelo_id: None,
        prenda_id: None,
        cantidad: 1,
        precio_unitario: precio,
        minutos: 0,
        materiales,
    }
}

pub fn borrador(clienta_id: &str, items: Vec<ItemEditable>) -> PedidoEditable {
    PedidoEditable {
        id: id(),
        clienta_id: clienta_id.into(),
        anticipo: 0,
        entrega: None,
        notas: String::new(),
        items,
    }
}

pub fn pasar(t: &mut Taller, pedido: &str, destino: Estado, fecha: &str) {
    t.cambiar_estado(pedido, destino, &[], false, dia(fecha))
        .unwrap();
}

/// Pasa de estado registrando lo que la app propone consumir.
pub fn confeccionar(t: &mut Taller, pedido: &str, destino: Estado, fecha: &str) {
    let consumo: Vec<ConsumoReal> = t
        .consumo_previsto(pedido)
        .unwrap()
        .into_iter()
        .map(|c| ConsumoReal {
            item_id: c.item_id,
            articulo_id: c.articulo_id,
            cantidad: c.cantidad,
        })
        .collect();
    t.cambiar_estado(pedido, destino, &consumo, false, dia(fecha))
        .unwrap();
}

pub fn existencia(t: &Taller, art: &str) -> i64 {
    t.articulo(art).unwrap().unwrap().existencia
}

pub fn disponible(t: &Taller, art: &str) -> i64 {
    t.articulo(art).unwrap().unwrap().disponible
}

pub fn detalle(t: &Taller, pedido: &str) -> PedidoDetalle {
    t.detalle_pedido(pedido).unwrap().unwrap()
}

pub fn marzo(t: &Taller) -> ResumenDinero {
    t.resumen_dinero(dia("2026-03-01"), dia("2026-03-31"))
        .unwrap()
}
