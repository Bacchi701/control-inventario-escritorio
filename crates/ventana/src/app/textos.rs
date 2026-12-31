//! Todos los textos que dependen de los datos. Funciones puras, con pruebas.

use chrono::{Datelike, NaiveDate, NaiveDateTime};
use nucleo::Error;
use nucleo::calculo::{Estado, MarcaAnticipo};
use nucleo::formato::{cantidad, fecha_cercana, pesos};
use nucleo::repos::{
    ArticuloResumen, MovimientoDinero, MovimientoStock, PedidoResumen, TipoDinero, TipoStock,
};
use nucleo::sincronizacion::{Fallo, Rechazo, Reemplazo, Relevo, Resultado};

const MESES: [&str; 12] = [
    "enero",
    "febrero",
    "marzo",
    "abril",
    "mayo",
    "junio",
    "julio",
    "agosto",
    "septiembre",
    "octubre",
    "noviembre",
    "diciembre",
];
const DIAS: [&str; 7] = [
    "lunes",
    "martes",
    "miércoles",
    "jueves",
    "viernes",
    "sábado",
    "domingo",
];

fn mayuscula(t: &str) -> String {
    let mut c = t.chars();
    c.next()
        .map_or_else(String::new, |p| p.to_uppercase().chain(c).collect())
}
/// `Diciembre 2026`.
pub fn mes(f: NaiveDate) -> String {
    format!("{} {}", mayuscula(MESES[f.month0() as usize]), f.year())
}
/// `Jueves 24 de diciembre`, con el año si no es el actual.
pub fn dia_largo(f: NaiveDate, hoy: NaiveDate) -> String {
    let dia = DIAS[f.weekday().num_days_from_monday() as usize];
    let anio = if f.year() == hoy.year() {
        String::new()
    } else {
        format!(" de {}", f.year())
    };
    format!(
        "{} {} de {}{anio}",
        mayuscula(dia),
        f.day(),
        MESES[f.month0() as usize]
    )
}
/// `24 dic`, con el año si no es el actual.
pub fn dia_corto(f: NaiveDate, hoy: NaiveDate) -> String {
    let mes: String = MESES[f.month0() as usize].chars().take(3).collect();
    let anio = if f.year() == hoy.year() {
        String::new()
    } else {
        format!(" {}", f.year())
    };
    format!("{} {mes}{anio}", f.day())
}

/// `1.284`.
pub fn numero(n: i64) -> String {
    cantidad(n.saturating_mul(1000), "")
}
/// `1 pedido abierto`, `3 pedidos abiertos`.
pub fn plural(n: i64, uno: &str, varios: &str) -> String {
    let cuantos = numero(n);
    format!("{cuantos} {}", if n == 1 { uno } else { varios })
}
/// Une como se dice al hablar: `Ana, Paula y Eva`; `María e Inés`.
pub fn enumerar(nombres: &[String]) -> String {
    match nombres {
        [] => String::new(),
        [uno] => uno.clone(),
        [antes @ .., ultimo] => {
            let u = ultimo.to_lowercase();
            let suena_i = u.starts_with('i')
                || u.starts_with('í')
                || (u.starts_with("hi") && !u.starts_with("hie"));
            format!(
                "{} {} {ultimo}",
                antes.join(", "),
                if suena_i { "e" } else { "y" }
            )
        }
    }
}
/// `4 h 30 min`.
pub fn duracion(minutos: i64) -> String {
    match (minutos / 60, minutos % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{} h", numero(h)),
        (h, m) => format!("{} h {m} min", numero(h)),
    }
}

