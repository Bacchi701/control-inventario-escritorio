//! Mezcla de tres vías: lo que ella cambió en un formulario gana; lo que no tocó queda como
//! está ahora en los datos, que pudo llegar desde el celular.

use nucleo::repos::{ItemEditable, MaterialEditable, PedidoEditable};

/// `original`: lo que mostraba el formulario al abrirlo. `mio`: lo que dice al guardar.
/// `actual`: lo que hay ahora en los datos.
pub fn campo<T: PartialEq>(original: &T, mio: T, actual: T) -> T {
    if mio == *original { actual } else { mio }
}

/// Filas con `id`: las de ella en su orden y, al final, las que llegaron. Una quitada en un
/// lado se quita, salvo que ella la haya cambiado.
fn filas<T: Clone + PartialEq>(
    original: &[T],
    mio: &[T],
    actual: &[T],
    id: impl Fn(&T) -> &str,
    juntar: impl Fn(&T, &T, &T) -> T,
) -> Vec<T> {
    let buscar = |lista: &[T], buscado: &str| lista.iter().find(|x| id(x) == buscado).cloned();
    let mut salida: Vec<T> = mio
        .iter()
        .filter_map(|m| match (buscar(original, id(m)), buscar(actual, id(m))) {
            (Some(o), Some(a)) => Some(juntar(&o, m, &a)),
            // La quitaron allá: vuelve solo si ella la cambió.
            (Some(o), None) => (*m != o).then(|| m.clone()),
            (None, _) => Some(m.clone()),
        })
        .collect();
    salida.extend(
        actual
            .iter()
            .filter(|a| buscar(original, id(a)).is_none() && buscar(mio, id(a)).is_none())
            .cloned(),
    );
    salida
}

fn material(o: &MaterialEditable, m: &MaterialEditable, a: &MaterialEditable) -> MaterialEditable {
    MaterialEditable {
        id: m.id.clone(),
        articulo_id: campo(&o.articulo_id, m.articulo_id.clone(), a.articulo_id.clone()),
        cantidad: campo(&o.cantidad, m.cantidad, a.cantidad),
        aporta_clienta: campo(&o.aporta_clienta, m.aporta_clienta, a.aporta_clienta),
    }
}

fn item(o: &ItemEditable, m: &ItemEditable, a: &ItemEditable) -> ItemEditable {
    ItemEditable {
        id: m.id.clone(),
        descripcion: campo(&o.descripcion, m.descripcion.clone(), a.descripcion.clone()),
        modelo_id: campo(&o.modelo_id, m.modelo_id.clone(), a.modelo_id.clone()),
        prenda_id: campo(&o.prenda_id, m.prenda_id.clone(), a.prenda_id.clone()),
        cantidad: campo(&o.cantidad, m.cantidad, a.cantidad),
        precio_unitario: campo(&o.precio_unitario, m.precio_unitario, a.precio_unitario),
        minutos: campo(&o.minutos, m.minutos, a.minutos),
        materiales: filas(
            &o.materiales,
            &m.materiales,
            &a.materiales,
            |x| &x.id,
            material,
        ),
    }
}

pub fn pedido(
    original: &PedidoEditable,
    mio: &PedidoEditable,
    actual: &PedidoEditable,
) -> PedidoEditable {
    PedidoEditable {
        id: mio.id.clone(),
        clienta_id: campo(
            &original.clienta_id,
            mio.clienta_id.clone(),
            actual.clienta_id.clone(),
        ),
        anticipo: campo(&original.anticipo, mio.anticipo, actual.anticipo),
        entrega: campo(&original.entrega, mio.entrega, actual.entrega),
        notas: campo(&original.notas, mio.notas.clone(), actual.notas.clone()),
        items: filas(&original.items, &mio.items, &actual.items, |x| &x.id, item),
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use nucleo::repos::{ItemEditable, MaterialEditable};

    fn item(id: &str, descripcion: &str, precio: i64) -> ItemEditable {
        ItemEditable {
            id: id.into(),
            descripcion: descripcion.into(),
            cantidad: 1,
            precio_unitario: precio,
            ..Default::default()
        }
    }

    fn de(items: Vec<ItemEditable>, notas: &str, anticipo: i64) -> PedidoEditable {
        PedidoEditable {
            id: "p".into(),
            clienta_id: "c".into(),
            anticipo,
            notas: notas.into(),
            items,
            ..Default::default()
        }
    }

    #[test]
    fn un_campo_que_no_toco_queda_como_esta_ahora() {
        assert_eq!(campo(&1, 1, 2), 2);
        assert_eq!(campo(&1, 3, 2), 3);
        assert_eq!(campo(&1, 1, 1), 1);
    }

    #[test]
    fn se_juntan_los_cambios_de_los_dos_lados() {
        let original = de(
            vec![item("a", "Falda", 100), item("b", "Blusa", 200)],
            "",
            0,
        );
        // Ella cambia la nota y el precio de la falda, y agrega un pantalón.
        let mio = de(
            vec![
                item("a", "Falda", 150),
                item("b", "Blusa", 200),
                item("m", "Pantalón", 300),
            ],
            "urgente",
            0,
        );
        // En el celular cambiaron la blusa y el anticipo, y agregaron un chaleco.
        let actual = de(
            vec![
                item("a", "Falda", 100),
                item("b", "Blusa de seda", 250),
                item("c", "Chaleco", 400),
            ],
            "",
            50,
        );
        assert_eq!(
            pedido(&original, &mio, &actual),
            de(
                vec![
                    item("a", "Falda", 150),
                    item("b", "Blusa de seda", 250),
                    item("m", "Pantalón", 300),
                    item("c", "Chaleco", 400),
                ],
                "urgente",
                50,
            )
        );
    }

    #[test]
    fn lo_quitado_en_un_lado_se_quita_salvo_que_el_otro_lo_haya_cambiado() {
        let original = de(
            vec![
                item("a", "A", 1),
                item("b", "B", 1),
                item("c", "C", 1),
                item("d", "D", 1),
            ],
            "",
            0,
        );
        // Ella quitó `a` y `b`, y cambió `d`. En el celular quitaron `c` y `d`, y cambiaron `b`.
        let mio = de(vec![item("c", "C", 1), item("d", "D", 9)], "", 0);
        let actual = de(vec![item("a", "A", 1), item("b", "B", 5)], "", 0);
        let ids: Vec<String> = pedido(&original, &mio, &actual)
            .items
            .into_iter()
            .map(|i| i.id)
            .collect();
        // `b`: ella lo quitó, así que se quita. `d`: ella lo cambió, así que vuelve.
        assert_eq!(ids, ["d"]);
    }

    #[test]
    fn los_materiales_se_mezclan_igual() {
        let material = |id: &str, cantidad| MaterialEditable {
            id: id.into(),
            articulo_id: "tela".into(),
            cantidad,
            aporta_clienta: false,
        };
        let con = |materiales| {
            let mut i = item("a", "Falda", 1);
            i.materiales = materiales;
            de(vec![i], "", 0)
        };
        let original = con(vec![material("x", 1), material("y", 1)]);
        let mio = con(vec![material("x", 2), material("y", 1)]);
        let actual = con(vec![material("x", 1), material("y", 3), material("z", 1)]);
        assert_eq!(
            pedido(&original, &mio, &actual),
            con(vec![material("x", 2), material("y", 3), material("z", 1)])
        );
    }
}
