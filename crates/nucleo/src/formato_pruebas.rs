use super::*;
use chrono::NaiveDate;

fn f(a: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(a, m, d).unwrap()
}

#[test]
fn muestra_pesos() {
    assert_eq!(pesos(0), "$0");
    assert_eq!(pesos(999), "$999");
    assert_eq!(pesos(12_500), "$12.500");
    assert_eq!(pesos(123_456_789), "$123.456.789");
    assert_eq!(pesos(-5_000), "-$5.000");
    assert_eq!(pesos(i64::MIN), "-$9.223.372.036.854.775.808");
}

#[test]
fn muestra_cantidades() {
    assert_eq!(cantidad(1_500, "m"), "1,5 m");
    assert_eq!(cantidad(1_500_000, "m"), "1.500 m");
    assert_eq!(cantidad(1_234_567, "kg"), "1.234,567 kg");
    assert_eq!(cantidad(50, "m"), "0,05 m");
    assert_eq!(cantidad(0, "cono"), "0 cono");
    assert_eq!(cantidad(-500, "m"), "-0,5 m");
    assert_eq!(cantidad(2_000, ""), "2");
}

#[test]
fn lee_pesos_como_en_chile() {
    assert_eq!(leer_pesos("1.500"), Some(1_500));
    assert_eq!(leer_pesos("1500"), Some(1_500));
    assert_eq!(leer_pesos(" $ 12.500 "), Some(12_500));
    assert_eq!(leer_pesos("$0"), Some(0));
    assert_eq!(leer_pesos("12.500.000"), Some(12_500_000));
    // Un punto que no agrupa de a tres sería un decimal: no se adivina.
    assert_eq!(leer_pesos("1.5"), None);
    assert_eq!(leer_pesos("1.50"), None);
    assert_eq!(leer_pesos("15.00"), None);
    assert_eq!(leer_pesos("1500.000"), None);
    assert_eq!(leer_pesos("1..500"), None);
    assert_eq!(leer_pesos("1.500."), None);
    assert_eq!(leer_pesos(".500"), None);
    assert_eq!(leer_pesos("1,5"), None);
    assert_eq!(leer_pesos("-500"), None);
    assert_eq!(leer_pesos("+500"), None);
    assert_eq!(leer_pesos(""), None);
    assert_eq!(leer_pesos("$."), None);
    assert_eq!(leer_pesos("doce"), None);
    assert_eq!(leer_pesos("99999999999999999999"), None);
}

#[test]
fn lee_cantidades_en_milesimas() {
    // Los casos comunes a las dos apps están en contrato/casos/texto.json.
    assert_eq!(leer_cantidad("1.500"), Some(1_500_000));
    assert_eq!(leer_cantidad("1,5"), Some(1_500));
    assert_eq!(leer_cantidad(" 1.50 "), Some(1_500));
    assert_eq!(leer_cantidad("1.234.567"), Some(1_234_567_000));
    assert_eq!(leer_cantidad("0.500"), Some(500));
    assert_eq!(leer_cantidad("0.125"), Some(125));
    // No está agrupado como miles: el punto es decimal.
    assert_eq!(leer_cantidad("1234.567"), Some(1_234_567));
    assert_eq!(leer_cantidad("0,001"), Some(1));
    for malo in [
        "", ",", ".", "1,2345", "1.2345", "1,5,0", "1.5,0", "1.500.5", "1.5.000", "1..5", "-1",
        "1,.5", "5,", "m",
    ] {
        assert_eq!(leer_cantidad(malo), None, "{malo:?}");
    }
}

#[test]
fn muestra_fechas_cercanas() {
    let hoy = f(2026, 12, 24);
    assert_eq!(fecha_cercana(hoy, hoy), "hoy");
    assert_eq!(fecha_cercana(f(2026, 12, 25), hoy), "mañana");
    assert_eq!(fecha_cercana(f(2027, 1, 8), hoy), "vie 8 ene 2027");
    assert_eq!(fecha_cercana(f(2026, 12, 27), hoy), "dom 27 dic");
    assert_eq!(fecha_cercana(f(2026, 12, 22), hoy), "atrasado 2 días");
    assert_eq!(fecha_cercana(f(2026, 12, 23), hoy), "atrasado 1 día");
}

#[test]
fn lee_fechas() {
    let hoy = f(2026, 12, 24);
    assert_eq!(leer_fecha("8/1/27", hoy), Some(f(2027, 1, 8)));
    assert_eq!(leer_fecha("08-01-2027", hoy), Some(f(2027, 1, 8)));
    assert_eq!(leer_fecha(" 8/1/2026 ", hoy), Some(f(2026, 1, 8)));
    // Sin año: la fecha más cercana a hoy.
    assert_eq!(leer_fecha("8/1", hoy), Some(f(2027, 1, 8)));
    assert_eq!(leer_fecha("20/12", hoy), Some(f(2026, 12, 20)));
    assert_eq!(leer_fecha("31/12", f(2027, 1, 2)), Some(f(2026, 12, 31)));
    assert_eq!(leer_fecha("29/2", f(2027, 3, 1)), Some(f(2028, 2, 29)));
    for malo in [
        "",
        "8",
        "31/2/2027",
        "0/1",
        "8/13",
        "8/1-27",
        "8/1/7",
        "8/1/027",
        "a/b",
        "8//27",
        "+8/1",
        "008/1",
    ] {
        assert_eq!(leer_fecha(malo, hoy), None, "{malo:?}");
    }
}

#[test]
fn una_fecha_de_otro_anio_lleva_el_anio() {
    let hoy = f(2026, 12, 24);
    assert_eq!(fecha_cercana(f(2072, 1, 8), hoy), "vie 8 ene 2072");
    assert_eq!(fecha_cercana(f(2028, 2, 29), hoy), "mar 29 feb 2028");
    assert_eq!(fecha_cercana(f(2026, 12, 31), hoy), "jue 31 dic");
    assert_eq!(fecha_leida(f(2026, 12, 24), hoy), "hoy");
    assert_eq!(fecha_leida(f(2026, 12, 25), hoy), "mañana");
    assert_eq!(fecha_leida(f(2026, 12, 23), hoy), "ayer");
    assert_eq!(fecha_leida(f(2026, 12, 22), hoy), "mar 22 dic 2026");
    assert_eq!(fecha_leida(f(2027, 1, 8), hoy), "vie 8 ene 2027");
}
