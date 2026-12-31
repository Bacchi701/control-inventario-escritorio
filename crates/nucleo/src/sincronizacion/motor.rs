//! Las tareas y sus pasos. Todo lo que hace falta para retomar tras un corte queda en la
//! base o en el llavero; la `Tarea` solo recuerda por dónde va.

use std::cell::Cell;
use std::collections::{HashSet, VecDeque};
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::TransactionBehavior;
use uuid::Uuid;
use zeroize::Zeroizing;

use super::cifrado::{
    autenticado_equipo, autenticado_operacion, cifrar, clave_de, descifrar, huella, secreto,
};
use super::codigos::Codigo;
use super::datos::{self, DIA, Punto};
use super::protocolo::{
    AEquipo, Cifrada, Confirmada, Crear, Entrega, Enviado, Envio, Equipos, Invitada, Recuperar,
    Registrado, Servido, TOPE_CIFRADO, TOPE_ENVIO, TOPE_OPERACIONES, Vincular, entender,
};
use super::secretos::{self, Registro, Secretos};
use super::{Metodo, Peticion, Respuesta, SinRed, Transporte};
use crate::error::{Error, Result};
use crate::respaldo::copiar_antes;
use crate::taller::{Taller, op_id_de};

/// Lo que se guarda fuera de la base, protegido por el sistema.
pub trait Llavero {
    fn leer(&self) -> io::Result<Option<Zeroizing<Vec<u8>>>>;
    fn guardar(&self, datos: &[u8]) -> io::Result<()>;
    fn borrar(&self) -> io::Result<()>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Conexion {
    Ninguna,
    /// Crear, vincular o recuperar quedó sin respuesta: `Tarea::sincronizar` lo repite.
    Registrando,
    /// Ya está en el taller, pero falta que ella elija con qué datos quedarse.
    PorDecidir,
    Activa,
    /// Las llaves están pero no se pueden leer (dañadas, de otro usuario o computador).
    /// `Tarea::dejar` las borra.
    Ilegible,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EstadoSincronizacion {
    pub conexion: Conexion,
    /// Anotaciones de este equipo que todavía no llegaron al servidor.
    pub pendientes: usize,
    /// De ellas, las que no se pueden enviar porque su reloj va más de 24 horas adelante.
    pub con_hora_futura: usize,
    /// El reloj de este equipo va más de 24 horas por delante de su hora.
    pub hora_adelantada: bool,
    pub reemplazo_a_medias: bool,
    /// Hay anotaciones con hora futura y en esta ejecución se comprobó, contra la del
    /// servidor, que la hora de este equipo ya está bien.
    pub puede_reparar_hora: bool,
    /// Falta que ella confirme que guardó la hoja de recuperación.
    pub hoja_sin_guardar: bool,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Equipo {
    pub id: String,
    /// `None` si no se puede descifrar.
    pub nombre: Option<String>,
    pub creado: i64,
    pub visto: i64,
    pub este: bool,
}

/// Sin el nombre, para que no quede en un registro.
impl fmt::Debug for Equipo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Equipo {{ id: {}, este: {} }}", self.id, self.este)
    }
}

/// Por qué el servidor no aceptó crear, vincular o recuperar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rechazo {
    /// Código, invitación o credencial equivocados, vencidos o usados.
    Codigo,
    /// El espacio ya existe, o el servidor no admite más.
    YaExiste,
    Pedido,
}

/// Algo pasajero: se reintenta más tarde.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fallo {
    SinRed,
    /// Demasiadas peticiones.
    Espera,
    Servidor,
    /// Los datos cambiaron mientras se esperaba (otra copia restaurada, otra cuenta): la
    /// respuesta no se aplicó.
    Interrumpido,
}

/// Otro equipo reemplazó los datos de todos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Relevo {
    /// Anotaciones propias que no se habían enviado y quedaron solo en la copia.
    pub sin_enviar: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reemplazo {
    /// `posteriores`: cuántas cosas anotaron los otros equipos mientras tanto.
    Hecho { posteriores: u64 },
    /// Otro equipo se adelantó.
    Abandonado,
}

