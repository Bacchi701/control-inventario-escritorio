//! Motor de formularios: describe campos, los lee como en Chile y muestra lo interpretado.

use crate::app::textos::con_unidad;
use crate::interfaz::{CampoForm, ClaseCampo, FilaForm, Opcion};
use chrono::NaiveDate;
use nucleo::formato;
use slint::{Model, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// Una opción del buscador: el identificador, el texto y un detalle de apoyo.
#[derive(Clone, Debug, PartialEq)]
pub struct Hallazgo {
    pub id: String,
    pub texto: String,
    pub detalle: String,
}
pub type Fuente = Rc<dyn Fn(&str) -> Vec<Hallazgo>>;

/// Lo más que se puede escribir en pesos o en milésimas. Evita que una cuenta se desborde.
pub const TOPE: i64 = 1_000_000_000_000;

#[derive(Clone)]
enum Lee {
    Nada,
    Texto,
    Dinero,
    Cantidad(String),
    Entero,
    Fecha,
    Buscador(Fuente),
    /// Texto libre con sugerencias: se puede elegir una o escribir otra cosa.
    Sugerencia(Fuente),
}

/// Descripción de un campo. Se arma con `texto`, `dinero`, etc. y se ajusta con los métodos.
#[derive(Clone)]
pub struct Campo {
    c: CampoForm,
    lee: Lee,
    obligatorio: bool,
    positivo: bool,
    tope: i64,
    elegido: Option<String>,
    largo: Option<usize>,
}

impl Campo {
    fn base(id: &str, etiqueta: &str, clase: ClaseCampo, lee: Lee) -> Self {
        let c = CampoForm {
            id: id.into(),
            etiqueta: etiqueta.into(),
            clase,
            ancho: 1.0,
            ..Default::default()
        };
        Self {
            c,
            lee,
            obligatorio: false,
            positivo: false,
            tope: TOPE,
            elegido: None,
            largo: largo_de(id),
        }
    }
    /// Lo más que se puede escribir, en letras.
    pub fn largo(mut self, letras: usize) -> Self {
        self.largo = Some(letras);
        self
    }
    pub fn texto(id: &str, etiqueta: &str) -> Self {
        Self::base(id, etiqueta, ClaseCampo::Campo, Lee::Texto)
    }
    pub fn parrafo(id: &str, etiqueta: &str) -> Self {
        Self::base(id, etiqueta, ClaseCampo::Parrafo, Lee::Texto)
    }
    pub fn secreto(id: &str, etiqueta: &str) -> Self {
        Self::base(id, etiqueta, ClaseCampo::Secreto, Lee::Texto).obligatorio()
    }
    pub fn dinero(id: &str, etiqueta: &str) -> Self {
        Self::base(id, etiqueta, ClaseCampo::Campo, Lee::Dinero)
    }
    pub fn cantidad(id: &str, etiqueta: &str, unidad: &str) -> Self {
        Self::base(
            id,
            etiqueta,
            ClaseCampo::Campo,
            Lee::Cantidad(unidad.into()),
        )
    }
    pub fn entero(id: &str, etiqueta: &str) -> Self {
        Self::base(id, etiqueta, ClaseCampo::Campo, Lee::Entero)
    }
    pub fn fecha(id: &str, etiqueta: &str) -> Self {
        Self::base(id, etiqueta, ClaseCampo::Campo, Lee::Fecha).pista("día/mes")
    }
    pub fn buscador(id: &str, etiqueta: &str, fuente: Fuente) -> Self {
        Self::base(id, etiqueta, ClaseCampo::Buscador, Lee::Buscador(fuente))
    }
    pub fn sugerencia(id: &str, etiqueta: &str, fuente: Fuente) -> Self {
        let mut c = Self::base(id, etiqueta, ClaseCampo::Buscador, Lee::Sugerencia(fuente));
        c.c.libre = true;
        c
    }
    pub fn casilla(id: &str, etiqueta: &str, marcada: bool) -> Self {
        let mut c = Self::base(id, etiqueta, ClaseCampo::Casilla, Lee::Nada);
        c.c.marcada = marcada;
        c
    }
    pub fn segmentos(id: &str, etiqueta: &str, opciones: &[&str], elegido: usize) -> Self {
        // Lo que cabe en un diálogo: unos 9 px por letra y 28 de margen por opción.
        let largo = |o: &&str| o.chars().count() * 9 + 28;
        let en_fila: usize = opciones.iter().map(largo).sum();
        let mayor = opciones.iter().map(largo).max().unwrap_or(1);
        let columnas = if en_fila <= 460 {
            0
        } else {
            (460 / mayor).clamp(1, 4)
        };
        let mut c = Self::base(id, etiqueta, ClaseCampo::Segmentos, Lee::Nada);
        let textos: Vec<SharedString> = opciones.iter().map(|o| (*o).into()).collect();
        c.c.segmentos = ModelRc::new(VecModel::from(textos));
        c.c.elegido = i32::try_from(elegido).unwrap_or(0);
        c.c.columnas = i32::try_from(columnas).unwrap_or(0);
        c
    }
    pub fn seccion(texto: &str) -> Self {
        Self::base("", texto, ClaseCampo::Seccion, Lee::Nada)
    }
    /// Un dibujo, a su tamaño.
    pub fn imagen(id: &str, imagen: slint::Image) -> Self {
        let mut c = Self::base(id, "", ClaseCampo::Imagen, Lee::Nada);
        c.c.imagen = imagen;
        c
    }
    pub fn nota(id: &str, texto: &str) -> Self {
        Self::base(id, texto, ClaseCampo::Nota, Lee::Nada)
    }
    pub fn boton(id: &str, texto: &str) -> Self {
        Self::base(id, texto, ClaseCampo::Boton, Lee::Nada)
    }
    /// Botón con borde, para lo que se usa a menudo.
    pub fn con_borde(mut self) -> Self {
        self.c.marcada = true;
        self
    }
    /// Botón a la altura de los campos con etiqueta de su misma fila.
    pub fn alineado(mut self) -> Self {
        self.c.pista = "alineado".into();
        self
    }
    pub fn valor(mut self, v: impl Into<SharedString>) -> Self {
        self.c.valor = v.into();
        self
    }
    /// Valor ya elegido en un buscador.
    pub fn elegido(mut self, id: &str, texto: &str) -> Self {
        self.elegido = Some(id.into());
        self.c.valor = texto.into();
        self
    }
    pub fn pista(mut self, p: &str) -> Self {
        self.c.pista = p.into();
        self
    }
    pub fn ancho(mut self, a: f32) -> Self {
        self.c.ancho = a;
        self
    }
    pub fn obligatorio(mut self) -> Self {
        self.obligatorio = true;
        self
    }
    pub fn hasta(mut self, tope: i64) -> Self {
        self.tope = tope;
        self
    }
    /// Obligatorio y mayor que cero.
    pub fn positivo(mut self) -> Self {
        self.positivo = true;
        self.obligatorio()
    }
}

/// El largo que admite el contrato, según el identificador del campo.
fn largo_de(id: &str) -> Option<usize> {
    let columna = match id.split_once('-').map_or(id, |p| p.0) {
        "nombre" | "clienta" => "nombre",
        "que" => "descripcion",
        "telefono" => "telefono",
        "nota" => "nota",
        "notas" => "notas",
        // Todas las medidas juntas tienen tope en el núcleo.
        "mn" | "mv" => return Some(100),
        // El nombre de este computador ante los otros equipos.
        "equipo" => return Some(60),
        _ => return None,
    };
    formato::LARGOS
        .iter()
        .find(|(c, _)| *c == columna)
        .map(|(_, largo)| *largo)
}

struct Regla {
    lee: Lee,
    obligatorio: bool,
    positivo: bool,
    tope: i64,
    elegido: Option<String>,
    hallazgos: Vec<Hallazgo>,
    largo: Option<usize>,
    /// Lo último que cupo, para volver a ello.
    anterior: SharedString,
}

/// Formulario vivo. El valor de cada campo está en el modelo que dibuja la ventana.
pub struct Form {
    hoy: NaiveDate,
    filas: Rc<VecModel<FilaForm>>,
    reglas: RefCell<HashMap<String, Regla>>,
    /// Campo con el cursor: mientras escribe, un importe va sin puntos.
    enfocado: RefCell<Option<String>>,
}

impl Form {
    pub fn new(hoy: NaiveDate, filas: Vec<Vec<Campo>>) -> Self {
        let f = Self {
            hoy,
            filas: Rc::new(VecModel::default()),
            reglas: RefCell::default(),
            enfocado: RefCell::default(),
        };
        for fila in filas {
            f.insertar(f.filas.row_count(), fila);
        }
        f
    }
    /// Lleva un dibujo grande, que tiene que verse entero.
    pub fn tiene_imagen(&self) -> bool {
        self.filas
            .iter()
            .any(|f| f.campos.iter().any(|c| c.clase == ClaseCampo::Imagen))
    }
    pub fn modelo(&self) -> ModelRc<FilaForm> {
        self.filas.clone().into()
    }
    pub fn insertar(&self, en: usize, fila: Vec<Campo>) {
        let mut campos = Vec::with_capacity(fila.len());
        for Campo {
            mut c,
            lee,
            obligatorio,
            positivo,
            tope,
            elegido,
            largo,
        } in fila
        {
            let regla = Regla {
                lee,
                obligatorio,
                positivo,
                tope,
                elegido,
                hallazgos: Vec::new(),
                largo,
                anterior: c.valor.clone(),
            };
            if matches!(regla.lee, Lee::Dinero) {
                c.dinero = true;
                c.valor = con_formato(&c.valor).into();
            }
            c.ayuda = self
                .interpretar(&regla, &c.valor)
                .unwrap_or_default()
                .into();
            if !c.id.is_empty() {
                self.reglas.borrow_mut().insert(c.id.to_string(), regla);
            }
            campos.push(c);
        }
        self.filas.insert(
            en.min(self.filas.row_count()),
            FilaForm {
                solo_botones: campos.iter().all(|c| c.clase == ClaseCampo::Boton),
                campos: ModelRc::new(VecModel::from(campos)),
            },
        );
    }
    /// Fila donde está el campo.
    pub fn posicion(&self, id: &str) -> Option<usize> {
        self.buscar(id).map(|(f, _, _)| f)
    }
    /// Quita la fila completa donde está el campo.
    pub fn quitar_fila(&self, id: &str) {
        if let Some((f, _, campos)) = self.buscar(id) {
            for c in campos.iter() {
                self.reglas.borrow_mut().remove(c.id.as_str());
            }
            self.filas.remove(f);
        }
    }
    /// Quita solo ese campo y deja el resto de su fila.
    pub fn quitar_campo(&self, id: &str) {
        if let Some((_, k, campos)) = self.buscar(id)
            && let Some(campos) = campos.as_any().downcast_ref::<VecModel<CampoForm>>()
        {
            campos.remove(k);
            self.reglas.borrow_mut().remove(id);
        }
    }
    /// Todo lo escrito, para saber si algo cambió desde que se abrió.
    pub fn huella(&self) -> String {
        let mut h = String::new();
        for fila in self.filas.iter() {
            for c in fila.campos.iter().filter(|c| c.clase != ClaseCampo::Boton) {
                h.push_str(&format!(
                    "{}={}|{}|{}\n",
                    c.id,
                    if c.dinero {
                        con_formato(&c.valor)
                    } else {
                        c.valor.to_string()
                    },
                    c.marcada,
                    c.elegido
                ));
            }
        }
        h
    }
    fn buscar(&self, id: &str) -> Option<(usize, usize, ModelRc<CampoForm>)> {
        self.filas.iter().enumerate().find_map(|(f, fila)| {
            let k = fila.campos.iter().position(|c| c.id == id)?;
            Some((f, k, fila.campos))
        })
    }
    fn campo(&self, id: &str) -> Option<CampoForm> {
        let (_, k, campos) = self.buscar(id)?;
        campos.row_data(k)
    }
    fn cambiar(&self, id: &str, f: impl FnOnce(&mut CampoForm)) {
        if let Some((_, k, campos)) = self.buscar(id)
            && let Some(antes) = campos.row_data(k)
        {
            let mut c = antes.clone();
            f(&mut c);
            if c != antes {
                campos.set_row_data(k, c);
            }
        }
    }
    fn id_en(&self, fila: i32, columna: i32) -> Option<String> {
        let fila = self.filas.row_data(usize::try_from(fila).ok()?)?;
        Some(
            fila.campos
                .row_data(usize::try_from(columna).ok()?)?
                .id
                .to_string(),
        )
    }

    /// Texto de apoyo con lo que se entendió. Vacío si no aporta nada.
    fn interpretar(&self, r: &Regla, valor: &str) -> Option<String> {
        if valor.trim().is_empty() {
            return None;
        }
        match &r.lee {
            Lee::Dinero => formato::leer_pesos(valor)
                .map(formato::pesos)
                .filter(|p| p != valor)
                .map(|p| format!("= {p}")),
            Lee::Cantidad(u) => {
                formato::leer_cantidad(valor).map(|n| format!("= {}", con_unidad(n, u)))
            }
            Lee::Fecha => {
                formato::leer_fecha(valor, self.hoy).map(|f| formato::fecha_leida(f, self.hoy))
            }
            _ => None,
        }
    }

    /// La persona escribió en un campo. Devuelve su identificador.
    pub fn al_escribir(&self, fila: i32, columna: i32) -> Option<String> {
        let id = self.id_en(fila, columna)?;
        let c = self.campo(&id)?;
        let mut reglas = self.reglas.borrow_mut();
        let r = reglas.get_mut(&id)?;
        // Lo que no cabe no entra: ni letra a letra ni pegado, y nada de lo que había se corta.
        if let Some(largo) = r.largo
            && c.valor.chars().count() > largo.max(r.anterior.chars().count())
        {
            let anterior = r.anterior.clone();
            drop(reglas);
            self.cambiar(&id, |c| {
                c.valor = anterior;
                c.ayuda = format!("Máximo {largo} letras").into();
            });
            return Some(id);
        }
        r.anterior = c.valor.clone();
        let ayuda = self.interpretar(r, &c.valor).unwrap_or_default();
        let mut opciones = Vec::new();
        if let Lee::Buscador(fuente) | Lee::Sugerencia(fuente) = &r.lee {
            r.elegido = None;
            r.hallazgos = if c.valor.trim().is_empty() {
                Vec::new()
            } else {
                fuente(c.valor.trim())
            };
            r.hallazgos.truncate(6);
            opciones = r
                .hallazgos
                .iter()
                .map(|h| Opcion {
                    texto: h.texto.as_str().into(),
                    detalle: h.detalle.as_str().into(),
                })
                .collect();
        }
        drop(reglas);
        self.cambiar(&id, |c| {
            c.ayuda = ayuda.into();
            c.error = SharedString::default();
            if !(opciones.is_empty() && c.opciones.row_count() == 0) {
                c.opciones = ModelRc::new(VecModel::from(opciones));
            }
        });
        Some(id)
    }
    /// Entró a un campo: un importe se muestra sin puntos para poder editarlo.
    pub fn al_entrar(&self, fila: i32, columna: i32) {
        let Some(id) = self.id_en(fila, columna) else {
            return;
        };
        *self.enfocado.borrow_mut() = Some(id.clone());
        self.cambiar(&id, |c| {
            if c.dinero
                && let Some(n) = formato::leer_pesos(&c.valor)
            {
                c.valor = n.to_string().into();
            }
        });
    }
    /// Salió de un campo: un importe queda como `$50.000`, sin repetirlo debajo.
    pub fn al_salir(&self, fila: i32, columna: i32) {
        let Some(id) = self.id_en(fila, columna) else {
            return;
        };
        self.enfocado.borrow_mut().take_if(|e| *e == id);
        self.cambiar(&id, |c| {
            if c.dinero {
                c.valor = con_formato(&c.valor).into();
                if c.ayuda == format!("= {}", c.valor) {
                    c.ayuda = SharedString::default();
                }
            }
        });
    }
    /// Eligió una opción del buscador.
    pub fn al_elegir(&self, fila: i32, columna: i32, opcion: i32) -> Option<(String, Hallazgo)> {
        let id = self.id_en(fila, columna)?;
        let h = {
            let mut reglas = self.reglas.borrow_mut();
            let r = reglas.get_mut(&id)?;
            let h = r.hallazgos.get(usize::try_from(opcion).ok()?)?.clone();
            r.elegido = Some(h.id.clone());
            r.hallazgos.clear();
            h
        };
        self.cambiar(&id, |c| {
            c.valor = h.texto.as_str().into();
            c.ayuda = h.detalle.as_str().into();
            c.error = SharedString::default();
            c.opciones = ModelRc::default();
        });
        Some((id, h))
    }

    /// En un buscador deja de haber algo elegido: el texto nuevo no es una elección.
    pub fn poner(&self, id: &str, valor: &str) {
        let es_dinero =
            matches!(self.reglas.borrow().get(id), Some(r) if matches!(r.lee, Lee::Dinero));
        let escribe = self.enfocado.borrow().as_deref() == Some(id);
        let valor = &if es_dinero && !escribe {
            con_formato(valor)
        } else {
            valor.to_string()
        };
        let mut buscador = false;
        if let Some(r) = self.reglas.borrow_mut().get_mut(id) {
            r.anterior = valor.into();
            if matches!(r.lee, Lee::Buscador(_)) {
                r.elegido = None;
                r.hallazgos.clear();
                buscador = true;
            }
        }
        let ayuda = self
            .reglas
            .borrow()
            .get(id)
            .and_then(|r| self.interpretar(r, valor))
            .unwrap_or_default();
        self.cambiar(id, |c| {
            c.valor = valor.into();
            c.ayuda = ayuda.into();
            c.error = SharedString::default();
            if buscador {
                c.opciones = ModelRc::default();
            }
        });
    }
    pub fn elegir(&self, id: &str, elegido: &str, texto: &str) {
        if let Some(r) = self.reglas.borrow_mut().get_mut(id) {
            r.elegido = Some(elegido.into());
            r.hallazgos.clear();
        }
        self.cambiar(id, |c| {
            c.valor = texto.into();
            c.ayuda = SharedString::default();
            c.error = SharedString::default();
            c.opciones = ModelRc::default();
        });
    }
    pub fn unidad(&self, id: &str, unidad: &str) {
        if let Some(r) = self.reglas.borrow_mut().get_mut(id) {
            r.lee = Lee::Cantidad(unidad.into());
        }
        let valor = self.texto(id);
        self.poner(id, &valor);
    }
    pub fn rotular(&self, id: &str, etiqueta: &str) {
        self.cambiar(id, |c| c.etiqueta = etiqueta.into());
    }
    pub fn ayuda(&self, id: &str, ayuda: &str) {
        self.cambiar(id, |c| c.ayuda = ayuda.into());
    }
    pub fn error(&self, id: &str, error: &str) {
        self.cambiar(id, |c| c.error = error.into());
    }

    pub fn existe(&self, id: &str) -> bool {
        self.reglas.borrow().contains_key(id)
    }
    /// Un campo de una línea nunca devuelve saltos: al pegar pueden venir.
    pub fn texto(&self, id: &str) -> String {
        self.campo(id)
            .map(|c| match c.clase {
                ClaseCampo::Parrafo => c.valor.trim().to_string(),
                _ => c.valor.split_whitespace().collect::<Vec<_>>().join(" "),
            })
            .unwrap_or_default()
    }
    /// Sin recortar: en una contraseña los espacios cuentan.
    pub fn secreto(&self, id: &str) -> String {
        self.campo(id)
            .map(|c| c.valor.to_string())
            .unwrap_or_default()
    }
    pub fn marcada(&self, id: &str) -> bool {
        self.campo(id).is_some_and(|c| c.marcada)
    }
    pub fn segmento(&self, id: &str) -> usize {
        self.campo(id)
            .and_then(|c| usize::try_from(c.elegido).ok())
            .unwrap_or(0)
    }
    pub fn dinero(&self, id: &str) -> Option<i64> {
        formato::leer_pesos(&self.texto(id))
    }
    pub fn cantidad(&self, id: &str) -> Option<i64> {
        formato::leer_cantidad(&self.texto(id))
    }
    pub fn entero(&self, id: &str) -> Option<i64> {
        formato::leer_pesos(&self.texto(id))
    }
    pub fn fecha(&self, id: &str) -> Option<NaiveDate> {
        formato::leer_fecha(&self.texto(id), self.hoy)
    }
    pub fn id_elegido(&self, id: &str) -> Option<String> {
        self.reglas.borrow().get(id)?.elegido.clone()
    }

    /// Marca los errores y dice si se puede guardar.
    pub fn validar(&self) -> bool {
        let mut errores = Vec::new();
        for (id, r) in self.reglas.borrow().iter() {
            let valor = self.texto(id);
            let vacio = valor.is_empty();
            let error = match &r.lee {
                Lee::Nada => None,
                _ if vacio && !r.obligatorio => None,
                Lee::Texto | Lee::Sugerencia(_) => vacio.then_some("Falta completar este dato"),
                Lee::Buscador(_) => r.elegido.is_none().then_some(if vacio {
                    "Elige una opción"
                } else {
                    "Elige una opción de la lista"
                }),
                Lee::Dinero => match formato::leer_pesos(&valor) {
                    None => Some("Escribe un importe, por ejemplo 12.500"),
                    Some(n) if n > r.tope => Some("Es demasiado grande"),
                    Some(0) if r.positivo => Some("Tiene que ser mayor que cero"),
                    _ => None,
                },
                Lee::Cantidad(_) => match formato::leer_cantidad(&valor) {
                    None => Some("Escribe una cantidad, por ejemplo 1,5"),
                    Some(n) if n > r.tope => Some("Es demasiado grande"),
                    Some(0) if r.positivo => Some("Tiene que ser mayor que cero"),
                    _ => None,
                },
                Lee::Entero => match formato::leer_pesos(&valor) {
                    None => Some("Escribe un número entero"),
                    Some(n) if n > r.tope => Some("Es demasiado grande"),
                    Some(0) if r.positivo => Some("Tiene que ser mayor que cero"),
                    _ => None,
                },
                Lee::Fecha => formato::leer_fecha(&valor, self.hoy)
                    .is_none()
                    .then_some("Escribe día y mes, por ejemplo 8/1"),
            };
            if let Some(e) = error {
                errores.push((id.clone(), e));
            }
        }
        for (id, e) in &errores {
            self.error(id, e);
        }
        errores.is_empty()
    }
}

/// `50000` -> `$50.000`. Lo que no se entiende queda igual.
fn con_formato(valor: &str) -> String {
    formato::leer_pesos(valor).map_or_else(|| valor.to_string(), formato::pesos)
}
/// Fecha para un campo: `24/12/2026`.
pub fn fecha_campo(f: NaiveDate) -> String {
    f.format("%d/%m/%Y").to_string()
}
/// Cantidad para un campo, sin unidad ni puntos de miles.
pub fn cantidad_campo(milesimas: i64) -> String {
    formato::cantidad(milesimas, "").replace('.', "")
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn hoy() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 24).unwrap_or_default()
    }
    fn telas() -> Fuente {
        Rc::new(|t| {
            ["Lino crudo", "Lino negro", "Seda"]
                .iter()
                .filter(|n| n.to_lowercase().contains(&t.to_lowercase()))
                .map(|n| Hallazgo {
                    id: format!("id-{n}"),
                    texto: (*n).into(),
                    detalle: "quedan 2 m".into(),
                })
                .collect()
        })
    }
    fn escribir(f: &Form, fila: usize, columna: usize, texto: &str) {
        let campos = f.filas.row_data(fila).unwrap().campos;
        let mut c = campos.row_data(columna).unwrap();
        c.valor = texto.into();
        campos.set_row_data(columna, c);
        f.al_escribir(fila as i32, columna as i32);
    }

    #[test]
    fn muestra_lo_interpretado_como_en_chile() {
        let f = Form::new(
            hoy(),
            vec![vec![
                Campo::dinero("d", ""),
                Campo::cantidad("c", "", "m"),
                Campo::fecha("f", ""),
            ]],
        );
        for (texto, ayuda) in [("1.500", "= $1.500"), ("1500", "= $1.500"), ("1,5", "")] {
            escribir(&f, 0, 0, texto);
            assert_eq!(f.campo("d").unwrap().ayuda, ayuda, "dinero {texto}");
        }
        for (texto, ayuda) in [
            ("1.500", "= 1.500 m"),
            ("1500", "= 1.500 m"),
            ("1,5", "= 1,5 m"),
            ("1.5", "= 1,5 m"),
        ] {
            escribir(&f, 0, 1, texto);
            assert_eq!(f.campo("c").unwrap().ayuda, ayuda, "cantidad {texto}");
        }
        escribir(&f, 0, 2, "8/1");
        assert_eq!(f.campo("f").unwrap().ayuda, "vie 8 ene 2027");
    }

    #[test]
    fn la_ayuda_de_una_fecha_no_habla_de_atraso_y_muestra_el_ano() {
        let f = Form::new(hoy(), vec![vec![Campo::fecha("f", "")]]);
        for (texto, ayuda) in [
            ("24/12", "hoy"),
            ("25/12", "mañana"),
            ("23/12", "ayer"),
            ("22/12", "mar 22 dic 2026"),
            ("24/12/2062", "dom 24 dic 2062"),
        ] {
            escribir(&f, 0, 0, texto);
            assert_eq!(f.campo("f").unwrap().ayuda, ayuda, "fecha {texto}");
        }
    }

    #[test]
    fn elegir_limpia_el_error_y_las_sugerencias() {
        let f = Form::new(
            hoy(),
            vec![vec![Campo::buscador("t", "", telas()).obligatorio()]],
        );
        escribir(&f, 0, 0, "lino");
        assert!(!f.validar());
        f.elegir("t", "id-Seda", "Seda");
        let c = f.campo("t").unwrap();
        assert_eq!((c.error.as_str(), c.opciones.row_count()), ("", 0));
        assert!(f.al_elegir(0, 0, 0).is_none(), "quedó una búsqueda vieja");
        assert_eq!(f.id_elegido("t").as_deref(), Some("id-Seda"));
    }

    #[test]
    fn poner_en_un_buscador_quita_lo_elegido() {
        let f = Form::new(
            hoy(),
            vec![vec![Campo::buscador("t", "", telas()).obligatorio()]],
        );
        for texto in ["", "Seda"] {
            escribir(&f, 0, 0, "lino");
            f.al_elegir(0, 0, 0).unwrap();
            f.poner("t", texto);
            assert_eq!(f.id_elegido("t"), None, "{texto}");
            assert!(!f.validar(), "{texto}");
        }
    }

    #[test]
    fn validar_marca_cada_error_y_al_escribir_se_borra() {
        let f = Form::new(
            hoy(),
            vec![vec![
                Campo::texto("n", "").obligatorio(),
                Campo::dinero("d", "").positivo(),
                Campo::texto("opcional", ""),
            ]],
        );
        escribir(&f, 0, 1, "0");
        assert!(!f.validar());
        assert_eq!(f.campo("n").unwrap().error, "Falta completar este dato");
        assert_eq!(f.campo("d").unwrap().error, "Tiene que ser mayor que cero");
        escribir(&f, 0, 0, "Lino");
        assert_eq!(f.campo("n").unwrap().error, "");
        escribir(&f, 0, 1, "100");
        assert!(f.validar());
    }

    #[test]
    fn el_buscador_exige_elegir_y_reescribir_quita_lo_elegido() {
        let f = Form::new(
            hoy(),
            vec![vec![Campo::buscador("t", "", telas()).obligatorio()]],
        );
        escribir(&f, 0, 0, "lino");
        assert_eq!(f.campo("t").unwrap().opciones.row_count(), 2);
        assert!(!f.validar());
        let (_, h) = f.al_elegir(0, 0, 1).unwrap();
        assert_eq!(h.id, "id-Lino negro");
        assert_eq!(f.texto("t"), "Lino negro");
        assert_eq!(f.campo("t").unwrap().opciones.row_count(), 0);
        assert!(f.validar());
        escribir(&f, 0, 0, "seda");
        assert_eq!(f.id_elegido("t"), None);
        assert!(f.al_elegir(0, 0, 9).is_none());
    }

    #[test]
    fn insertar_y_quitar_filas_conserva_las_demas() {
        let f = Form::new(
            hoy(),
            vec![
                vec![Campo::texto("a", "").valor("1")],
                vec![Campo::boton("mas", "Agregar")],
            ],
        );
        f.insertar(
            f.posicion("mas").unwrap(),
            vec![Campo::texto("b", "").valor("2").obligatorio()],
        );
        assert_eq!(
            (f.posicion("a"), f.posicion("b"), f.posicion("mas")),
            (Some(0), Some(1), Some(2))
        );
        f.poner("b", "");
        assert!(!f.validar());
        f.quitar_fila("b");
        assert!(f.validar());
        assert_eq!(f.texto("a"), "1");
        assert!(!f.existe("b"));
    }

    #[test]
    fn no_deja_escribir_mas_que_el_largo_maximo_y_no_pierde_nada() {
        let f = Form::new(
            hoy(),
            vec![vec![Campo::texto("n", "").largo(5).valor("abc")]],
        );
        escribir(&f, 0, 0, "abcde");
        assert_eq!(f.texto("n"), "abcde");
        // Una letra de más en el medio, o un texto pegado que no cabe: se queda como estaba.
        for de_mas in ["abXcde", "abcdefghij"] {
            escribir(&f, 0, 0, de_mas);
            assert_eq!(f.texto("n"), "abcde", "{de_mas}");
            assert_eq!(f.campo("n").unwrap().ayuda, "Máximo 5 letras");
        }
        escribir(&f, 0, 0, "abcd");
        assert_eq!(
            (f.texto("n"), f.campo("n").unwrap().ayuda.to_string()),
            ("abcd".into(), String::new())
        );
        // Algo más largo que llegó de antes se puede acortar de a poco.
        let f = Form::new(
            hoy(),
            vec![vec![Campo::texto("n", "").largo(3).valor("ññññññ")]],
        );
        escribir(&f, 0, 0, "ñññññ");
        assert_eq!(f.texto("n"), "ñññññ");
        escribir(&f, 0, 0, "ññññññ");
        assert_eq!(f.texto("n"), "ñññññ");
    }

    #[test]
    fn los_campos_de_la_app_toman_el_largo_del_contrato() {
        for (id, largo) in [
            ("nombre", 200),
            ("clienta", 200),
            ("que-1", 200),
            ("telefono", 100),
            ("nota", 1_000),
            ("notas", 4_000),
            ("mn-7", 100),
            ("equipo", 60),
        ] {
            assert_eq!(largo_de(id), Some(largo), "{id}");
        }
        assert_eq!(largo_de("precio-1"), None);
    }

    #[test]
    fn cantidad_para_campo_se_vuelve_a_leer_igual() {
        for n in [1, 500, 1500, 1_500_000, 12_345_678] {
            assert_eq!(formato::leer_cantidad(&cantidad_campo(n)), Some(n));
        }
    }

    #[test]
    fn un_importe_lleva_puntos_al_salir_y_los_pierde_al_entrar() {
        let f = Form::new(hoy(), vec![vec![Campo::dinero("d", "").valor("50000")]]);
        let ver = || (f.texto("d"), f.campo("d").unwrap().ayuda.to_string());
        assert_eq!(ver(), ("$50.000".into(), String::new()));
        let huella = f.huella();
        f.al_entrar(0, 0);
        assert_eq!(f.texto("d"), "50000");
        assert_eq!(f.huella(), huella, "entrar a un campo no es un cambio");
        f.poner("d", "62000");
        assert_eq!(
            f.texto("d"),
            "62000",
            "no se le mueve el texto mientras escribe"
        );
        escribir(&f, 0, 0, "1.5");
        f.al_salir(0, 0);
        assert_eq!(
            f.texto("d"),
            "1.5",
            "lo que no se entiende queda como lo escribió"
        );
        assert!(!f.validar());
        f.al_entrar(0, 0);
        escribir(&f, 0, 0, "7000");
        assert_eq!(ver().1, "= $7.000");
        f.al_salir(0, 0);
        assert_eq!(ver(), ("$7.000".into(), String::new()));
        assert_eq!(f.dinero("d"), Some(7000));
    }
}
