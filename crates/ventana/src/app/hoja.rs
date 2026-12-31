//! El código QR, para la pantalla y para la hoja de recuperación en PDF.

use qrcodegen::{QrCode, QrCodeEcc};
use slint::{Image, Rgb8Pixel, SharedPixelBuffer};

/// Los módulos de un QR, sin margen.
pub struct Qr {
    pub lado: usize,
    pub modulos: Vec<bool>,
}

/// Para imprimir, donde el papel se puede manchar o doblar. `None` si el texto no cabe.
pub fn qr(texto: &str) -> Option<Qr> {
    codificar(texto, QrCodeEcc::Medium)
}

pub fn qr_de_pantalla(texto: &str) -> Option<Qr> {
    codificar(texto, QrCodeEcc::Low)
}

fn codificar(texto: &str, correccion: QrCodeEcc) -> Option<Qr> {
    let q = QrCode::encode_text(texto, correccion).ok()?;
    let lado = q.size();
    let modulos = (0..lado)
        .flat_map(|y| (0..lado).map(move |x| (x, y)))
        .map(|(x, y)| q.get_module(x, y))
        .collect();
    Some(Qr {
        lado: usize::try_from(lado).ok()?,
        modulos,
    })
}

/// Módulos en blanco a cada lado.
const MARGEN: usize = 4;

/// Negro sobre blanco también en tema oscuro, con margen de 4 módulos y cada módulo de un
/// número entero de píxeles. Mide por lo menos `minimo`.
pub fn imagen(qr: &Qr, minimo: usize) -> Image {
    let en_total = qr.lado + 2 * MARGEN;
    let modulo = minimo.div_ceil(en_total).max(1);
    let ancho = en_total * modulo;
    let mut puntos = SharedPixelBuffer::<Rgb8Pixel>::new(
        u32::try_from(ancho).unwrap_or(0),
        u32::try_from(ancho).unwrap_or(0),
    );
    for (i, punto) in puntos.make_mut_slice().iter_mut().enumerate() {
        let en = |v: usize| (v / modulo).checked_sub(MARGEN).filter(|v| *v < qr.lado);
        let negro = en(i % ancho)
            .zip(en(i / ancho))
            .is_some_and(|(x, y)| qr.modulos[y * qr.lado + x]);
        let tono = if negro { 0 } else { 255 };
        *punto = Rgb8Pixel::new(tono, tono, tono);
    }
    Image::from_rgb8(puntos)
}

/// Página A4 en puntos.
const ANCHO: f64 = 595.0;
const ALTO: f64 = 842.0;
const IZQUIERDA: f64 = 56.0;
/// El QR con su margen.
const LADO_QR: f64 = 320.0;
/// Caracteres del código en cada línea.
const POR_LINEA: usize = 64;

/// Latin-1 cubre el español; lo demás queda como `?`.
fn win_ansi(texto: &str) -> Vec<u8> {
    let mut salida = Vec::with_capacity(texto.len());
    for c in texto.chars() {
        let byte = match u32::from(c) {
            0x20..=0x7e | 0xa0..=0xff => c as u8,
            0x201c | 0x201d => b'"',
            0x2018 | 0x2019 => b'\'',
            _ => b'?',
        };
        if matches!(byte, b'(' | b')' | b'\\') {
            salida.push(b'\\');
        }
        salida.push(byte);
    }
    salida
}

struct Pagina(Vec<u8>);

impl Pagina {
    fn texto(&mut self, fuente: &str, cuerpo: u32, y: f64, texto: &str) {
        self.0.extend_from_slice(
            format!("BT /{fuente} {cuerpo} Tf {IZQUIERDA} {y:.0} Td (").as_bytes(),
        );
        self.0.extend(win_ansi(texto));
        self.0.extend_from_slice(b") Tj ET\n");
    }
}