/// Unidad como se lee después de un número en milésimas: `8 conos`, `1 cono`, `1,5 m`.
pub fn con_unidad(milesimas: i64, unidad: &str) -> String {
    let plural = match unidad {
        "unidad" => "unidades",
        "rollo" => "rollos",
        "cono" => "conos",
        otra => otra,
    };
    // El signo menos de verdad, no un guion.
    let texto = cantidad(
        milesimas,
        if milesimas.abs() == 1000 {
            unidad
        } else {
            plural
        },
    );
    texto.replacen('-', "−", 1)
}
/// Lo que queda libre, sin mostrar números negativos.
pub fn disponible(milesimas: i64, unidad: &str) -> String {
    if milesimas > 0 {
        format!("Disponible {}", con_unidad(milesimas, unidad))
    } else {
        "Nada disponible".into()
    }
}
/// `metro`, `cono`: para decir "a $500 por metro".
pub fn una_unidad(unidad: &str) -> &'static str {
    match unidad {
        "m" => "metro",
        "cm" => "centímetro",
        "kg" => "kilo",
        "g" => "gramo",
        "rollo" => "rollo",
        "cono" => "cono",
        _ => "unidad",
    }
}
/// Para comparar nombres en listas cortas que ya están en memoria.
pub fn sin_tildes(t: &str) -> String {
    t.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' => 'a',
            'é' => 'e',
            'í' => 'i',
            'ó' => 'o',
            'ú' | 'ü' => 'u',
            'ñ' => 'n',
            c => c,
        })
        .collect()
}
pub fn nombre_unidad(unidad: &str) -> &'static str {
    match unidad {
        "m" => "metros",
        "cm" => "centímetros",
        "kg" => "kilos",
        "g" => "gramos",
        "rollo" => "rollos",
        "cono" => "conos",
        _ => "unidades",
    }
}
/// Con signo siempre: `+3 m`, `−1,3 m`.
pub fn con_signo(milesimas: i64, unidad: &str) -> String {
    let signo = if milesimas < 0 { '−' } else { '+' };
    format!("{signo}{}", con_unidad(milesimas.saturating_abs(), unidad))
}
/// `$1.500` o `−$1.500`, con el signo menos de verdad.
pub fn dinero(importe: i64) -> String {
    pesos(importe).replacen('-', "−", 1)
}

pub fn estado(e: Estado) -> &'static str {
    match e {
        Estado::Presupuesto => "Presupuesto",
        Estado::Confirmado => "Confirmado",
        Estado::EnConfeccion => "En confección",
        Estado::Listo => "Listo",
        Estado::Entregado => "Entregado",
        Estado::Cancelado => "Cancelado",
    }
}
/// Avance en la cinta. -1 si está cancelado.
pub fn paso(e: Estado) -> i32 {
    match e {
        Estado::Cancelado => -1,
        Estado::Presupuesto => 0,
        Estado::Confirmado => 1,
        Estado::EnConfeccion => 2,
        Estado::Listo => 3,
        Estado::Entregado => 4,
    }
}
/// Lo que lee el lector de pantalla en vez de la cinta.
pub fn descripcion_paso(e: Estado) -> String {
    match paso(e) {
        -1 => "Pedido cancelado".into(),
        0 => "Presupuesto, sin confirmar".into(),
        n => format!("{}, paso {n} de 4", estado(e)),
    }
}

/// Lo que más importa de un pedido, en pocas palabras. Vacío si no hay nada pendiente.
pub fn aviso_pedido(p: &PedidoResumen) -> &'static str {
    if p.revisar {
        "Revisar"
    } else if matches!(p.estado, Estado::Presupuesto) {
        // No es urgente: va en el apoyo, sin color de alerta.
        ""
    } else if matches!(p.estado, Estado::Cancelado | Estado::Entregado) && p.marcas.saldo <= 0 {
        ""
    } else if p.marcas.anticipo == MarcaAnticipo::Pendiente
        && !matches!(p.estado, Estado::Cancelado)
    {
        "Falta anticipo"
    } else if matches!(p.estado, Estado::Listo | Estado::Entregado) && p.marcas.saldo > 0 {
        "Falta cobrar"
    } else {
        ""
    }
}
/// Descripción y entrega: `Vestido de lino, atrasado 2 días`.
pub fn apoyo_pedido(p: &PedidoResumen, hoy: NaiveDate) -> String {
    let cuando = match (p.estado, p.fecha_cierre, p.entrega) {
        (Estado::Entregado, Some(f), _) => format!("entregado {}", dia_corto(f, hoy)),
        (Estado::Cancelado, Some(f), _) => format!("cancelado {}", dia_corto(f, hoy)),
        // Lista a tiempo o no, ya no está atrasada: falta que la retiren.
        (Estado::Listo, _, Some(f)) if f < hoy => format!("para el {}", dia_corto(f, hoy)),
        (_, _, Some(f)) => fecha_cercana(f, hoy),
        _ => "sin fecha".into(),
    };
    let mut partes = Vec::new();
    if p.estado == Estado::Presupuesto {
        partes.push("Presupuesto");
    }
    if !p.descripcion.is_empty() {
        partes.push(&p.descripcion);
    }
    partes.push(&cuando);
    mayuscula(&partes.join(", "))
}
pub fn apoyo_articulo(a: &ArticuloResumen) -> String {
    if a.reservado == 0 {
        return "Nada reservado".into();
    }
    let hay = con_unidad(a.existencia, &a.unidad);
    let reservado = con_unidad(a.reservado, &a.unidad);
    format!("Hay {hay}, {reservado} en pedidos")
}