/// Lo que pasó mientras avanzaba la tarea, para avisarlo.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Informe {
    pub recibidas: usize,
    pub enviadas: usize,
    /// Recibidas que no se pudieron descifrar o leer: se saltaron.
    pub ilegibles: usize,
    /// Guardadas aquí que el servidor no admitiría (demasiado grandes o mal formadas).
    pub retenidas: usize,
    /// La hora de este equipo difiere en más de 24 horas de la del servidor: no se envió.
    pub hora_dudosa: bool,
    /// Las copias locales hechas antes de quedarse con los datos del taller, en orden. No
    /// las borra la limpieza de las diarias.
    pub copias: Vec<PathBuf>,
    /// La base del servidor volvió a un punto anterior: hay que decidir como al vincular.
    pub servidor_atras: bool,
    pub relevo: Option<Relevo>,
    pub reemplazo: Option<Reemplazo>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resultado {
    Sincronizado,
    SinConfigurar,
    /// Este equipo y el taller tienen datos: ella elige con `Tarea::usar_los_del_taller` o
    /// `Tarea::reemplazar_los_de_todos`.
    HayQueElegir {
        propias: usize,
    },
    /// No hay nada que se pueda enviar: no se reemplaza el taller por uno vacío.
    NadaQueEnviar,
    /// Nada de lo que hay en el taller se puede descifrar: no se tocó nada.
    NoSeEntiende,
    /// `codigo.escribir()` es el texto del QR; vale hasta `vence`.
    Invitacion {
        codigo: Codigo,
        vence: i64,
    },
    /// La hora de este equipo difiere en más de 24 horas de la del servidor: no se cambió
    /// nada. Hay que revisar la fecha y la hora.
    HoraDudosa,
    Equipos(Vec<Equipo>),
    Revocado,
    /// `conviene_revocar`: no se pudo avisar al servidor; hay que revocarlo desde otro.
    Dejado {
        conviene_revocar: bool,
    },
    /// El equipo fue revocado o el espacio no existe: se dejó de sincronizar.
    SinAcceso,
    Rechazado(Rechazo),
    Fallo(Fallo),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fin {
    pub resultado: Resultado,
    pub informe: Informe,
}

#[derive(Debug)]
pub enum Paso {
    Pedir(Peticion),
    Listo(Fin),
}

/// Lo que ella pidió.
enum Meta {
    Sincronizar,
    UsarLosDelTaller,
    Reemplazar,
    Invitar,
    Listar,
    Revocar(String),
    Comprobar,
    Dejar,
}

/// Lo próximo que hay que pedir.
enum Fase {
    Inicio,
    Registrar,
    /// Ver si el taller tiene datos, antes de decidir.
    Explorar,
    /// Bajar entero el taller antes de vaciar este equipo.
    Descargar {
        generacion: i64,
        desde: i64,
        relevo: bool,
    },
    Recibir,
    Enviar,
    /// Solo ver si se llega al servidor.
    Sondear,
    /// La hora y la generación, antes de anotar el reemplazo.
    Comprobar {
        generacion: i64,
    },
    Abrir,
    Mandar,
    Confirmar,
    Invitar(Zeroizing<String>),
    Listar,
    Revocar(String),
    Borrar,
    Fin(Resultado),
}

/// Cómo estaba todo al preparar la petición. Si cambió, la respuesta ya no corresponde.
#[derive(PartialEq)]
struct Sello {
    equipo: String,
    punto: Punto,
    credencial: Option<String>,
}

struct EnVuelo {
    sello: Sello,
    /// Las operaciones que van en la petición.
    ids: Vec<String>,
}

/// Una acción en curso. Si la app se corta, lo necesario está guardado: basta otra
/// `Tarea::sincronizar`.
pub struct Tarea {
    meta: Meta,
    fase: Fase,
    informe: Informe,
    en_vuelo: Option<EnVuelo>,
    cola: VecDeque<String>,
    /// Lo ya enviado a la generación en preparación.
    mandadas: HashSet<String>,
    retenidas: HashSet<String>,
    tope: usize,
    descarga: Vec<Cifrada>,
    /// El equipo con que empezó: restaurar una copia da otro.
    equipo: Option<String>,
}

impl Tarea {
    fn nueva(meta: Meta) -> Tarea {
        Tarea {
            meta,
            fase: Fase::Inicio,
            informe: Informe::default(),
            en_vuelo: None,
            cola: VecDeque::new(),
            mandadas: HashSet::new(),
            retenidas: HashSet::new(),
            tope: TOPE_OPERACIONES,
            descarga: Vec::new(),
            equipo: None,
        }
    }

    /// Recibir y después enviar. Antes termina lo que haya quedado a medias: un registro o
    /// un reemplazo.
    pub fn sincronizar() -> Tarea {
        Tarea::nueva(Meta::Sincronizar)
    }

    /// Guarda una copia, vacía este equipo y recibe lo del taller.
    pub fn usar_los_del_taller() -> Tarea {
        Tarea::nueva(Meta::UsarLosDelTaller)
    }

    /// Los datos de este equipo pasan a ser los de todos.
    pub fn reemplazar_los_de_todos() -> Tarea {
        Tarea::nueva(Meta::Reemplazar)
    }

    pub fn invitar() -> Tarea {
        Tarea::nueva(Meta::Invitar)
    }

    pub fn listar_equipos() -> Tarea {
        Tarea::nueva(Meta::Listar)
    }

    pub fn revocar(id: impl Into<String>) -> Tarea {
        Tarea::nueva(Meta::Revocar(id.into()))
    }

    /// Solo comprueba que se llega al servidor y que la hora está bien, sin cambiar nada:
    /// antes de recuperar una copia que se quiere llevar a todos (§7). Como cualquier
    /// lectura, descarta un reemplazo propio en preparación.
    pub fn comprobar_conexion() -> Tarea {
        Tarea::nueva(Meta::Comprobar)
    }

    /// Dejar de sincronizar. Los datos quedan.
    pub fn dejar() -> Tarea {
        Tarea::nueva(Meta::Dejar)
    }

    /// Si aplicar esta respuesta va a tardar, porque copia, cambia o marca un taller grande
    /// de una vez: conviene hacerlo fuera del hilo de la ventana.
    pub fn aplicar_demora(
        &self,
        taller: &Taller,
        respuesta: &std::result::Result<Respuesta, SinRed>,
    ) -> bool {
        const MUCHAS: usize = 2_000;
        let Ok(r) = respuesta else {
            return false;
        };
        let Servido::Bien(cuerpo) = entender(r) else {
            return false;
        };
        let grande = || datos::operaciones(&taller.conn).is_ok_and(|n| n > MUCHAS);
        match &self.fase {
            // Lo último de la descarga: vacía y aplica todo.
            Fase::Descargar { desde, .. } => entrega(cuerpo, *desde)
                .is_some_and(|e| !e.mas && self.descarga.len() + e.operaciones.len() > MUCHAS),
            // La copia previa al reemplazo, y marcar todo al confirmarlo.
            Fase::Comprobar { .. } | Fase::Confirmar => grande(),
            _ => false,
        }
    }

    /// Lo que pasó hasta ahora, para quien la interrumpa antes del final.
    pub fn informe(&self) -> &Informe {
        &self.informe
    }

    fn terminar(&mut self, resultado: Resultado) {
        self.fase = Fase::Fin(resultado);
    }

    fn abandonar(&mut self) {
        self.informe.reemplazo = Some(Reemplazo::Abandonado);
        self.meta = Meta::Sincronizar;
        self.fase = Fase::Inicio;
        self.cola.clear();
        self.mandadas.clear();
    }
}

pub struct Motor {
    llavero: Box<dyn Llavero + Send>,
    copias: PathBuf,
    /// Si la última hora vista del servidor calzaba con la de aquí. `None` hasta verla.
    hora_bien: Cell<Option<bool>>,
}

fn ahora_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn hora_difiere(servidor: i64) -> bool {
    ahora_ms().abs_diff(servidor) > DIA.unsigned_abs()
}

fn es_uuid_v7(texto: &str) -> bool {
    Uuid::try_parse(texto)
        .is_ok_and(|u| u.get_version_num() == 7 && u.as_hyphenated().to_string() == texto)
}

fn de_json<'a, T: serde::Deserialize<'a>>(cuerpo: &'a [u8]) -> Option<T> {
    serde_json::from_slice(cuerpo).ok()
}

/// `None` si no se entiende, o si dice que hay más sin traer nada o sin avanzar: seguir
/// pidiendo no terminaría nunca.
fn entrega(cuerpo: &[u8], desde: i64) -> Option<Entrega> {
    de_json::<Entrega>(cuerpo).filter(|e| !e.mas || (e.hasta > desde && !e.operaciones.is_empty()))
}

/// El nombre que verán los otros equipos.
fn nombre_valido(nombre: &str) -> Result<()> {
    if nombre.trim().is_empty() || nombre.chars().count() > 60 {
        return Err(Error::DatoInvalido("nombre del equipo"));
    }
    Ok(())
}

/// Descifra lo recibido; lo que no se puede, se salta.
fn abrir_operaciones(s: &Secretos, cifradas: &[Cifrada]) -> (Vec<Zeroizing<String>>, usize) {
    let clave = clave_de(&s.clave);
    let abiertas: Vec<Zeroizing<String>> = cifradas
        .iter()
        .filter_map(|o| {
            let autenticado = autenticado_operacion(&s.espacio, &o.id);
            let claro = descifrar(clave.as_deref()?, &autenticado, &o.c)?;
            let texto = Zeroizing::new(std::str::from_utf8(&claro).ok()?.to_owned());
            (op_id_de(&texto)? == o.id).then_some(texto)
        })
        .collect();
    let saltadas = cifradas.len() - abiertas.len();
    (abiertas, saltadas)
}

impl Motor {
    /// `carpeta_copias` es la misma de las copias diarias.
    pub fn new(llavero: Box<dyn Llavero + Send>, carpeta_copias: &Path) -> Motor {
        Motor {
            llavero,
            copias: carpeta_copias.to_owned(),
            hora_bien: Cell::new(None),
        }
    }

    /// Anota lo visto de la hora. Devuelve si difiere demasiado.
    fn ver_hora(&self, servidor: i64) -> bool {
        let difiere = hora_difiere(servidor);
        self.hora_bien.set(Some(!difiere));
        difiere
    }

    fn secretos(&self) -> Result<Option<Secretos>> {
        secretos::leer(self.llavero.as_ref())
    }

    fn guardar_secretos(&self, s: &Secretos) -> Result<()> {
        secretos::guardar(self.llavero.as_ref(), s)
    }

    pub fn estado(&self, taller: &Taller) -> Result<EstadoSincronizacion> {
        // Que no se puedan leer es un estado, no un fallo: ella puede quitarlas.
        let (s, ilegible) = match self.secretos() {
            Ok(s) => (s, false),
            Err(_) => (None, true),
        };
        let punto = datos::punto(&taller.conn)?;
        let ahora = ahora_ms();
        let conexion = match &s {
            None if ilegible => Conexion::Ilegible,
            None => Conexion::Ninguna,
            Some(s) if s.registro.is_some() => Conexion::Registrando,
            Some(s)
                if punto.espacio.as_ref() != Some(&s.espacio)
                    && punto.reemplazo.is_none()
                    && datos::operaciones(&taller.conn)? > 0 =>
            {
                Conexion::PorDecidir
            }
            Some(_) => Conexion::Activa,
        };
        let con_hora_futura = datos::con_hora_futura(&taller.conn, ahora)?;
        Ok(EstadoSincronizacion {
            conexion,
            pendientes: datos::pendientes(&taller.conn)?,
            con_hora_futura,
            puede_reparar_hora: con_hora_futura > 0 && self.hora_bien.get() == Some(true),
            hora_adelantada: taller.reloj.adelantado(ahora),
            reemplazo_a_medias: punto.reemplazo.is_some(),
            hoja_sin_guardar: s.is_some_and(|s| s.registro.is_none() && s.recuperacion.is_some()),
        })
    }

    /// Guarda las llaves como pendientes, antes de pedir nada. Leer otra vez el mismo código
    /// retoma ese registro.
    fn registrar(&self, codigo: &Codigo, nombre: &str) -> Result<Tarea> {
        nombre_valido(nombre)?;
        let origen = huella(&codigo.escribir());
        if let Some(anterior) = self.secretos()? {
            if anterior.registro.is_none() {
                return Err(Error::DatoInvalido("sincronización activa"));
            }
            if anterior.origen == origen {
                return Ok(Tarea::sincronizar());
            }
        }
        let (direccion, espacio, clave) = match codigo {
            Codigo::Activar { direccion, .. } => (
                direccion,
                Uuid::new_v4().to_string(),
                secreto()?.to_string(),
            ),
            Codigo::Vincular {
                direccion,
                espacio,
                clave,
                ..
            }
            | Codigo::Recuperar {
                direccion,
                espacio,
                clave,
                ..
            } => (direccion, espacio.clone(), clave.clone()),
        };
        let mut s = Secretos {
            direccion: direccion.clone(),
            espacio,
            clave,
            credencial: Uuid::new_v4().to_string(),
            secreto: secreto()?.to_string(),
            generacion: 1,
            origen,
            registro: None,
            recuperacion: None,
        };
        let clave = clave_de(&s.clave).ok_or(Error::Cifrado)?;
        let equipo = AEquipo {
            id: &s.credencial,
            huella: huella(&s.secreto),
            nombre: cifrar(
                &clave,
                &autenticado_equipo(&s.espacio, &s.credencial),
                nombre.as_bytes(),
            )?,
        };
        let mut recuperacion = None;
        let (ruta, cuerpo) = match codigo {
            Codigo::Activar { instalacion, .. } => {
                let nuevo = secreto()?;
                let cuerpo = Crear {
                    codigo: instalacion,
                    espacio: &s.espacio,
                    recuperacion: huella(&nuevo),
                    equipo,
                };
                recuperacion = Some(nuevo.to_string());
                ("/v1/espacios", serde_json::to_string(&cuerpo)?)
            }
            Codigo::Vincular { invitacion, .. } => (
                "/v1/equipos",
                serde_json::to_string(&Vincular {
                    espacio: &s.espacio,
                    invitacion,
                    equipo,
                })?,
            ),
            Codigo::Recuperar {
                recuperacion: codigo,
                ..
            } => (
                "/v1/recuperar",
                serde_json::to_string(&Recuperar {
                    espacio: &s.espacio,
                    codigo,
                    equipo,
                })?,
            ),
        };
        s.registro = Some(Registro {
            ruta: ruta.into(),
            cuerpo,
        });
        s.recuperacion = recuperacion;
        self.guardar_secretos(&s)?;
        Ok(Tarea::sincronizar())
    }

    /// Crea el taller en el servidor con el código de activación.
    pub fn crear(&self, codigo: &str, nombre: &str) -> Result<Tarea> {
        match Codigo::leer(codigo) {
            Some(c @ Codigo::Activar { .. }) => self.registrar(&c, nombre),
            _ => Err(Error::DatoInvalido("código")),
        }
    }

    /// Se suma al taller con el código que muestra otro equipo.
    pub fn vincular(&self, codigo: &str, nombre: &str) -> Result<Tarea> {
        match Codigo::leer(codigo) {
            Some(c @ Codigo::Vincular { .. }) => self.registrar(&c, nombre),
            _ => Err(Error::DatoInvalido("código")),
        }
    }

    /// Se suma al taller con el código de la hoja de recuperación.
    pub fn recuperar(&self, codigo: &str, nombre: &str) -> Result<Tarea> {
        match Codigo::leer(codigo) {
            Some(c @ Codigo::Recuperar { .. }) => self.registrar(&c, nombre),
            _ => Err(Error::DatoInvalido("código")),
        }
    }

    /// El código para imprimir, mientras ella no confirme que guardó la hoja.
    pub fn hoja_de_recuperacion(&self) -> Result<Option<Zeroizing<String>>> {
        Ok(self.secretos()?.and_then(|s| {
            let recuperacion = s.recuperacion.clone()?;
            s.registro.is_none().then(|| {
                Codigo::Recuperar {
                    direccion: s.direccion.clone(),
                    espacio: s.espacio.clone(),
                    clave: s.clave.clone(),
                    recuperacion,
                }
                .escribir()
            })
        }))
    }

    pub fn hoja_guardada(&self) -> Result<()> {
        if let Some(mut s) = self.secretos()?
            && s.registro.is_none()
            && s.recuperacion.is_some()
        {
            s.recuperacion = None;
            self.guardar_secretos(&s)?;
        }
        Ok(())
    }

    /// §8. Solo cuando la hora de este equipo ya es correcta. Antes guarda una copia.
    pub fn reparar_hora(&self, taller: &mut Taller) -> Result<usize> {
        datos::reparar_hora(taller, &self.copias, ahora_ms())
    }

    fn sello(&self, taller: &Taller, s: Option<&Secretos>) -> Result<Sello> {
        Ok(Sello {
            equipo: taller.equipo.clone(),
            punto: datos::punto(&taller.conn)?,
            credencial: s.map(|s| s.credencial.clone()),
        })
    }

    /// El paso siguiente: una petición, o cómo terminó. Sin respuesta aplicada, repite la
    /// misma petición.
    pub fn preparar(&self, taller: &mut Taller, tarea: &mut Tarea) -> Result<Paso> {
        // Lo que la tarea recuerda es de los datos con que empezó.
        if *tarea.equipo.get_or_insert_with(|| taller.equipo.clone()) != taller.equipo
            && !matches!(tarea.fase, Fase::Fin(_))
        {
            tarea.en_vuelo = None;
            tarea.terminar(Resultado::Fallo(Fallo::Interrumpido));
        }
        loop {
            if let Fase::Fin(resultado) = &tarea.fase {
                return Ok(Paso::Listo(Fin {
                    resultado: resultado.clone(),
                    informe: tarea.informe.clone(),
                }));
            }
            if matches!(tarea.fase, Fase::Inicio) {
                self.empezar(taller, tarea)?;
                continue;
            }
            let Some(s) = self.secretos()? else {
                tarea.terminar(Resultado::SinConfigurar);
                continue;
            };
            if let Some(peticion) = self.pedir(taller, tarea, &s)? {
                return Ok(Paso::Pedir(peticion));
            }
        }
    }

    /// Decide por dónde empezar, mirando lo que quedó guardado.
    fn empezar(&self, taller: &mut Taller, tarea: &mut Tarea) -> Result<()> {
        let s = match self.secretos() {
            // Aunque no se puedan leer, dejar de sincronizar las borra.
            Err(_) if matches!(tarea.meta, Meta::Dejar) => {
                self.llavero.borrar()?;
                datos::olvidar_reemplazo(&taller.conn)?;
                tarea.terminar(Resultado::Dejado {
                    conviene_revocar: true,
                });
                return Ok(());
            }
            otro => otro?,
        };
        let Some(s) = s else {
            tarea.terminar(if matches!(tarea.meta, Meta::Dejar) {
                Resultado::Dejado {
                    conviene_revocar: false,
                }
            } else {
                Resultado::SinConfigurar
            });
            return Ok(());
        };
        if matches!(tarea.meta, Meta::Dejar) {
            if s.registro.is_some() {
                self.llavero.borrar()?;
                datos::olvidar_reemplazo(&taller.conn)?;
                tarea.terminar(Resultado::Dejado {
                    conviene_revocar: false,
                });
            } else {
                tarea.fase = Fase::Borrar;
            }
            return Ok(());
        }
        if s.registro.is_some() {
            tarea.fase = Fase::Registrar;
            return Ok(());
        }
        tarea.fase = match &tarea.meta {
            Meta::Invitar => Fase::Invitar(secreto()?),
            Meta::Listar => Fase::Listar,
            Meta::Revocar(id) if *id == s.credencial => {
                tarea.meta = Meta::Dejar;
                Fase::Borrar
            }
            Meta::Revocar(id) => Fase::Revocar(id.clone()),
            _ => return self.empezar_con_datos(taller, tarea, &s),
        };
        Ok(())
    }

    fn empezar_con_datos(
        &self,
        taller: &mut Taller,
        tarea: &mut Tarea,
        s: &Secretos,
    ) -> Result<()> {
        let mut punto = datos::punto(&taller.conn)?;
        let mismo = punto.espacio.as_ref() == Some(&s.espacio);
        match tarea.meta {
            // Eligió los del taller: el reemplazo que hubiera a medias ya no va.
            Meta::UsarLosDelTaller if punto.reemplazo.is_some() => {
                datos::olvidar_reemplazo(&taller.conn)?;
                punto = datos::punto(&taller.conn)?;
            }
            _ => {}
        }
        if matches!(tarea.meta, Meta::Comprobar) {
            tarea.fase = Fase::Sondear;
        } else if punto.reemplazo.is_some() {
            tarea.cola.clear();
            tarea.fase = Fase::Abrir;
        } else if matches!(tarea.meta, Meta::Reemplazar) {
            if datos::enviables(&taller.conn, ahora_ms(), true)?.is_empty() {
                tarea.terminar(Resultado::NadaQueEnviar);
            } else {
                let conocida = if mismo { punto.generacion } else { 0 };
                tarea.fase = Fase::Comprobar {
                    generacion: s.generacion.max(conocida),
                };
            }
        } else if mismo {
            tarea.fase = Fase::Recibir;
        } else if datos::operaciones(&taller.conn)? == 0 {
            adoptar(taller, s, s.generacion)?;
            tarea.fase = Fase::Recibir;
        } else if matches!(tarea.meta, Meta::UsarLosDelTaller) {
            tarea.descarga.clear();
            tarea.fase = Fase::Descargar {
                generacion: s.generacion,
                desde: 0,
                relevo: false,
            };
        } else {
            tarea.fase = Fase::Explorar;
        }
        Ok(())
    }

    /// La petición de la fase actual. `None` si no hace falta pedir y la fase cambió.
    fn pedir(
        &self,
        taller: &mut Taller,
        tarea: &mut Tarea,
        s: &Secretos,
    ) -> Result<Option<Peticion>> {
        let punto = datos::punto(&taller.conn)?;
        let recibir = |generacion: i64, desde: i64| {
            let ruta = format!("/v1/operaciones?generacion={generacion}&desde={desde}");
            (Metodo::Get, ruta, None)
        };
        let json = |ruta: String, cuerpo: Vec<u8>| (Metodo::Post, ruta, Some(cuerpo));
        let mut ids = Vec::new();
        let (metodo, ruta, cuerpo) = match &tarea.fase {
            Fase::Inicio | Fase::Fin(_) => return Ok(None),
            Fase::Registrar => {
                let Some(registro) = &s.registro else {
                    tarea.fase = Fase::Inicio;
                    return Ok(None);
                };
                json(registro.ruta.clone(), registro.cuerpo.clone().into_bytes())
            }
            Fase::Explorar => recibir(s.generacion, 0),
            Fase::Descargar {
                generacion, desde, ..
            } => recibir(*generacion, *desde),
            Fase::Recibir => recibir(punto.generacion, punto.desde),
            Fase::Sondear => {
                let conocida = s.generacion.max(punto.generacion);
                let al_dia =
                    punto.espacio.as_ref() == Some(&s.espacio) && punto.generacion == conocida;
                recibir(conocida, if al_dia { punto.desde } else { 0 })
            }
            Fase::Comprobar { generacion } => {
                let al_dia =
                    punto.espacio.as_ref() == Some(&s.espacio) && punto.generacion == *generacion;
                recibir(*generacion, if al_dia { punto.desde } else { 0 })
            }
            Fase::Enviar => {
                if tarea.informe.hora_dudosa {
                    tarea.terminar(Resultado::Sincronizado);
                    return Ok(None);
                }
                if tarea.cola.is_empty() {
                    tarea.cola = datos::enviables(&taller.conn, ahora_ms(), false)?;
                    tarea.cola.retain(|id| !tarea.retenidas.contains(id));
                }
                let lote = armar_lote(taller, tarea, s)?;
                if lote.is_empty() {
                    // Los que se retuvieron en este intento ya salieron de la cola.
                    if tarea.cola.is_empty() {
                        tarea.terminar(Resultado::Sincronizado);
                    }
                    return Ok(None);
                }
                ids = lote.iter().map(|o| o.id.clone()).collect();
                let cuerpo = Envio {
                    generacion: punto.generacion,
                    operaciones: &lote,
                };
                json("/v1/operaciones".into(), serde_json::to_vec(&cuerpo)?)
            }
            Fase::Abrir => {
                let Some(nueva) = punto.reemplazo else {
                    tarea.fase = Fase::Inicio;
                    return Ok(None);
                };
                let cuerpo = serde_json::json!({"generacion": nueva - 1});
                json("/v1/generaciones".into(), serde_json::to_vec(&cuerpo)?)
            }
            Fase::Mandar => {
                let Some(nueva) = punto.reemplazo else {
                    tarea.fase = Fase::Inicio;
                    return Ok(None);
                };
                if tarea.cola.is_empty() {
                    // Otra vuelta, por lo que se haya anotado entretanto.
                    tarea.cola = datos::enviables(&taller.conn, ahora_ms(), true)?;
                    tarea
                        .cola
                        .retain(|id| !tarea.mandadas.contains(id) && !tarea.retenidas.contains(id));
                }
                let lote = armar_lote(taller, tarea, s)?;
                if lote.is_empty() {
                    if !tarea.cola.is_empty() {
                        return Ok(None);
                    }
                    if tarea.mandadas.is_empty() {
                        datos::olvidar_reemplazo(&taller.conn)?;
                        tarea.terminar(Resultado::NadaQueEnviar);
                    } else {
                        tarea.fase = Fase::Confirmar;
                    }
                    return Ok(None);
                }
                ids = lote.iter().map(|o| o.id.clone()).collect();
                let cuerpo = Envio {
                    generacion: nueva,
                    operaciones: &lote,
                };
                json("/v1/operaciones".into(), serde_json::to_vec(&cuerpo)?)
            }
            Fase::Confirmar => {
                let Some(nueva) = punto.reemplazo else {
                    tarea.fase = Fase::Inicio;
                    return Ok(None);
                };
                json(
                    format!("/v1/generaciones/{nueva}/confirmar"),
                    b"{}".to_vec(),
                )
            }
            Fase::Invitar(invitacion) => {
                let cuerpo = serde_json::json!({"huella": huella(invitacion)});
                json("/v1/invitaciones".into(), serde_json::to_vec(&cuerpo)?)
            }
            Fase::Listar => (Metodo::Get, "/v1/equipos".into(), None),
            Fase::Revocar(id) => (Metodo::Delete, format!("/v1/equipos/{id}"), None),
            Fase::Borrar => (
                Metodo::Delete,
                format!("/v1/equipos/{}", s.credencial),
                None,
            ),
        };
        let autorizacion = (!matches!(tarea.fase, Fase::Registrar))
            .then(|| Zeroizing::new(format!("Bearer {}.{}", s.credencial, s.secreto)));
        tarea.en_vuelo = Some(EnVuelo {
            sello: self.sello(taller, Some(s))?,
            ids,
        });
        Ok(Some(Peticion {
            metodo,
            url: format!("{}{ruta}", s.direccion),
            autorizacion,
            cuerpo: cuerpo.map(Zeroizing::new),
        }))
    }

    /// Guarda lo que respondió el servidor a la última petición preparada.
    pub fn aplicar(
        &self,
        taller: &mut Taller,
        tarea: &mut Tarea,
        respuesta: std::result::Result<Respuesta, SinRed>,
    ) -> Result<()> {
        let Some(en_vuelo) = tarea.en_vuelo.take() else {
            return Ok(());
        };
        let s = self.secretos()?;
        let mut s = match s {
            Some(s) if self.sello(taller, Some(&s))? == en_vuelo.sello => s,
            _ => {
                tarea.terminar(Resultado::Fallo(Fallo::Interrumpido));
                return Ok(());
            }
        };
        let respuesta = respuesta.ok();
        let servido = respuesta.as_ref().map(entender);
        if matches!(tarea.fase, Fase::Borrar) {
            // Con o sin red se borra lo de fuera de la base.
            self.llavero.borrar()?;
            datos::olvidar_reemplazo(&taller.conn)?;
            let avisado = matches!(servido, Some(Servido::Bien(_) | Servido::SinAcceso));
            tarea.terminar(Resultado::Dejado {
                conviene_revocar: !avisado,
            });
            return Ok(());
        }
        let Some(servido) = servido else {
            tarea.terminar(Resultado::Fallo(Fallo::SinRed));
            return Ok(());
        };
        if matches!(tarea.fase, Fase::Registrar) {
            return self.registrado(taller, tarea, &mut s, servido);
        }
        match servido {
            Servido::SinAcceso => {
                self.llavero.borrar()?;
                datos::olvidar_reemplazo(&taller.conn)?;
                tarea.terminar(Resultado::SinAcceso);
            }
            Servido::Espera => tarea.terminar(Resultado::Fallo(Fallo::Espera)),
            servido => {
                if !self.avanzar(taller, tarea, &mut s, servido, en_vuelo.ids)? {
                    tarea.terminar(Resultado::Fallo(Fallo::Servidor));
                }
            }
        }
        Ok(())
    }

    /// La respuesta a crear, vincular o recuperar.
    fn registrado(
        &self,
        taller: &mut Taller,
        tarea: &mut Tarea,
        s: &mut Secretos,
        servido: Servido,
    ) -> Result<()> {
        let rechazo = match servido {
            Servido::Bien(cuerpo) => {
                let Some(r) = de_json::<Registrado>(cuerpo) else {
                    tarea.terminar(Resultado::Fallo(Fallo::Servidor));
                    return Ok(());
                };
                self.ver_hora(r.hora);
                // Primero la base: si se corta aquí, el registro se repite.
                datos::olvidar_reemplazo(&taller.conn)?;
                s.registro = None;
                s.generacion = r.generacion;
                self.guardar_secretos(s)?;
                tarea.fase = Fase::Inicio;
                return Ok(());
            }
            Servido::SinAcceso => Rechazo::Codigo,
            Servido::YaExiste => Rechazo::YaExiste,
            Servido::Invalido | Servido::MuyGrande | Servido::NoExiste => Rechazo::Pedido,
            Servido::Espera => {
                tarea.terminar(Resultado::Fallo(Fallo::Espera));
                return Ok(());
            }
            _ => {
                tarea.terminar(Resultado::Fallo(Fallo::Servidor));
                return Ok(());
            }
        };
        self.llavero.borrar()?;
        tarea.terminar(Resultado::Rechazado(rechazo));
        Ok(())
    }

    /// `false` si la respuesta no es una que se espere en esta fase.
    fn avanzar(
        &self,
        taller: &mut Taller,
        tarea: &mut Tarea,
        s: &mut Secretos,
        servido: Servido,
        ids: Vec<String>,
    ) -> Result<bool> {
        let punto = datos::punto(&taller.conn)?;
        match (&tarea.fase, servido) {
            (Fase::Explorar, Servido::Bien(cuerpo)) => {
                let Some(e) = entrega(cuerpo, 0) else {
                    return Ok(false);
                };
                // Con la hora mal no se podría enviar ni aplicar: no se entra al taller, así
                // un celular que se conecte después no suma lo suyo sin preguntar.
                tarea.informe.hora_dudosa = self.ver_hora(e.hora);
                if tarea.informe.hora_dudosa {
                    tarea.terminar(Resultado::HoraDudosa);
                    return Ok(true);
                }
                if e.operaciones.is_empty() && !e.mas {
                    // El taller está vacío: se envía todo lo de aquí.
                    let tx = taller
                        .conn
                        .transaction_with_behavior(TransactionBehavior::Immediate)?;
                    datos::marcar_sin_enviar(&tx)?;
                    datos::guardar_punto(&tx, &en_el_taller(s, s.generacion, 0))?;
                    tx.commit()?;
                    tarea.fase = Fase::Recibir;
                } else {
                    tarea.terminar(Resultado::HayQueElegir {
                        propias: datos::operaciones(&taller.conn)?,
                    });
                }
            }
            (Fase::Explorar, Servido::Generacion(g)) if g != s.generacion => {
                s.generacion = g;
                self.guardar_secretos(s)?;
            }
            (
                &Fase::Descargar {
                    generacion,
                    desde,
                    relevo,
                },
                Servido::Bien(cuerpo),
            ) => {
                let Some(e) = entrega(cuerpo, desde) else {
                    return Ok(false);
                };
                tarea.descarga.extend(e.operaciones);
                if e.mas {
                    tarea.fase = Fase::Descargar {
                        generacion,
                        desde: e.hasta,
                        relevo,
                    };
                } else {
                    tarea.informe.hora_dudosa = self.ver_hora(e.hora);
                    self.cambiar_por_el_taller(taller, tarea, s, generacion, e.hasta, relevo)?;
                }
            }
            (
                &Fase::Descargar {
                    generacion, relevo, ..
                },
                Servido::Generacion(g),
            ) if g > generacion => {
                tarea.descarga.clear();
                tarea.fase = Fase::Descargar {
                    generacion: g,
                    desde: 0,
                    relevo,
                };
            }
            (Fase::Recibir, Servido::Bien(cuerpo)) => {
                let Some(e) = entrega(cuerpo, punto.desde) else {
                    return Ok(false);
                };
                tarea.informe.hora_dudosa = self.ver_hora(e.hora);
                let (textos, saltadas) = abrir_operaciones(s, &e.operaciones);
                datos::adoptar_reparadas(taller, &textos, ahora_ms())?;
                let antes = datos::operaciones(&taller.conn)?;
                let nuevo = Punto {
                    desde: e.hasta,
                    ..punto
                };
                let ilegibles = taller.recibir_con(&textos, ahora_ms(), |tx| {
                    datos::guardar_punto(tx, &nuevo)?;
                    // Lo propio que vuelve ya está en el servidor.
                    datos::marcar_enviadas(tx, e.operaciones.iter().map(|o| &o.id))
                })?;
                tarea.informe.recibidas += datos::operaciones(&taller.conn)? - antes;
                tarea.informe.ilegibles += saltadas + ilegibles.len();
                if !e.mas {
                    tarea.fase = Fase::Enviar;
                }
            }
            (Fase::Recibir | Fase::Enviar, Servido::Generacion(g)) if g < punto.generacion => {
                self.volvio_atras(taller, tarea, s, g)?;
            }
            (
                &Fase::Descargar {
                    generacion, relevo, ..
                },
                Servido::Generacion(g),
            ) if g < generacion => {
                if relevo {
                    self.volvio_atras(taller, tarea, s, g)?;
                } else {
                    tarea.informe.servidor_atras = true;
                    tarea.descarga.clear();
                    tarea.fase = Fase::Descargar {
                        generacion: g,
                        desde: 0,
                        relevo,
                    };
                }
            }
            (Fase::Recibir | Fase::Enviar, Servido::Generacion(g)) if g > punto.generacion => {
                tarea.descarga.clear();
                tarea.cola.clear();
                tarea.fase = Fase::Descargar {
                    generacion: g,
                    desde: 0,
                    relevo: true,
                };
            }
            (Fase::Enviar, Servido::Bien(cuerpo)) => {
                if de_json::<Enviado>(cuerpo).is_none_or(|e| e.generacion != punto.generacion) {
                    return Ok(false);
                }
                // En una transacción: una escritura al disco por grupo, no una por fila.
                let tx = taller
                    .conn
                    .transaction_with_behavior(TransactionBehavior::Immediate)?;
                datos::marcar_enviadas(&tx, &ids)?;
                tx.commit()?;
                tarea.informe.enviadas += ids.len();
            }
            (Fase::Enviar | Fase::Mandar, Servido::MuyGrande) => achicar(tarea, ids),
            (&Fase::Comprobar { generacion }, Servido::Bien(cuerpo)) => {
                let Some(e) = de_json::<Entrega>(cuerpo) else {
                    return Ok(false);
                };
                tarea.informe.hora_dudosa = self.ver_hora(e.hora);
                if tarea.informe.hora_dudosa {
                    tarea.terminar(Resultado::HoraDudosa);
                    return Ok(true);
                }
                copiar_antes(&taller.conn, &self.copias)?;
                s.generacion = generacion;
                self.guardar_secretos(s)?;
                let nuevo = Punto {
                    reemplazo: Some(generacion + 1),
                    ..punto
                };
                datos::guardar_punto(&taller.conn, &nuevo)?;
                tarea.cola.clear();
                tarea.mandadas.clear();
                tarea.fase = Fase::Abrir;
            }
            (Fase::Sondear, Servido::Bien(cuerpo)) => {
                let Some(e) = de_json::<Entrega>(cuerpo) else {
                    return Ok(false);
                };
                tarea.informe.hora_dudosa = self.ver_hora(e.hora);
                tarea.terminar(if tarea.informe.hora_dudosa {
                    Resultado::HoraDudosa
                } else {
                    Resultado::Sincronizado
                });
            }
            // Contestó, que es lo que se quería saber.
            (Fase::Sondear, Servido::Generacion(_) | Servido::Reemplazo) => {
                tarea.terminar(Resultado::Sincronizado);
            }
            (Fase::Abrir, Servido::Bien(cuerpo)) => {
                let abierta = de_json::<Enviado>(cuerpo).map(|e| e.generacion);
                if abierta.is_none() || abierta != punto.reemplazo {
                    return Ok(false);
                }
                tarea.fase = Fase::Mandar;
            }
            // El corte fue entre confirmar y anotarlo.
            (Fase::Abrir, Servido::Generacion(g)) if punto.reemplazo == Some(g) => {
                tarea.fase = Fase::Confirmar;
            }
            (Fase::Mandar, Servido::Bien(cuerpo)) => {
                let Some(enviado) = de_json::<Enviado>(cuerpo) else {
                    return Ok(false);
                };
                // Un reemplazo retomado no comprobó la hora. Si está mal, no se confirma:
                // publicaría en todos relojes que no corresponden.
                tarea.informe.hora_dudosa = enviado.hora.is_some_and(|h| self.ver_hora(h));
                if tarea.informe.hora_dudosa {
                    datos::olvidar_reemplazo(&taller.conn)?;
                    tarea.terminar(Resultado::HoraDudosa);
                    return Ok(true);
                }
                tarea.informe.enviadas += ids.len();
                tarea.mandadas.extend(ids);
            }
            (Fase::Confirmar, Servido::Bien(cuerpo)) => {
                let Some(c) = de_json::<Confirmada>(cuerpo) else {
                    return Ok(false);
                };
                let Some(nueva) = punto.reemplazo else {
                    return Ok(false);
                };
                let tx = taller
                    .conn
                    .transaction_with_behavior(TransactionBehavior::Immediate)?;
                datos::guardar_punto(&tx, &en_el_taller(s, nueva, 0))?;
                datos::marcar_tras_reemplazo(&tx, &tarea.mandadas)?;
                tx.commit()?;
                // Lo que cambió la base se anota antes que nada que pueda fallar.
                tarea.informe.reemplazo = Some(Reemplazo::Hecho {
                    posteriores: c.posteriores,
                });
                s.generacion = nueva;
                self.guardar_secretos(s)?;
                tarea.meta = Meta::Sincronizar;
                tarea.cola.clear();
                tarea.mandadas.clear();
                tarea.fase = Fase::Recibir;
            }
            // Otro equipo se adelantó.
            (
                Fase::Comprobar { .. } | Fase::Abrir | Fase::Mandar | Fase::Confirmar,
                servido @ (Servido::Generacion(_) | Servido::Reemplazo),
            ) => {
                if let Servido::Generacion(g) = servido {
                    s.generacion = g;
                    self.guardar_secretos(s)?;
                    // Antes de anotar el reemplazo, la fila todavía dice «en el taller»: sin
                    // borrarla se adoptaría lo ajeno sin preguntar.
                    if matches!(tarea.fase, Fase::Comprobar { .. }) {
                        datos::salir_del_taller(&taller.conn, g)?;
                    }
                }
                datos::olvidar_reemplazo(&taller.conn)?;
                tarea.abandonar();
            }
            (Fase::Invitar(invitacion), Servido::Bien(cuerpo)) => {
                let Some(r) = de_json::<Invitada>(cuerpo) else {
                    return Ok(false);
                };
                let codigo = Codigo::Vincular {
                    direccion: s.direccion.clone(),
                    espacio: s.espacio.clone(),
                    clave: s.clave.clone(),
                    invitacion: invitacion.to_string(),
                };
                tarea.terminar(Resultado::Invitacion {
                    codigo,
                    vence: r.vence,
                });
            }
            (Fase::Listar, Servido::Bien(cuerpo)) => {
                let Some(r) = de_json::<Equipos>(cuerpo) else {
                    return Ok(false);
                };
                let clave = clave_de(&s.clave);
                let equipos = r
                    .equipos
                    .into_iter()
                    .map(|e| {
                        let nombre = clave.as_deref().and_then(|clave| {
                            let autenticado = autenticado_equipo(&s.espacio, &e.id);
                            let claro = descifrar(clave, &autenticado, &e.nombre)?;
                            String::from_utf8(claro.to_vec()).ok()
                        });
                        Equipo {
                            este: e.id == s.credencial,
                            id: e.id,
                            nombre,
                            creado: e.creado,
                            visto: e.visto,
                        }
                    })
                    .collect();
                tarea.terminar(Resultado::Equipos(equipos));
            }
            (Fase::Revocar(_), Servido::Bien(_) | Servido::NoExiste) => {
                tarea.terminar(Resultado::Revocado);
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// El servidor está en una generación anterior a la propia: no se vacía nada. El equipo
    /// queda como sin sumar al taller, así que se decide igual que al vincular, también
    /// después de cerrar la app.
    fn volvio_atras(
        &self,
        taller: &mut Taller,
        tarea: &mut Tarea,
        s: &mut Secretos,
        generacion: i64,
    ) -> Result<()> {
        datos::salir_del_taller(&taller.conn, generacion)?;
        tarea.informe.servidor_atras = true;
        s.generacion = generacion;
        self.guardar_secretos(s)?;
        tarea.cola.clear();
        tarea.descarga.clear();
        tarea.fase = Fase::Inicio;
        Ok(())
    }

    /// Con todo el taller ya bajado: copia, vacía y aplica en una sola transacción, así
    /// nunca se ve el equipo vacío.
    fn cambiar_por_el_taller(
        &self,
        taller: &mut Taller,
        tarea: &mut Tarea,
        s: &mut Secretos,
        generacion: i64,
        hasta: i64,
        relevo: bool,
    ) -> Result<()> {
        // Con la hora mal, lo recibido quedaría sin aplicar y el equipo parecería vacío.
        if tarea.informe.hora_dudosa {
            tarea.terminar(Resultado::HoraDudosa);
            return Ok(());
        }
        // Eligió los del taller y ya no hay ninguno: como en un espacio vacío, se envía lo de
        // aquí en vez de borrarlo.
        if !relevo && tarea.descarga.is_empty() {
            let tx = taller
                .conn
                .transaction_with_behavior(TransactionBehavior::Immediate)?;
            datos::marcar_sin_enviar(&tx)?;
            datos::guardar_punto(&tx, &en_el_taller(s, generacion, hasta))?;
            tx.commit()?;
            tarea.meta = Meta::Sincronizar;
            tarea.fase = Fase::Recibir;
            return Ok(());
        }
        let (textos, saltadas) = abrir_operaciones(s, &tarea.descarga);
        if textos.is_empty() && saltadas > 0 {
            tarea.informe.ilegibles += saltadas;
            tarea.terminar(Resultado::NoSeEntiende);
            return Ok(());
        }
        let habia = datos::operaciones(&taller.conn)?;
        let sin_enviar = datos::pendientes(&taller.conn)?;
        if habia > 0 {
            tarea
                .informe
                .copias
                .push(copiar_antes(&taller.conn, &self.copias)?);
        }
        let punto = en_el_taller(s, generacion, hasta);
        let ilegibles = taller.recibir_con(&textos, ahora_ms(), |tx| {
            datos::vaciar(tx)?;
            datos::guardar_punto(tx, &punto)
        })?;
        if relevo && habia > 0 {
            // Un segundo reemplazo en la misma tarea no borra lo que avisaba el primero.
            let antes = tarea.informe.relevo.map_or(0, |r| r.sin_enviar);
            tarea.informe.relevo = Some(Relevo {
                sin_enviar: antes + sin_enviar,
            });
        }
        s.generacion = generacion;
        self.guardar_secretos(s)?;
        tarea.informe.recibidas += datos::operaciones(&taller.conn)?;
        tarea.informe.ilegibles += saltadas + ilegibles.len();
        tarea.descarga.clear();
        tarea.meta = Meta::Sincronizar;
        tarea.fase = Fase::Recibir;
        Ok(())
    }

    /// Los tres pasos seguidos, para quien puede esperar la red en el mismo hilo.
    pub fn ejecutar(
        &self,
        taller: &mut Taller,
        mut tarea: Tarea,
        transporte: &dyn Transporte,
    ) -> Result<Fin> {
        loop {
            match self.preparar(taller, &mut tarea)? {
                Paso::Pedir(peticion) => {
                    let respuesta = peticion.enviar(transporte);
                    self.aplicar(taller, &mut tarea, respuesta)?;
                }
                Paso::Listo(fin) => return Ok(fin),
            }
        }
    }
}

fn en_el_taller(s: &Secretos, generacion: i64, desde: i64) -> Punto {
    Punto {
        espacio: Some(s.espacio.clone()),
        generacion,
        desde,
        reemplazo: None,
    }
}

/// Un equipo sin datos entra al taller sin preguntar.
fn adoptar(taller: &mut Taller, s: &Secretos, generacion: i64) -> Result<()> {
    datos::guardar_punto(&taller.conn, &en_el_taller(s, generacion, 0))
}

/// Cifra desde la cabeza de la cola hasta llegar a un tope. Lo que el servidor no
/// admitiría se aparta, para que no atasque lo demás.
fn armar_lote(taller: &Taller, tarea: &mut Tarea, s: &Secretos) -> Result<Vec<Cifrada>> {
    let clave = clave_de(&s.clave).ok_or(Error::Cifrado)?;
    let mut lote = Vec::new();
    let mut bytes = 0;
    while lote.len() < tarea.tope
        && let Some(id) = tarea.cola.pop_front()
    {
        let Some(contenido) = datos::contenido(&taller.conn, &id)? else {
            continue;
        };
        let autenticado = autenticado_operacion(&s.espacio, &id);
        let c = cifrar(&clave, &autenticado, contenido.as_bytes())?;
        if !es_uuid_v7(&id) || c.len() > TOPE_CIFRADO {
            tarea.retenidas.insert(id);
            continue;
        }
        // `{"id":"…","c":"…"},`
        let ocupa = id.len() + c.len() + 16;
        if !lote.is_empty() && bytes + ocupa > TOPE_ENVIO {
            tarea.cola.push_front(id);
            break;
        }
        bytes += ocupa;
        lote.push(Cifrada { id, c });
    }
    tarea.informe.retenidas = tarea.retenidas.len();
    Ok(lote)
}

/// El servidor no quiso un envío de ese tamaño: la mitad, y uno solo que no entra se aparta.
fn achicar(tarea: &mut Tarea, ids: Vec<String>) {
    if ids.len() > 1 {
        tarea.tope = ids.len() / 2;
        for id in ids.into_iter().rev() {
            tarea.cola.push_front(id);
        }
    } else {
        tarea.retenidas.extend(ids);
        tarea.informe.retenidas = tarea.retenidas.len();
    }
}

/// 30 s, 1, 2, 5 y 15 minutos, y luego cada 15.
pub fn espera_antes_de_reintentar(fallos: u32) -> Duration {
    const ESPERAS: [u64; 5] = [30, 60, 120, 300, 900];
    let indice = (fallos.max(1) - 1).min(4) as usize;
    Duration::from_secs(ESPERAS[indice])
}
