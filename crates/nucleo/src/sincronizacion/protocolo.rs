//! Lo que viaja: peticiones, respuestas y los cuerpos de las rutas (§4).

use std::fmt;

use zeroize::Zeroizing;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Metodo {
    Get,
    Post,
    Delete,
}

/// No se pudo hablar con el servidor, o la respuesta no llegó entera.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SinRed;

#[derive(Clone, PartialEq, Eq)]
pub struct Respuesta {
    pub estado: u16,
    pub cuerpo: Vec<u8>,
}

impl fmt::Debug for Respuesta {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Respuesta {{ estado: {} }}", self.estado)
    }
}

/// Quien hace la red. No sigue redirecciones: la llave no debe ir a otra parte.
pub trait Transporte {
    /// `url` es completa; `autorizacion`, el valor entero del encabezado `Authorization`.
    fn pedir(
        &self,
        metodo: Metodo,
        url: &str,
        autorizacion: Option<&str>,
        cuerpo: Option<&[u8]>,
    ) -> Result<Respuesta, SinRed>;
}

/// Una petición lista. Se puede llevar a otro hilo; lleva secretos, que no salen al
/// imprimirla y se borran de memoria.
pub struct Peticion {
    pub(crate) metodo: Metodo,
    pub(crate) url: String,
    pub(crate) autorizacion: Option<Zeroizing<String>>,
    pub(crate) cuerpo: Option<Zeroizing<Vec<u8>>>,
}

impl Peticion {
    pub fn enviar(&self, transporte: &dyn Transporte) -> Result<Respuesta, SinRed> {
        transporte.pedir(
            self.metodo,
            &self.url,
            self.autorizacion.as_deref().map(String::as_str),
            self.cuerpo.as_deref().map(Vec::as_slice),
        )
    }
}

impl fmt::Debug for Peticion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // La consulta de la URL solo lleva la generación y la posición.
        write!(f, "Peticion {{ {:?} {} }}", self.metodo, self.url)
    }
}

// ---------- Cuerpos de las rutas ----------

use serde::{Deserialize, Serialize};

pub(super) const TOPE_OPERACIONES: usize = 200;
pub(super) const TOPE_CIFRADO: usize = 65_536;
/// El millón de bytes por envío, menos lo que ocupa la envoltura.
pub(super) const TOPE_ENVIO: usize = 999_900;

#[derive(Serialize)]
pub(super) struct AEquipo<'a> {
    pub id: &'a str,
    pub huella: String,
    pub nombre: String,
}

#[derive(Serialize)]
pub(super) struct Crear<'a> {
    pub codigo: &'a str,
    pub espacio: &'a str,
    pub recuperacion: String,
    pub equipo: AEquipo<'a>,
}

#[derive(Serialize)]
pub(super) struct Vincular<'a> {
    pub espacio: &'a str,
    pub invitacion: &'a str,
    pub equipo: AEquipo<'a>,
}

#[derive(Serialize)]
pub(super) struct Recuperar<'a> {
    pub espacio: &'a str,
    pub codigo: &'a str,
    pub equipo: AEquipo<'a>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Cifrada {
    pub id: String,
    pub c: String,
}

#[derive(Serialize)]
pub(super) struct Envio<'a> {
    pub generacion: i64,
    pub operaciones: &'a [Cifrada],
}

#[derive(Deserialize)]
pub(super) struct Entrega {
    pub hora: i64,
    pub operaciones: Vec<Cifrada>,
    pub hasta: i64,
    pub mas: bool,
}

#[derive(Deserialize)]
pub(super) struct Registrado {
    pub generacion: i64,
    pub hora: i64,
}

#[derive(Deserialize)]
pub(super) struct Enviado {
    pub generacion: i64,
    /// Al abrir una preparación el servidor no la manda.
    #[serde(default)]
    pub hora: Option<i64>,
}

#[derive(Deserialize)]
pub(super) struct Confirmada {
    pub posteriores: u64,
}

#[derive(Deserialize)]
pub(super) struct Invitada {
    pub vence: i64,
}

#[derive(Deserialize)]
pub(super) struct Equipos {
    pub equipos: Vec<DeEquipo>,
}

#[derive(Deserialize)]
pub(super) struct DeEquipo {
    pub id: String,
    pub nombre: String,
    pub creado: i64,
    pub visto: i64,
}

/// Qué respondió el servidor. Lo que destruye algo (dejar de sincronizar, vaciar) exige su
/// cuerpo de error: un portal de una red pública también contesta 401.
pub(super) enum Servido<'a> {
    Bien(&'a [u8]),
    SinAcceso,
    Generacion(i64),
    Reemplazo,
    YaExiste,
    Invalido,
    NoExiste,
    MuyGrande,
    Espera,
    Otro,
}

pub(super) fn entender(r: &Respuesta) -> Servido<'_> {
    #[derive(Deserialize)]
    struct Error {
        error: String,
        generacion: Option<i64>,
    }
    if matches!(r.estado, 200 | 201 | 204) {
        return Servido::Bien(&r.cuerpo);
    }
    if r.estado == 429 {
        return Servido::Espera;
    }
    let Ok(e) = serde_json::from_slice::<Error>(&r.cuerpo) else {
        return Servido::Otro;
    };
    match (r.estado, e.error.as_str()) {
        (401, "sin_acceso") => Servido::SinAcceso,
        (409, "generacion") => e.generacion.map_or(Servido::Otro, Servido::Generacion),
        (409, "reemplazo") => Servido::Reemplazo,
        (409, "ya_existe") => Servido::YaExiste,
        (400, "pedido_invalido") => Servido::Invalido,
        (404, "no_existe") => Servido::NoExiste,
        (413, "muy_grande") => Servido::MuyGrande,
        _ => Servido::Otro,
    }
}