pub fn titulo_stock(m: &MovimientoStock) -> String {
    let de = |t: &str| match &m.clienta {
        Some(c) => format!("{t} {c}"),
        None => t
            .trim_end_matches(" de")
            .trim_end_matches(" en")
            .to_string(),
    };
    match m.tipo {
        TipoStock::Inicial => "Ya lo tenía".into(),
        TipoStock::Compra => "Compra".into(),
        TipoStock::Consumo => de("Se usó en el pedido de"),
        TipoStock::Produccion if m.cantidad >= 0 => "Prenda hecha".into(),
        TipoStock::Produccion => "Se usó para hacer prendas".into(),
        TipoStock::Venta => "Venta".into(),
        TipoStock::Ajuste => "Ajuste al contar".into(),
        TipoStock::Recuperado => de("Recuperado del pedido de"),
        TipoStock::Merma => "Se perdió o dañó".into(),
    }
}
/// Dentro de la ficha del pedido importa el material, no de quién es.
pub fn stock_de_pedido(m: &MovimientoStock) -> String {
    match m.tipo {
        TipoStock::Consumo => format!("Se usó: {}", m.articulo),
        TipoStock::Recuperado => format!("Se recuperó: {}", m.articulo),
        _ => format!("{}: {}", titulo_stock(m), m.articulo),
    }
}
pub fn titulo_dinero(m: &MovimientoDinero) -> String {
    let de = |t: &str| {
        m.clienta
            .as_ref()
            .map_or_else(|| t.to_string(), |c| format!("{t} de {c}"))
    };
    match m.tipo {
        TipoDinero::PagoPedido => de("Pago"),
        TipoDinero::PagoPrevio => format!("{}, antes de usar la app", de("Pago")),
        TipoDinero::Venta => "Venta".into(),
        TipoDinero::Compra => "Compra de material".into(),
        TipoDinero::Gasto => "Gasto".into(),
        TipoDinero::Devolucion => m
            .clienta
            .as_ref()
            .map_or_else(|| "Devolución".to_string(), |c| format!("Devolución a {c}")),
    }
}
/// Con signo según si entró o salió de la caja.
pub fn importe_movimiento(m: &MovimientoDinero) -> String {
    match m.tipo {
        TipoDinero::Compra | TipoDinero::Gasto | TipoDinero::Devolucion => {
            format!("−{}", pesos(m.importe))
        }
        _ => pesos(m.importe),
    }
}

const SIN_ESPACIO: &str = "No queda espacio en el disco. Libera un poco y vuelve a guardar";
const DANADA: &str =
    "El archivo de datos está dañado. Cierra Taller y ábrelo otra vez para recuperar una copia";
const NO_SE_GUARDO: &str =
    "No se pudo guardar. Tus datos anteriores están intactos; inténtalo otra vez";

