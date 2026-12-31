//! Un servidor falso en memoria que cumple `SINCRONIZACION.md` §4: rutas y formas exactas,
//! topes, generaciones en preparación, 401, 409 y repeticiones.

#![allow(dead_code)]

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Mutex;

use nucleo::sincronizacion::{Metodo, Respuesta, SinRed, Transporte, huella};
use serde_json::{Value, json};

pub const DIRECCION: &str = "https://taller.prueba";
pub const INSTALACION: &str = "codigo-de-instalacion";
const DIEZ_MINUTOS: i64 = 10 * 60 * 1000;

#[derive(Default, Clone)]
pub struct Generacion {
    pub operaciones: Vec<(String, String)>,
    ids: HashSet<String>,
}

impl Generacion {
    fn agregar(&mut self, id: String, c: String) -> bool {
        let nueva = self.ids.insert(id.clone());
        if nueva {
            self.operaciones.push((id, c));
        }
        nueva
    }
}

pub struct Credencial {
    espacio: String,
    huella: String,
    nombre: String,
    revocada: bool,
    /// La generación que abrió y todavía no confirma ni abandona.
    preparando: Option<i64>,
}

pub struct Espacio {
    pub generacion: i64,
    pub vigente: Generacion,
    /// Quién la abrió y lo enviado.
    pub preparacion: Option<(String, Generacion)>,
    recuperacion: String,
    invitacion: Option<(String, i64, Option<String>)>,
    confirmada_por: Option<String>,
    posteriores: u64,
}

#[derive(Default)]
pub struct Estado {
    pub espacios: BTreeMap<String, Espacio>,
    credenciales: HashMap<String, Credencial>,
    /// Método y ruta, sin la consulta.
    pub pedidas: Vec<String>,
    /// Cuánto se adelanta la hora del servidor.
    pub desfase: i64,
    /// Cuántas operaciones trae como máximo una entrega; 0 son las 200 del contrato.
    pub por_entrega: usize,
    /// Cuántas admite por envío antes de contestar 413; 0 son las 200 del contrato.
    pub por_envio: usize,
}

#[derive(Default)]
pub struct Servidor {
    estado: Mutex<Estado>,
}

fn ahora() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn ok(estado: u16, cuerpo: Value) -> Respuesta {
    Respuesta {
        estado,
        cuerpo: if estado == 204 {
            Vec::new()
        } else {
            cuerpo.to_string().into_bytes()
        },
    }
}

fn error(estado: u16, codigo: &str) -> Respuesta {
    ok(estado, json!({"error": codigo}))
}

fn de_generacion(vigente: i64) -> Respuesta {
    ok(409, json!({"error": "generacion", "generacion": vigente}))
}

type Fallo = Result<Respuesta, Respuesta>;

fn invalido() -> Respuesta {
    error(400, "pedido_invalido")
}

/// El objeto trae exactamente esas claves.
fn objeto<'a>(
    v: &'a Value,
    claves: &[&str],
) -> Result<&'a serde_json::Map<String, Value>, Respuesta> {
    let objeto = v.as_object().ok_or_else(invalido)?;
    let vale = objeto.len() == claves.len() && claves.iter().all(|c| objeto.contains_key(*c));
    vale.then_some(objeto).ok_or_else(invalido)
}

fn texto(v: &Value) -> Result<&str, Respuesta> {
    v.as_str().ok_or_else(invalido)
}

fn uuid(v: &Value, version: u8) -> Result<String, Respuesta> {
    let t = texto(v)?;
    let forma = t.len() == 36
        && t.bytes().enumerate().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => c == b'-',
            14 => c == b'0' + version,
            19 => matches!(c, b'8' | b'9' | b'a' | b'b'),
            _ => matches!(c, b'0'..=b'9' | b'a'..=b'f'),
        });
    forma.then(|| t.to_owned()).ok_or_else(invalido)
}

fn base64url(v: &Value, tope: usize) -> Result<String, Respuesta> {
    let t = texto(v)?;
    if t.len() > tope {
        return Err(error(413, "muy_grande"));
    }
    let vale = !t.is_empty()
        && t.bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_');
    vale.then(|| t.to_owned()).ok_or_else(invalido)
}

fn huella_valida(v: &Value) -> Result<String, Respuesta> {
    let t = texto(v)?;
    let vale = t.len() == 64 && t.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'));
    vale.then(|| t.to_owned()).ok_or_else(invalido)
}

impl Servidor {
    pub fn con<T>(&self, f: impl FnOnce(&mut Estado) -> T) -> T {
        f(&mut self.estado.lock().unwrap())
    }

