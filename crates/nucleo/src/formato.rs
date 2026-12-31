//! Leer y mostrar pesos, cantidades (en milésimas) y fechas, como en Chile.

use chrono::{Datelike, NaiveDate};

/// Separa los miles con punto.
fn miles(n: u64) -> String {
    let cifras = n.to_string();
    let mut texto = String::with_capacity(cifras.len() * 4 / 3);
    for (i, c) in cifras.chars().enumerate() {
        if i > 0 && (cifras.len() - i).is_multiple_of(3) {
            texto.push('.');
        }
        texto.push(c);
    }
    texto
}

fn signo(n: i64) -> &'static str {
    if n < 0 { "-" } else { "" }
}

/// `$12.500`.
pub fn pesos(importe: i64) -> String {
    format!("{}${}", signo(importe), miles(importe.unsigned_abs()))
}

/// `1,5 m`, a partir de milésimas.
pub fn cantidad(milesimas: i64, unidad: &str) -> String {
    let absoluto = milesimas.unsigned_abs();
    let mut texto = format!("{}{}", signo(milesimas), miles(absoluto / 1000));
    let resto = absoluto % 1000;
    if resto != 0 {
        texto.push(',');
        texto.push_str(format!("{resto:03}").trim_end_matches('0'));
    }
    if !unidad.is_empty() {
        texto.push(' ');
        texto.push_str(unidad);
    }
    texto
}

/// Largo máximo al escribir (FORMATO.md §5), en caracteres Unicode, por nombre de campo.
pub const LARGOS: [(&str, usize); 6] = [
    ("nombre", 200),
    ("descripcion", 200),
    ("telefono", 100),
    ("nota", 1_000),
    ("notas", 4_000),
    ("medidas", 6_000),
];

/// Tope de los pesos y de las milésimas que ella escribe: con él ninguna suma real se
/// desborda, y lo que lo pasa es un error de tipeo.
pub const TOPE: i64 = 1_000_000_000_000;
/// Tope de las unidades de un ítem y de los minutos.
pub const TOPE_UNIDADES: i64 = 1_000_000;

fn son_digitos(texto: &str) -> bool {
    !texto.is_empty() && texto.bytes().all(|b| b.is_ascii_digit())
}

fn sin_espacios(texto: &str) -> String {
    texto.chars().filter(|c| !c.is_whitespace()).collect()
}

/// Las cifras de un entero: solo dígitos, o grupos de miles separados por puntos, el
/// primero de 1 a 3 sin cero inicial y los demás de 3.
fn entero(texto: &str) -> Option<String> {
    if son_digitos(texto) {
        return Some(texto.to_owned());
    }
    let mut grupos = texto.split('.');
    let primero = grupos.next()?;
    if !son_digitos(primero) || primero.len() > 3 || primero.starts_with('0') {
        return None;
    }
    let mut cifras = primero.to_owned();
    for grupo in grupos {
        if grupo.len() != 3 || !son_digitos(grupo) {
            return None;
        }
        cifras.push_str(grupo);
    }
    Some(cifras)
}

/// Quita espacios y un `$` inicial. Los puntos solo valen como separadores de miles:
/// `1.5`, `15.00` o `0.500` se rechazan, igual que las comas y los signos.
pub fn leer_pesos(texto: &str) -> Option<i64> {
    let limpio = sin_espacios(texto);
    entero(limpio.strip_prefix('$').unwrap_or(&limpio))?
        .parse()
        .ok()
        .filter(|n| *n <= TOPE)
}

/// Devuelve milésimas. La coma es decimal; sin coma, los puntos son de miles si el número
/// está bien agrupado (`1.500`) y, si no, un solo punto es decimal (`1.5`, `0.500`).
/// Hasta 3 decimales.
pub fn leer_cantidad(texto: &str) -> Option<i64> {
    let limpio = sin_espacios(texto);
    let (antes, decimales) = if let Some(partes) = limpio.split_once(',') {
        (partes.0, Some(partes.1))
    } else if entero(&limpio).is_some() {
        (limpio.as_str(), None)
    } else {
        let partes = limpio.split_once('.')?;
        // Con el punto de decimal, antes solo puede haber dígitos.
        if !partes.0.is_empty() && !son_digitos(partes.0) {
            return None;
        }
        (partes.0, Some(partes.1))
    };
    let antes = match antes {
        "" if decimales.is_some() => "0".to_owned(),
        _ => entero(antes)?,
    };
    let milesimas: i64 = match decimales {
        Some(d) if son_digitos(d) && d.len() <= 3 => format!("{d:0<3}").parse().ok()?,
        Some(_) => return None,
        None => 0,
    };
    antes
        .parse::<i64>()
        .ok()?
        .checked_mul(1000)?
        .checked_add(milesimas)
        .filter(|n| *n <= TOPE)
}

const DIAS: [&str; 7] = ["lun", "mar", "mié", "jue", "vie", "sáb", "dom"];
const MESES: [&str; 12] = [
    "ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic",
];

fn dia_y_mes(f: NaiveDate) -> String {
    format!(
        "{} {} {}",
        DIAS[f.weekday().num_days_from_monday() as usize],
        f.day(),
        MESES[f.month0() as usize],
    )
}

/// `hoy`, `mañana`, `ayer` o `mar 22 dic 2026`, siempre con año: para confirmar lo que
/// se entendió en un campo de fecha.
pub fn fecha_leida(f: NaiveDate, hoy: NaiveDate) -> String {
    match (f - hoy).num_days() {
        0 => "hoy".into(),
        1 => "mañana".into(),
        -1 => "ayer".into(),
        _ => format!("{} {}", dia_y_mes(f), f.year()),
    }
}

/// `hoy`, `mañana`, `vie 8 ene` o `atrasado 2 días`; con el año si no es el actual.
pub fn fecha_cercana(f: NaiveDate, hoy: NaiveDate) -> String {
    match (f - hoy).num_days() {
        0 => "hoy".into(),
        1 => "mañana".into(),
        -1 => "atrasado 1 día".into(),
        d if d < 0 => format!("atrasado {} días", -d),
        _ if f.year() == hoy.year() => dia_y_mes(f),
        _ => format!("{} {}", dia_y_mes(f), f.year()),
    }
}

/// Lee `8/1`, `8/1/27` o `08-01-2027` (día, mes, año).
/// Sin año, elige la fecha más cercana a `hoy`.
pub fn leer_fecha(texto: &str, hoy: NaiveDate) -> Option<NaiveDate> {
    let texto = texto.trim();
    let separador = if texto.contains('/') { '/' } else { '-' };
    let numero = |parte: &str, largos: &[usize]| -> Option<u32> {
        (son_digitos(parte) && largos.contains(&parte.len()))
            .then(|| parte.parse().ok())
            .flatten()
    };
    let mut partes = texto.split(separador);
    let dia = numero(partes.next()?, &[1, 2])?;
    let mes = numero(partes.next()?, &[1, 2])?;
    let fecha = match partes.next() {
        Some(parte) => {
            let anio = numero(parte, &[2, 4])?;
            let anio = if parte.len() == 2 { anio + 2000 } else { anio };
            NaiveDate::from_ymd_opt(i32::try_from(anio).ok()?, mes, dia)
        }
        None => (-1..=1)
            .filter_map(|d| NaiveDate::from_ymd_opt(hoy.year() + d, mes, dia))
            .min_by_key(|f| (*f - hoy).num_days().abs()),
    };
    partes.next().is_none().then_some(fecha).flatten()
}

#[cfg(test)]
#[path = "formato_pruebas.rs"]
mod pruebas;