/// Qué pasó y qué hacer. Nunca muestra detalles técnicos.
pub fn error(e: &Error) -> &'static str {
    match e {
        Error::BaseDanada => DANADA,
        // Con la app abierta, el daño llega tal cual desde SQLite.
        Error::Sqlite(e)
            if matches!(
                e.sqlite_error_code(),
                Some(nucleo::CodigoSqlite::DatabaseCorrupt | nucleo::CodigoSqlite::NotADatabase)
            ) =>
        {
            DANADA
        }
        Error::VersionNueva => {
            "Estos datos son de una versión más nueva de Taller. Actualiza la app"
        }
        Error::NoExiste(_) => "Eso ya no está. Puede que se haya cambiado hace un momento",
        Error::DatoInvalido("prendas de un pedido entregado: hay que volverlo a listo") => {
            "El pedido ya se entregó. Para cambiar sus prendas, primero vuelve un paso atrás"
        }
        Error::DatoInvalido("la prenda de este ítem ya se descontó") => {
            "Esa prenda ya salió del inventario. Para cambiarla, deshaz esa salida en los movimientos del pedido"
        }
        Error::DatoInvalido(_) | Error::CambioInvalido(_) => {
            "Hay un dato que no se puede guardar así. Revísalo"
        }
        Error::DatoLargo("nombre") => "El nombre es demasiado largo. Acórtalo para guardar",
        Error::DatoLargo("descripcion") => {
            "La descripción de una prenda es demasiado larga. Acórtala para guardar"
        }
        Error::DatoLargo("telefono") => "El teléfono es demasiado largo. Acórtalo para guardar",
        Error::DatoLargo("nota") => {
            "La nota es demasiado larga. Si venía de antes, deshaz el movimiento y anótalo otra vez"
        }
        Error::DatoLargo("medidas") => "Hay demasiado texto en las medidas. Acórtalo para guardar",
        Error::DatoLargo(_) => "Hay demasiado texto. Acorta las notas para guardar",
        Error::DestinoNoPosible { .. } => "El pedido ya cambió de estado. Mira cómo está ahora",
        Error::Sqlite(e) if e.sqlite_error_code() == Some(nucleo::CodigoSqlite::DiskFull) => {
            SIN_ESPACIO
        }
        Error::Archivo(e) if e.kind() == std::io::ErrorKind::StorageFull => SIN_ESPACIO,
        _ => NO_SE_GUARDO,
    }
}

/// Como `error`, para cuando solo se estaba leyendo: no habla de guardar.
pub fn error_al_leer(e: &Error) -> &'static str {
    match error(e) {
        NO_SE_GUARDO => "No se pudieron leer los datos. Cierra Taller y ábrelo otra vez",
        otro => otro,
    }
}

/// Al arrancar todavía no hay ventana donde mostrar un aviso.
pub fn error_al_abrir(e: &Error) -> &'static str {
    match e {
        Error::VersionNueva => {
            "Tus datos son de una versión más nueva de Taller. Instala la versión más reciente para abrirlos."
        }
        Error::BaseEnUso => {
            "Otro programa está usando los datos de Taller. Ciérralo e inténtalo otra vez."
        }
        _ => {
            "No se pudieron abrir los datos. No se borró nada. Revisa que haya espacio en el disco e inténtalo otra vez."
        }
    }
}

// ---------- Sincronización con el celular ----------

pub const SERVIDOR_ATRAS: &str = "La sincronización volvió a un momento anterior. No se borró nada: elige con qué datos quedarte";
pub const HORA_DUDOSA: &str =
    "La fecha u hora de este computador no está bien. Revísala en Windows y vuelve a intentar";

pub fn relevo(r: Relevo) -> String {
    let base = "Otro equipo reemplazó los datos de todos. Lo que había aquí quedó en «Volver a una copia de este computador»";
    match r.sin_enviar {
        0 => base.into(),
        1 => format!("{base}. Una anotación que no se había enviado está solo en esa copia"),
        n => format!("{base}. {n} anotaciones que no se habían enviado están solo en esa copia"),
    }
}