    pub fn pedidas(&self) -> Vec<String> {
        self.con(|e| e.pedidas.clone())
    }

    /// El único espacio.
    pub fn espacio<T>(&self, f: impl FnOnce(&mut Espacio) -> T) -> T {
        self.con(|e| {
            assert_eq!(e.espacios.len(), 1);
            f(e.espacios.values_mut().next().unwrap())
        })
    }

    pub fn ids(&self) -> Vec<String> {
        self.espacio(|e| {
            e.vigente
                .operaciones
                .iter()
                .map(|(id, _)| id.clone())
                .collect()
        })
    }
}

impl Estado {
    fn registrar(
        &mut self,
        espacio: &str,
        equipo: &Value,
    ) -> Result<(String, String, String), Respuesta> {
        let equipo = objeto(equipo, &["id", "huella", "nombre"])?;
        let _ = espacio;
        Ok((
            uuid(&equipo["id"], 4)?,
            huella_valida(&equipo["huella"])?,
            base64url(&equipo["nombre"], 1_000)?,
        ))
    }

    /// El registro repetido con la misma credencial y huella.
    fn repetido(
        &self,
        espacio: &str,
        id: &str,
        huella: &str,
    ) -> Result<Option<Respuesta>, Respuesta> {
        match self.credenciales.get(id) {
            None => Ok(None),
            Some(c) if c.espacio == espacio && c.huella == huella && !c.revocada => {
                let generacion = self.espacios[espacio].generacion;
                Ok(Some(ok(
                    201,
                    json!({"generacion": generacion, "hora": ahora() + self.desfase}),
                )))
            }
            Some(_) => Err(error(401, "sin_acceso")),
        }
    }

    fn anotar_credencial(&mut self, espacio: &str, (id, huella, nombre): (String, String, String)) {
        self.credenciales.insert(
            id,
            Credencial {
                espacio: espacio.to_owned(),
                huella,
                nombre,
                revocada: false,
                preparando: None,
            },
        );
    }

    fn autenticar(&self, autorizacion: Option<&str>) -> Result<String, Respuesta> {
        let sin = || error(401, "sin_acceso");
        let (id, secreto) = autorizacion
            .and_then(|a| a.strip_prefix("Bearer "))
            .and_then(|a| a.split_once('.'))
            .ok_or_else(sin)?;
        let c = self.credenciales.get(id).ok_or_else(sin)?;
        (secreto.len() == 43 && c.huella == huella(secreto) && !c.revocada)
            .then(|| id.to_owned())
            .ok_or_else(sin)
    }

