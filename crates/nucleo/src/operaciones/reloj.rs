//! Reloj lógico híbrido: `<ms, 13 dígitos>-<contador, 4 hex>-<equipo>`.
//! Sus textos se ordenan como texto, aunque la hora del equipo retroceda.

const CONTADOR_MAXIMO: u16 = 0xFFFF;
const ADELANTO_MAXIMO: i64 = 24 * 60 * 60 * 1000;
const MS_MAXIMO: i64 = 9_999_999_999_999;

#[derive(Debug, Clone)]
pub struct Reloj {
    equipo: String,
    /// Partes de `actual`; -1 mientras no hay ninguno.
    ms: i64,
    contador: u16,
    actual: Option<String>,
}

impl Reloj {
    /// `ultimo` es el último reloj guardado. Uno mal formado se ignora.
    pub fn new(equipo: impl Into<String>, ultimo: Option<String>) -> Self {
        let mut reloj = Reloj {
            equipo: equipo.into(),
            ms: -1,
            contador: 0,
            actual: None,
        };
        if let Some(ultimo) = ultimo
            && let Some((ms, contador)) = partes(&ultimo)
        {
            reloj.adoptar(ultimo, ms, contador);
        }
        reloj
    }

    /// Un reloj posterior a todos los emitidos o recibidos antes.
    pub fn siguiente(&mut self, ahora_ms: i64) -> String {
        let hora = ahora_ms.clamp(0, MS_MAXIMO);
        if hora > self.ms {
            self.ms = hora;
            self.contador = 0;
        } else if self.contador < CONTADOR_MAXIMO {
            self.contador += 1;
        } else {
            self.ms += 1;
            self.contador = 0;
        }
        let texto = format!("{:013}-{:04x}-{}", self.ms, self.contador, self.equipo);
        self.actual = Some(texto.clone());
        texto
    }

    /// `false`, sin cambiar nada, si está mal formado o es posterior al actual y va más
    /// de 24 horas adelantado. Lo que no pasa del actual se acepta sin mirar la hora.
    pub fn recibir(&mut self, reloj: &str, ahora_ms: i64) -> bool {
        let Some((ms, contador)) = partes(reloj) else {
            return false;
        };
        if self.actual.as_deref().is_some_and(|actual| reloj <= actual) {
            return true;
        }
        if ms > ahora_ms.saturating_add(ADELANTO_MAXIMO) {
            return false;
        }
        self.adoptar(reloj.to_owned(), ms, contador);
        true
    }

    /// El último reloj va más de 24 horas por delante de la hora: los demás equipos
    /// rechazarán lo que se anote hasta que llegue esa fecha.
    pub fn adelantado(&self, ahora_ms: i64) -> bool {
        self.ms > ahora_ms.saturating_add(ADELANTO_MAXIMO)
    }

    pub fn actual(&self) -> Option<&str> {
        self.actual.as_deref()
    }

    fn adoptar(&mut self, texto: String, ms: i64, contador: u16) {
        self.ms = ms;
        self.contador = contador;
        self.actual = Some(texto);
    }
}

/// Tiene el formato exacto y termina en el UUID de ese equipo.
pub(crate) fn es_de(reloj: &str, equipo: &str) -> bool {
    partes(reloj).is_some() && reloj.get(19..) == Some(equipo)
}

/// Sirve como último reloj guardado: formato exacto y con margen para el siguiente.
pub(crate) fn utilizable(reloj: &str) -> bool {
    partes(reloj).is_some_and(|(ms, _)| ms < MS_MAXIMO)
}

/// Milisegundos y contador de un reloj con el formato exacto.
fn partes(reloj: &str) -> Option<(i64, u16)> {
    // 'd' es un dígito y 'h' un hexadecimal en minúsculas.
    const FORMA: &[u8] = b"ddddddddddddd-hhhh-hhhhhhhh-hhhh-hhhh-hhhh-hhhhhhhhhhhh";
    let exacto = reloj.len() == FORMA.len()
        && reloj.bytes().zip(FORMA).all(|(c, &forma)| match forma {
            b'd' => c.is_ascii_digit(),
            b'h' => matches!(c, b'0'..=b'9' | b'a'..=b'f'),
            guion => c == guion,
        });
    if !exacto {
        return None;
    }
    let ms = reloj.get(..13)?.parse().ok()?;
    let contador = u16::from_str_radix(reloj.get(14..18)?, 16).ok()?;
    Some((ms, contador))
}