/// `sin_pasar`: anotaciones de aquí que no se pudieron enviar.
pub fn reemplazo(r: Reemplazo, sin_pasar: usize) -> String {
    let posteriores = match r {
        Reemplazo::Hecho { posteriores } => posteriores,
        Reemplazo::Abandonado => {
            return "Otro equipo se adelantó, así que no se cambiaron los datos de los demás"
                .into();
        }
    };
    let mut texto = match sin_pasar {
        0 => "Todos los equipos tienen ahora los datos de este computador".to_owned(),
        n => {
            let cuales = if n == 1 {
                "1 anotación que no se pudo pasar".to_owned()
            } else {
                format!("{n} anotaciones que no se pudieron pasar")
            };
            format!(
                "Los otros equipos tienen ahora los datos de este computador, menos {cuales} por tener la fecha adelantada o ser demasiado larga"
            )
        }
    };
    if posteriores > 0 {
        texto.push_str(
            ". Mientras tanto otro equipo anotó cosas: quedaron en la copia de ese equipo",
        );
    }
    texto
}

pub fn rechazo(r: Rechazo, al_crear: bool) -> &'static str {
    match (r, al_crear) {
        (Rechazo::Codigo, true) => {
            "El código de activación no sirve. Revisa que esté completo y vuelve a pegarlo"
        }
        (Rechazo::Codigo, false) => {
            "Ese código ya no sirve. Revisa que esté completo o pide uno nuevo"
        }
        (Rechazo::YaExiste, _) => {
            "No se pudo activar: ya estaba activado o no caben más. Pide otro código"
        }
        (Rechazo::Pedido, _) => "No se pudo usar ese código. Actualiza Taller e inténtalo otra vez",
    }
}

/// `solo`: si la app lo va a volver a intentar por su cuenta. Si no, no se promete.
pub fn fallo(f: Fallo, solo: bool) -> &'static str {
    match (f, solo) {
        (Fallo::SinRed, true) => "Sin conexión a internet. Se enviará cuando vuelva",
        (Fallo::SinRed, false) => {
            "Sin conexión a internet. No se cambió nada: inténtalo cuando vuelva"
        }
        (Fallo::Espera, true) => "Hay que esperar unos minutos. Se intentará de nuevo solo",
        (Fallo::Espera, false) => {
            "Hay que esperar unos minutos y volver a intentarlo. No se cambió nada"
        }
        (Fallo::Servidor, true) => {
            "La sincronización no respondió como se esperaba. Se intentará de nuevo"
        }
        (Fallo::Servidor, false) => {
            "La sincronización no respondió como se esperaba. Inténtalo más tarde"
        }
        (Fallo::Interrumpido, true) => "Los datos cambiaron mientras tanto. Se intentará otra vez",
        (Fallo::Interrumpido, false) => "Los datos cambiaron mientras tanto. Inténtalo otra vez",
    }
}

/// Cómo terminó, para lo que ella pidió. `None` si en vez de un texto hay un diálogo.
pub fn resultado(r: &Resultado) -> Option<String> {
    let texto = match r {
        Resultado::Sincronizado => "Todo al día",
        Resultado::SinConfigurar => "La sincronización no está activada",
        Resultado::NadaQueEnviar => {
            "Este computador no tiene datos para enviar. No se cambió nada en los otros equipos"
        }
        Resultado::NoSeEntiende => {
            "No se pudo leer lo de los otros equipos y no se cambió nada. Actualiza Taller en todos"
        }
        Resultado::HoraDudosa => HORA_DUDOSA,
        Resultado::Revocado => "Equipo quitado",
        Resultado::Dejado {
            conviene_revocar: false,
        } => "Este computador dejó de sincronizar. Tus datos siguen aquí",
        Resultado::Dejado {
            conviene_revocar: true,
        } => "Se dejó de sincronizar, sin poder avisar. Quita este computador desde el celular",
        Resultado::SinAcceso => {
            "Este computador ya no puede sincronizar: lo quitaron desde otro equipo. Tus datos siguen aquí"
        }
        Resultado::Rechazado(r) => rechazo(*r, false),
        Resultado::Fallo(f) => fallo(*f, false),
        Resultado::HayQueElegir { .. } | Resultado::Invitacion { .. } | Resultado::Equipos(_) => {
            return None;
        }
    };
    Some(texto.into())
}

