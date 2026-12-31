/// Lleva un resultado intermedio a `i64` sin desbordar.
pub(crate) fn saturar(n: i128) -> i64 {
    i64::try_from(n).unwrap_or(if n < 0 { i64::MIN } else { i64::MAX })
}

/// Cociente truncado y resto. `None` si el divisor es cero.
/// El único caso que no cabe (`i128::MIN / -1`) se satura.
fn dividir(numerador: i128, divisor: i128) -> Option<(i128, i128)> {
    if divisor == 0 {
        return None;
    }
    Some(match numerador.checked_div(divisor) {
        Some(cociente) => (cociente, numerador % divisor),
        None => (i128::MAX, 0),
    })
}

/// Divide y redondea al entero más cercano; las mitades se alejan de cero.
/// Con divisor cero devuelve 0.
pub fn dividir_redondeando(numerador: i128, divisor: i128) -> i64 {
    let Some((cociente, resto)) = dividir(numerador, divisor) else {
        return 0;
    };
    let resto = resto.unsigned_abs();
    // `resto >= |divisor| - resto` equivale a `2 × resto >= |divisor|` sin desbordar.
    if resto < divisor.unsigned_abs() - resto {
        return saturar(cociente);
    }
    let signo = if (numerador < 0) == (divisor < 0) {
        1
    } else {
        -1
    };
    saturar(cociente.saturating_add(signo))
}

/// Divide y redondea hacia más infinito. Con divisor cero devuelve 0.
pub fn dividir_hacia_arriba(numerador: i128, divisor: i128) -> i64 {
    let Some((cociente, resto)) = dividir(numerador, divisor) else {
        return 0;
    };
    let sube = resto != 0 && (resto < 0) == (divisor < 0);
    saturar(cociente.saturating_add(i128::from(sube)))
}