/// La hoja de recuperación: qué es, el QR, el código en texto y la fecha. Lleva la clave.
pub fn pdf(codigo: &str, fecha: &str) -> Option<Vec<u8>> {
    let q = qr(codigo)?;
    let mut p = Pagina(Vec::new());
    p.texto("F2", 20, 780.0, "Taller: Hoja de recuperación");
    for (i, linea) in [
        "Sirve para volver a tener tus datos si pierdes el computador y el celular.",
        "En un computador con Taller: Ajustes, Celular, «Ya tengo una hoja de recuperación».",
        "Ahí pega el código que está debajo del dibujo.",
    ]
    .iter()
    .enumerate()
    {
        p.texto("F1", 11, 752.0 - 15.0 * i as f64, linea);
    }
    p.texto(
        "F2",
        12,
        692.0,
        "Quien tenga esta hoja puede ver tus datos.",
    );
    p.texto("F2", 12, 676.0, "Guárdala como guardas tus documentos.");

    let modulo = LADO_QR / (q.lado + 2 * MARGEN) as f64;
    let izquierda = (ANCHO - LADO_QR) / 2.0 + MARGEN as f64 * modulo;
    let arriba = 660.0 - MARGEN as f64 * modulo;
    p.0.extend_from_slice(b"0 0 0 rg\n");
    for (i, _) in q.modulos.iter().enumerate().filter(|(_, m)| **m) {
        let x = izquierda + (i % q.lado) as f64 * modulo;
        let y = arriba - (i / q.lado + 1) as f64 * modulo;
        p.0.extend_from_slice(format!("{x:.3} {y:.3} {modulo:.3} {modulo:.3} re\n").as_bytes());
    }
    p.0.extend_from_slice(b"f\n");

    let mut y = 660.0 - LADO_QR - 8.0;
    let letras: Vec<char> = codigo.chars().collect();
    for linea in letras.chunks(POR_LINEA) {
        p.texto("F1", 9, y, &linea.iter().collect::<String>());
        y -= 11.0;
    }
    p.texto("F1", 10, y - 14.0, &format!("Hecha el {fecha}."));
    Some(armar(&p.0))
}

/// Los objetos, la tabla de posiciones y el final de un PDF de una página.
fn armar(contenido: &[u8]) -> Vec<u8> {
    let fuente = |nombre: &str| {
        format!("<< /Type /Font /Subtype /Type1 /BaseFont /{nombre} /Encoding /WinAnsiEncoding >>")
            .into_bytes()
    };
    let mut flujo = format!("<< /Length {} >>\nstream\n", contenido.len()).into_bytes();
    flujo.extend_from_slice(contenido);
    flujo.extend_from_slice(b"endstream");
    let objetos = [
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {ANCHO} {ALTO}] \
             /Resources << /Font << /F1 4 0 R /F2 5 0 R >> >> /Contents 6 0 R >>"
        )
        .into_bytes(),
        fuente("Helvetica"),
        fuente("Helvetica-Bold"),
        flujo,
    ];
    let mut salida = b"%PDF-1.4\n".to_vec();
    let mut posiciones = Vec::new();
    for (n, objeto) in objetos.iter().enumerate() {
        posiciones.push(salida.len());
        salida.extend_from_slice(format!("{} 0 obj\n", n + 1).as_bytes());
        salida.extend_from_slice(objeto);
        salida.extend_from_slice(b"\nendobj\n");
    }
    let tabla = salida.len();
    let cuantos = objetos.len() + 1;
    salida.extend_from_slice(format!("xref\n0 {cuantos}\n0000000000 65535 f \n").as_bytes());
    for p in posiciones {
        salida.extend_from_slice(format!("{p:010} 00000 n \n").as_bytes());
    }
    salida.extend_from_slice(
        format!("trailer\n<< /Size {cuantos} /Root 1 0 R >>\nstartxref\n{tabla}\n%%EOF\n")
            .as_bytes(),
    );
    salida
}

#[cfg(test)]
mod pruebas {
    use super::*;

    const CODIGO: &str = "taller:1:eyJ0IjoiciIsInUiOiJodHRwczovL3RhbGxlci5lamVtcGxvLndvcmtlcnMuZGV2IiwiZSI6IjExMTExMTExLTExMTEtNDExMS04MTExLTExMTExMTExMTExMSIsImsiOiJBQUVDQXdRRkJnY0lDUW9MREEwT0R4QVJFaE1VRlJZWEdCa2FHeHdkSGg4IiwiciI6IkNRa0pDUWtKQ1FrSkNRa0pDUWtKQ1FrSkNRa0pDUWtKQ1FrSkNRa0pDUWsifQ";

    fn leer(ancho: usize, alto: usize, gris: impl Fn(usize, usize) -> u8) -> String {
        let mut imagen = rqrr::PreparedImage::prepare_from_greyscale(ancho, alto, gris);
        let rejillas = imagen.detect_grids();
        assert_eq!(rejillas.len(), 1, "un solo QR");
        rejillas[0].decode().unwrap().1
    }