pub fn retenidas(n: usize) -> String {
    match n {
        1 => "Una anotación no se puede enviar porque es demasiado larga o está mal formada".into(),
        n => format!(
            "{n} anotaciones no se pueden enviar porque son demasiado largas o están mal formadas"
        ),
    }
}

pub fn ilegibles(n: usize) -> String {
    match n {
        1 => "Un cambio de otro equipo no se pudo leer. Actualiza Taller en todos".into(),
        n => format!("{n} cambios de otros equipos no se pudieron leer. Actualiza Taller en todos"),
    }
}

pub fn por_enviar(n: usize) -> String {
    match n {
        0 => "No hay cambios por enviar".into(),
        1 => "Falta enviar 1 cambio".into(),
        n => format!("Faltan enviar {n} cambios"),
    }
}

/// `hoy a las 14:05`, `ayer a las 09:00` o `el 20 dic a las 23:59`.
pub fn momento(cuando: NaiveDateTime, ahora: NaiveDateTime) -> String {
    let dia = match (ahora.date() - cuando.date()).num_days() {
        0 => "hoy".into(),
        1 => "ayer".into(),
        _ => format!("el {}", dia_corto(cuando.date(), ahora.date())),
    };
    format!("{dia} a las {}", cuando.format("%H:%M"))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn los_textos_de_sincronizar_dicen_que_hacer_sin_jerga() {
        use nucleo::sincronizacion::*;
        let mut textos = vec![
            relevo(Relevo { sin_enviar: 0 }),
            relevo(Relevo { sin_enviar: 1 }),
            relevo(Relevo { sin_enviar: 7 }),
            reemplazo(Reemplazo::Hecho { posteriores: 0 }, 0),
            reemplazo(Reemplazo::Hecho { posteriores: 2 }, 1),
            reemplazo(Reemplazo::Hecho { posteriores: 0 }, 5),
            reemplazo(Reemplazo::Abandonado, 0),
            SERVIDOR_ATRAS.into(),
            HORA_DUDOSA.into(),
            retenidas(1),
            retenidas(3),
            ilegibles(1),
            ilegibles(3),
        ];
        for r in [Rechazo::Codigo, Rechazo::YaExiste, Rechazo::Pedido] {
            textos.push(rechazo(r, true).into());
            textos.push(rechazo(r, false).into());
        }
        for f in [
            Fallo::SinRed,
            Fallo::Espera,
            Fallo::Servidor,
            Fallo::Interrumpido,
        ] {
            textos.push(fallo(f, true).into());
            textos.push(fallo(f, false).into());
        }
        for r in [
            Resultado::Sincronizado,
            Resultado::SinConfigurar,
            Resultado::NadaQueEnviar,
            Resultado::NoSeEntiende,
            Resultado::HoraDudosa,
            Resultado::Revocado,
            Resultado::Dejado {
                conviene_revocar: false,
            },
            Resultado::Dejado {
                conviene_revocar: true,
            },
            Resultado::SinAcceso,
            Resultado::Rechazado(Rechazo::Codigo),
            Resultado::Fallo(Fallo::SinRed),
        ] {
            textos.push(resultado(&r).unwrap_or_else(|| panic!("sin texto: {r:?}")));
        }
        for campo in [
            "nombre",
            "descripcion",
            "telefono",
            "nota",
            "notas",
            "medidas",
            "operación",
        ] {
            textos.push(error(&Error::DatoLargo(campo)).into());
        }
        for t in textos {
            assert!(t.len() > 8, "{t}");
            let bajo = t.to_lowercase();
            for no in [
                "!",
                "¡",
                "generación",
                "credencial",
                "servidor",
                "409",
                "401",
                "token",
                "espacio ",
            ] {
                // «espacio en disco» no es jerga.
                assert!(!bajo.contains(no), "«{no}» en: {t}");
            }
        }
    }

    #[test]
    fn cuando_fue_la_ultima_vez() {
        let ahora = d(2026, 12, 25).and_hms_opt(15, 0, 0).unwrap();
        let hace = |dia: u32, hora: u32, min: u32| {
            momento(d(2026, 12, dia).and_hms_opt(hora, min, 0).unwrap(), ahora)
        };
        assert_eq!(hace(25, 14, 5), "hoy a las 14:05");
        assert_eq!(hace(24, 9, 0), "ayer a las 09:00");
        assert_eq!(hace(20, 23, 59), "el 20 dic a las 23:59");
        assert_eq!(por_enviar(0), "No hay cambios por enviar");
        assert_eq!(por_enviar(1), "Falta enviar 1 cambio");
        assert_eq!(por_enviar(12), "Faltan enviar 12 cambios");
    }

    fn d(a: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(a, m, d).unwrap()
    }

    #[test]
    fn fechas_en_palabras() {
        let hoy = d(2026, 12, 24);
        assert_eq!(dia_largo(hoy, hoy), "Jueves 24 de diciembre");
        assert_eq!(dia_largo(d(2027, 1, 8), hoy), "Viernes 8 de enero de 2027");
        assert_eq!(dia_corto(d(2026, 9, 5), hoy), "5 sep");
        assert_eq!(dia_corto(d(2025, 9, 5), hoy), "5 sep 2025");
        assert_eq!(mes(hoy), "Diciembre 2026");
    }
    #[test]
    fn cantidades_y_plurales() {
        assert_eq!(con_unidad(8000, "cono"), "8 conos");
        assert_eq!(con_unidad(1000, "cono"), "1 cono");
        assert_eq!(con_unidad(0, "unidad"), "0 unidades");
        assert_eq!(con_unidad(1500, "m"), "1,5 m");
        assert_eq!(con_signo(-1300, "m"), "−1,3 m");
        assert_eq!(con_signo(3000, "m"), "+3 m");
        assert_eq!(dinero(-12_700), "−$12.700");
        assert_eq!(plural(1, "pedido", "pedidos"), "1 pedido");
        assert_eq!(duracion(270), "4 h 30 min");
        assert_eq!(duracion(45), "45 min");
        assert_eq!(duracion(120), "2 h");
    }
    #[test]
    fn enumera_como_se_habla() {
        let n = |v: &[&str]| enumerar(&v.iter().map(|s| (*s).to_string()).collect::<Vec<_>>());
        assert_eq!(n(&[]), "");
        assert_eq!(n(&["Ana"]), "Ana");
        assert_eq!(n(&["Ana", "Paula", "Eva"]), "Ana, Paula y Eva");
        assert_eq!(n(&["María", "Inés"]), "María e Inés");
        assert_eq!(n(&["Agua", "Hielo"]), "Agua y Hielo");
    }
    #[test]
    fn un_error_dice_si_se_estaba_leyendo_o_guardando() {
        // El texto de la base: SQLITE_CORRUPT y SQLITE_NOTADB, y uno cualquiera.
        let sqlite = |codigo| {
            Error::Sqlite(rusqlite::Error::SqliteFailure(
                rusqlite::ffi::Error::new(codigo),
                None,
            ))
        };
        for codigo in [rusqlite::ffi::SQLITE_CORRUPT, rusqlite::ffi::SQLITE_NOTADB] {
            assert_eq!(error(&sqlite(codigo)), DANADA);
            assert_eq!(error_al_leer(&sqlite(codigo)), DANADA);
        }
        let otro = sqlite(rusqlite::ffi::SQLITE_ERROR);
        assert_eq!(error(&otro), NO_SE_GUARDO);
        assert!(error_al_leer(&otro).starts_with("No se pudieron leer"));
    }
    #[test]
    fn la_cinta_se_describe_en_palabras() {
        assert_eq!(descripcion_paso(Estado::Listo), "Listo, paso 3 de 4");
        assert_eq!(descripcion_paso(Estado::Cancelado), "Pedido cancelado");
        assert_eq!(paso(Estado::Cancelado), -1);
    }
}