    fn atender(
        &mut self,
        metodo: Metodo,
        ruta: &str,
        consulta: &str,
        auth: Option<&str>,
        cuerpo: Value,
        bytes: usize,
    ) -> Fallo {
        let hora = ahora() + self.desfase;
        match (metodo, ruta) {
            (Metodo::Post, "/v1/espacios") => {
                let c = objeto(&cuerpo, &["codigo", "espacio", "recuperacion", "equipo"])?;
                let espacio = uuid(&c["espacio"], 4)?;
                let recuperacion = huella_valida(&c["recuperacion"])?;
                let equipo = self.registrar(&espacio, &c["equipo"])?;
                if texto(&c["codigo"])? != INSTALACION {
                    return Err(error(401, "sin_acceso"));
                }
                if self.espacios.contains_key(&espacio) {
                    return match self.repetido(&espacio, &equipo.0, &equipo.1)? {
                        Some(r) => Ok(r),
                        None => Err(error(409, "ya_existe")),
                    };
                }
                self.espacios.insert(
                    espacio.clone(),
                    Espacio {
                        generacion: 1,
                        vigente: Generacion::default(),
                        preparacion: None,
                        recuperacion,
                        invitacion: None,
                        confirmada_por: None,
                        posteriores: 0,
                    },
                );
                self.anotar_credencial(&espacio, equipo);
                Ok(ok(201, json!({"generacion": 1, "hora": hora})))
            }
            (Metodo::Post, "/v1/equipos") => {
                let c = objeto(&cuerpo, &["espacio", "invitacion", "equipo"])?;
                let espacio = uuid(&c["espacio"], 4)?;
                let invitacion = huella(texto(&c["invitacion"])?);
                let equipo = self.registrar(&espacio, &c["equipo"])?;
                if !self.espacios.contains_key(&espacio) {
                    return Err(error(401, "sin_acceso"));
                }
                if let Some(r) = self.repetido(&espacio, &equipo.0, &equipo.1)? {
                    return Ok(r);
                }
                let e = self.espacios.get_mut(&espacio).unwrap();
                match &mut e.invitacion {
                    Some((h, vence, usada))
                        if *h == invitacion && *vence >= hora && usada.is_none() =>
                    {
                        *usada = Some(equipo.0.clone());
                    }
                    _ => return Err(error(401, "sin_acceso")),
                }
                let generacion = e.generacion;
                self.anotar_credencial(&espacio, equipo);
                Ok(ok(201, json!({"generacion": generacion, "hora": hora})))
            }
            (Metodo::Post, "/v1/recuperar") => {
                let c = objeto(&cuerpo, &["espacio", "codigo", "equipo"])?;
                let espacio = uuid(&c["espacio"], 4)?;
                let codigo = huella(texto(&c["codigo"])?);
                let equipo = self.registrar(&espacio, &c["equipo"])?;
                let Some(e) = self.espacios.get(&espacio) else {
                    return Err(error(401, "sin_acceso"));
                };
                if let Some(r) = self.repetido(&espacio, &equipo.0, &equipo.1)? {
                    return Ok(r);
                }
                if e.recuperacion != codigo {
                    return Err(error(401, "sin_acceso"));
                }
                let generacion = e.generacion;
                self.anotar_credencial(&espacio, equipo);
                Ok(ok(201, json!({"generacion": generacion, "hora": hora})))
            }
            _ => self.con_llave(metodo, ruta, consulta, auth, cuerpo, bytes, hora),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn con_llave(
        &mut self,
        metodo: Metodo,
        ruta: &str,
        consulta: &str,
        auth: Option<&str>,
        cuerpo: Value,
        bytes: usize,
        hora: i64,
    ) -> Fallo {
        let yo = self.autenticar(auth)?;
        let espacio = self.credenciales[&yo].espacio.clone();
        let por_entrega = if self.por_entrega == 0 {
            200
        } else {
            self.por_entrega
        };
        match (metodo, ruta) {
            (Metodo::Post, "/v1/invitaciones") => {
                let c = objeto(&cuerpo, &["huella"])?;
                let h = huella_valida(&c["huella"])?;
                let vence = hora + DIEZ_MINUTOS;
                self.espacios.get_mut(&espacio).unwrap().invitacion = Some((h, vence, None));
                Ok(ok(201, json!({"vence": vence})))
            }
            (Metodo::Get, "/v1/equipos") => {
                let equipos: Vec<Value> = self
                    .credenciales
                    .iter()
                    .filter(|(_, c)| c.espacio == espacio && !c.revocada)
                    .map(|(id, c)| json!({"id": id, "nombre": c.nombre, "creado": hora, "visto": hora}))
                    .collect();
                Ok(ok(200, json!({"equipos": equipos})))
            }
            (Metodo::Delete, ruta) if ruta.starts_with("/v1/equipos/") => {
                let id = &ruta["/v1/equipos/".len()..];
                match self.credenciales.get_mut(id) {
                    Some(c) if c.espacio == espacio => {
                        c.revocada = true;
                        Ok(ok(204, Value::Null))
                    }
                    _ => Err(error(404, "no_existe")),
                }
            }
            (Metodo::Post, "/v1/operaciones") => {
                if bytes > 1_000_000 {
                    return Err(error(413, "muy_grande"));
                }
                let c = objeto(&cuerpo, &["generacion", "operaciones"])?;
                let generacion = c["generacion"].as_i64().ok_or_else(invalido)?;
                let lista = c["operaciones"].as_array().ok_or_else(invalido)?;
                if lista.len()
                    > if self.por_envio == 0 {
                        200
                    } else {
                        self.por_envio
                    }
                {
                    return Err(error(413, "muy_grande"));
                }
                let mut operaciones = Vec::new();
                for o in lista {
                    let o = objeto(o, &["id", "c"])?;
                    operaciones.push((uuid(&o["id"], 7)?, base64url(&o["c"], 65_536)?));
                }
                let preparando = self.credenciales[&yo].preparando;
                let e = self.espacios.get_mut(&espacio).unwrap();
                if preparando == Some(generacion) || generacion > e.generacion {
                    match &mut e.preparacion {
                        Some((de, g)) if *de == yo && generacion == e.generacion + 1 => {
                            for (id, c) in operaciones {
                                g.agregar(id, c);
                            }
                        }
                        _ => return Err(error(409, "reemplazo")),
                    }
                } else if generacion == e.generacion {
                    for (id, c) in operaciones {
                        if e.vigente.agregar(id, c) && e.preparacion.is_some() {
                            e.posteriores += 1;
                        }
                    }
                } else {
                    return Err(de_generacion(e.generacion));
                }
                Ok(ok(200, json!({"generacion": generacion, "hora": hora})))
            }
            (Metodo::Get, "/v1/operaciones") => {
                let mut parametros = consulta.split('&').filter_map(|p| p.split_once('='));
                let (Some(("generacion", g)), Some(("desde", desde)), None) =
                    (parametros.next(), parametros.next(), parametros.next())
                else {
                    return Err(invalido());
                };
                let generacion: i64 = g.parse().map_err(|_| invalido())?;
                let desde: usize = desde.parse().map_err(|_| invalido())?;
                // Pedir operaciones es abandonar el reemplazo propio.
                self.credenciales.get_mut(&yo).unwrap().preparando = None;
                let e = self.espacios.get_mut(&espacio).unwrap();
                if e.preparacion.as_ref().is_some_and(|(de, _)| *de == yo) {
                    e.preparacion = None;
                }
                if generacion != e.generacion {
                    return Err(de_generacion(e.generacion));
                }
                let mut operaciones = Vec::new();
                let mut caracteres = 0;
                for (id, c) in e.vigente.operaciones.iter().skip(desde).take(por_entrega) {
                    caracteres += c.len();
                    if caracteres > 1_000_000 && !operaciones.is_empty() {
                        break;
                    }
                    operaciones.push(json!({"id": id, "c": c}));
                }
                let hasta = desde + operaciones.len();
                let mas = hasta < e.vigente.operaciones.len();
                Ok(ok(
                    200,
                    json!({"generacion": generacion, "hora": hora, "operaciones": operaciones, "hasta": hasta, "mas": mas}),
                ))
            }
            (Metodo::Post, "/v1/generaciones") => {
                let c = objeto(&cuerpo, &["generacion"])?;
                let generacion = c["generacion"].as_i64().ok_or_else(invalido)?;
                let e = self.espacios.get_mut(&espacio).unwrap();
                if generacion != e.generacion {
                    return Err(de_generacion(e.generacion));
                }
                if !e.preparacion.as_ref().is_some_and(|(de, _)| *de == yo) {
                    e.preparacion = Some((yo.clone(), Generacion::default()));
                    e.posteriores = 0;
                }
                self.credenciales.get_mut(&yo).unwrap().preparando = Some(generacion + 1);
                Ok(ok(201, json!({"generacion": generacion + 1})))
            }
            (Metodo::Post, ruta) if ruta.starts_with("/v1/generaciones/") => {
                objeto(&cuerpo, &[])?;
                let generacion: i64 = ruta
                    .strip_prefix("/v1/generaciones/")
                    .and_then(|r| r.strip_suffix("/confirmar"))
                    .and_then(|r| r.parse().ok())
                    .ok_or_else(invalido)?;
                let e = self.espacios.get_mut(&espacio).unwrap();
                if e.generacion == generacion && e.confirmada_por.as_deref() == Some(&yo) {
                } else {
                    match e.preparacion.take() {
                        Some((de, g)) if de == yo && generacion == e.generacion + 1 => {
                            e.generacion = generacion;
                            e.vigente = g;
                            e.confirmada_por = Some(yo.clone());
                        }
                        otra => {
                            e.preparacion = otra;
                            return Err(error(409, "reemplazo"));
                        }
                    }
                }
                let posteriores = e.posteriores;
                self.credenciales.get_mut(&yo).unwrap().preparando = None;
                Ok(ok(
                    200,
                    json!({"generacion": generacion, "hora": hora, "posteriores": posteriores}),
                ))
            }
            _ => Err(error(404, "no_existe")),
        }
    }
}

impl Transporte for Servidor {
    fn pedir(
        &self,
        metodo: Metodo,
        url: &str,
        autorizacion: Option<&str>,
        cuerpo: Option<&[u8]>,
    ) -> Result<Respuesta, SinRed> {
        let ruta = url.strip_prefix(DIRECCION).expect("otra dirección");
        let (ruta, consulta) = ruta.split_once('?').unwrap_or((ruta, ""));
        let bytes = cuerpo.map_or(0, <[u8]>::len);
        let cuerpo = match cuerpo {
            Some(c) => serde_json::from_slice(c).unwrap_or(Value::Null),
            None => Value::Null,
        };
        let mut estado = self.estado.lock().unwrap();
        estado.pedidas.push(format!("{metodo:?} {ruta}"));
        Ok(estado
            .atender(metodo, ruta, consulta, autorizacion, cuerpo, bytes)
            .unwrap_or_else(|e| e))
    }
}