    #[test]
    fn la_imagen_se_lee_tiene_margen_y_tamano_suficiente() {
        let q = qr(CODIGO).unwrap();
        let imagen = imagen(&q, 280);
        let puntos = imagen.to_rgb8().unwrap();
        let (ancho, alto) = (puntos.width() as usize, puntos.height() as usize);
        assert!(ancho >= 280 && ancho == alto);
        assert_eq!(ancho % (q.lado + 8), 0, "módulos enteros");
        let pixeles = puntos.as_slice();
        assert_eq!(leer(ancho, alto, |x, y| pixeles[y * ancho + x].r), CODIGO);
        // Cuatro módulos blancos alrededor.
        let margen = 4 * ancho / (q.lado + 8);
        for x in 0..ancho {
            for y in 0..margen {
                assert_eq!(pixeles[y * ancho + x].r, 255);
                assert_eq!(pixeles[x * ancho + y].r, 255);
            }
        }
    }

    /// Los rectángulos `x y ancho alto re` de la hoja.
    fn rectangulos(pdf: &[u8]) -> Vec<[f64; 4]> {
        String::from_utf8_lossy(pdf)
            .lines()
            .filter_map(|l| {
                let numeros: Vec<f64> = l
                    .strip_suffix(" re")?
                    .split(' ')
                    .map(|n| n.parse().unwrap())
                    .collect();
                numeros.try_into().ok()
            })
            .collect()
    }

    #[test]
    fn el_qr_del_pdf_tiene_los_mismos_modulos() {
        let q = qr(CODIGO).unwrap();
        let hoja = pdf(CODIGO, "25 de diciembre de 2026").unwrap();
        let cuadros = rectangulos(&hoja);
        assert_eq!(cuadros.len(), q.modulos.iter().filter(|m| **m).count());
        let lado = cuadros[0][2];
        let minimo = |i: usize| cuadros.iter().map(|c| c[i]).fold(f64::MAX, f64::min);
        let (izquierda, abajo) = (minimo(0), minimo(1));
        let mut leidos = vec![false; q.lado * q.lado];
        for c in &cuadros {
            let columna = ((c[0] - izquierda) / lado).round() as usize;
            let fila = q.lado - 1 - ((c[1] - abajo) / lado).round() as usize;
            leidos[fila * q.lado + columna] = true;
        }
        assert_eq!(leidos, q.modulos);
    }

    #[test]
    fn el_pdf_esta_bien_formado_y_lleva_el_codigo_y_la_advertencia() {
        let hoja = pdf(CODIGO, "25 de diciembre de 2026").unwrap();
        assert!(hoja.starts_with(b"%PDF-1.4"));
        assert!(hoja.ends_with(b"%%EOF\n"));
        let texto: String = hoja.iter().map(|b| char::from(*b)).collect();
        // Cada objeto está donde dice la tabla.
        let tabla = &texto[texto.rfind("\nxref\n").unwrap() + 1..];
        let posiciones: Vec<usize> = tabla
            .lines()
            .filter_map(|l| l.strip_suffix(" 00000 n "))
            .map(|n| n.parse().unwrap())
            .collect();
        assert_eq!(posiciones.len(), 6);
        for (n, p) in posiciones.iter().enumerate() {
            assert!(
                hoja[*p..].starts_with(format!("{} 0 obj", n + 1).as_bytes()),
                "{n}"
            );
        }
        let inicio: usize = texto
            .split("startxref\n")
            .nth(1)
            .unwrap()
            .lines()
            .next()
            .unwrap()
            .parse()
            .unwrap();
        assert!(hoja[inicio..].starts_with(b"xref"));
        // El texto de cada `(…) Tj`, con los acentos en WinAnsi.
        let lineas: Vec<&str> = texto
            .lines()
            .filter_map(|l| l.strip_suffix(") Tj ET")?.split_once('(').map(|p| p.1))
            .collect();
        let todo = lineas.join("\n");
        assert!(
            todo.contains("Quien tenga esta hoja puede ver tus datos."),
            "{todo}"
        );
        assert!(todo.contains("Hoja de recuperaci\u{f3}n"), "{todo}");
        assert!(todo.contains("25 de diciembre de 2026"));
        let codigo: String = lineas
            .iter()
            .skip_while(|l| !l.starts_with("taller:1:"))
            .take_while(|l| !l.contains(' '))
            .copied()
            .collect();
        assert_eq!(codigo, CODIGO);
        assert!(lineas.iter().all(|l| l.chars().count() <= 90), "{todo}");
    }
}
