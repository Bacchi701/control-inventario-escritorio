//! Sincronizar con el celular: cuándo, con qué aviso y con qué diálogo.
//!
//! El núcleo parte cada acción en pasos. Aquí `preparar` y `aplicar` corren en el hilo de
//! la ventana y la red, en otro. Hay una sola tarea a la vez: lo que ella pide pasa delante
//! de lo de fondo en cuanto vuelve la respuesta que esté en camino. Sin sincronización
//! configurada no queda ningún reloj andando.

use std::cell::{Cell, RefCell};
use std::collections::{HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use chrono::{DateTime, Local};
use nucleo::Taller;
use nucleo::sincronizacion::{
    Codigo, Conexion, Equipo, EstadoSincronizacion, Fallo, Informe, Llavero, Motor, Paso,
    Reemplazo, Relevo, Respuesta, Resultado, SinRed, Tarea, Transporte, espera_antes_de_reintentar,
};
use slint::{ComponentHandle, Timer, TimerMode};

use super::textos::{self, plural};
use super::{App, Dialogo, Pantalla, Rutas, Tras, con, global, hoja, modelo};
use crate::arranque::junto_a;
use crate::form::Campo;
use crate::interfaz::{Ajustes, AvisoCelular, FilaEquipo, Principal};

/// Lo que la app necesita para sincronizar. Las pruebas ponen los suyos.
pub struct Enlace {
    pub transporte: Arc<dyn Transporte + Send + Sync>,
    pub llavero: Box<dyn Llavero + Send>,
    /// Si la app está en primer plano: solo entonces se consulta cada minuto.
    pub activa: Box<dyn Fn() -> bool>,
}

/// Tras el último cambio.
const TRAS_CAMBIO: Duration = Duration::from_secs(3);
const CADA: Duration = Duration::from_secs(60);
/// Lo que dura un código para conectar el celular.
const VIGENCIA: Duration = Duration::from_secs(600);
/// El QR en pantalla mide al menos esto.
const LADO_QR: usize = 280;

/// Los archivos que acompañan a la base.
const ULTIMA: &str = ".sincronizado";
const AVISOS: &str = ".avisos";
pub(crate) const RESTAURADA: &str = ".restaurada";

/// Para qué se lanzó una tarea: decide qué se le dice al terminar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Motivo {
    Fondo,
    /// «Sincronizar ahora».
    Ahora,
    Crear,
    Recuperar,
    Elegir,
    Reemplazar,
    /// Sincronizar antes de invitar: un celular no se conecta hasta que lo de aquí llegó.
    AntesDeInvitar,
    /// La lista, para saber qué equipos ya había antes de crear el código.
    ListaParaInvitar,
    Invitar,
    /// La lista de Ajustes.
    Equipos,
    /// Ver si ya apareció el celular que está leyendo el código.
    Esperando,
    Revocar,
    Dejar,
    AntesDeRestaurar,
}

impl Motivo {
    fn lo_pidio(self) -> bool {
        !matches!(self, Motivo::Fondo | Motivo::Equipos | Motivo::Esperando)
    }
    /// Ella pidió esto y lo está esperando.
    fn bloquea(self) -> bool {
        matches!(
            self,
            Motivo::Crear
                | Motivo::Recuperar
                | Motivo::Elegir
                | Motivo::Reemplazar
                | Motivo::AntesDeInvitar
                | Motivo::ListaParaInvitar
                | Motivo::Invitar
                | Motivo::Dejar
                | Motivo::AntesDeRestaurar
        )
    }
    fn sincroniza(self) -> bool {
        matches!(
            self,
            Motivo::Fondo
                | Motivo::Ahora
                | Motivo::Crear
                | Motivo::Recuperar
                | Motivo::Elegir
                | Motivo::Reemplazar
                | Motivo::AntesDeInvitar
        )
    }
}

/// Lo ya avisado de lo que la tarea cambió en la base. Se avisa en cuanto cambia, no al
/// terminar: la tarea puede fallar o la app cerrarse antes.
#[derive(Default)]
struct Anotado {
    relevo: Option<Relevo>,
    atras: bool,
    reemplazo: Option<Reemplazo>,
}

/// La base vuelve del otro hilo con la tarea y cómo le fue.
type Aplicada = (Taller, Tarea, nucleo::Result<()>);

enum Espera {
    Red(Box<Tarea>, Receiver<Result<Respuesta, SinRed>>),
    /// Aplicando en otro hilo un cambio grande. Mientras, la app no tiene la base.
    Base(Receiver<Aplicada>),
}

struct EnCurso {
    motivo: Motivo,
    anotado: Anotado,
    espera: Espera,
}

struct Invitacion {
    dialogo: Rc<Dialogo>,
    vence: Instant,
    conocidos: HashSet<String>,
    segundos: u32,
}

type AlComprobar = Box<dyn FnOnce(&Rc<App>)>;

pub(crate) struct Celular {
    motor: Arc<Mutex<Motor>>,
    /// La última hora vista estaba mal.
    hora_mal: Cell<bool>,
    transporte: Arc<dyn Transporte + Send + Sync>,
    activa: Box<dyn Fn() -> bool>,
    en_curso: RefCell<Option<EnCurso>>,
    cola: RefCell<VecDeque<(Tarea, Motivo)>>,
    /// Solo anda mientras hay una petición en camino.
    reloj_red: Timer,
    /// La próxima sincronización sola.
    reloj: Timer,
    proxima: Cell<Option<Duration>>,
    reloj_codigo: Timer,
    fallos: Cell<u32>,
    sin_conexion: Cell<Option<Fallo>>,
    /// Ella anotó algo que todavía no se intenta enviar.
    cambios: Cell<bool>,
    preguntado: Cell<bool>,
    equipos: RefCell<Vec<Equipo>>,
    conocidos: RefCell<HashSet<String>>,
    invitacion: RefCell<Option<Invitacion>>,
    al_comprobar: RefCell<Option<AlComprobar>>,
}

impl Celular {
    pub(super) fn new(enlace: Enlace, rutas: &Rutas) -> Celular {
        Celular {
            motor: Arc::new(Mutex::new(Motor::new(enlace.llavero, &rutas.copias))),
            hora_mal: Cell::new(false),
            transporte: enlace.transporte,
            activa: enlace.activa,
            en_curso: RefCell::default(),
            cola: RefCell::default(),
            reloj_red: Timer::default(),
            reloj: Timer::default(),
            proxima: Cell::new(None),
            reloj_codigo: Timer::default(),
            fallos: Cell::new(0),
            sin_conexion: Cell::new(None),
            cambios: Cell::new(false),
            preguntado: Cell::new(false),
            equipos: RefCell::default(),
            conocidos: RefCell::default(),
            invitacion: RefCell::default(),
            al_comprobar: RefCell::default(),
        }
    }

    fn motor(&self) -> MutexGuard<'_, Motor> {
        self.motor.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Lo que se puede sincronizar solo en ese estado, aunque ahora no haya red.
fn se_reintenta(estado: &EstadoSincronizacion, copia_sin_decidir: bool) -> bool {
    matches!(estado.conexion, Conexion::Activa | Conexion::Registrando)
        && (estado.reemplazo_a_medias || !copia_sin_decidir)
}

fn leer_lineas(ruta: &Path) -> Vec<String> {
    fs::read_to_string(ruta)
        .map(|t| t.lines().map(str::to_owned).collect())
        .unwrap_or_default()
}

fn fecha_local(ms: i64) -> Option<chrono::NaiveDateTime> {
    DateTime::from_timestamp_millis(ms).map(|f| f.with_timezone(&Local).naive_local())
}

/// Las dos opciones al recuperar una copia con la sincronización activa.
pub(super) fn campos_de_restaurar() -> Vec<Vec<Campo>> {
    vec![
        vec![Campo::segmentos(
            "equipos",
            "Este computador sincroniza con otros equipos",
            &[
                "Solo reparar este computador",
                "Volver todos los equipos a esta copia",
            ],
            0,
        )],
        vec![Campo::nota(
            "",
            "Solo reparar: la copia se pone al día con lo último de los otros equipos.",
        )],
        vec![Campo::nota(
            "",
            "Volver todos: lo anotado en todos los equipos se cambia por lo de la copia. Necesita internet, y cada equipo guarda antes una copia.",
        )],
    ]
}

impl App {
    // ---------- Arranque y relojes ----------

    pub(super) fn conectar_celular(self: &Rc<Self>, v: &Principal) {
        let g = v.global::<Ajustes>();
        g.on_quitar_equipo(self.al(|app, id: slint::SharedString| app.quitar_equipo(&id)));
    }

    /// Al abrir la app.
    pub(super) fn celular_al_abrir(self: &Rc<Self>) {
        let Some(estado) = self.estado_celular() else {
            return;
        };
        if estado.conexion == Conexion::Ninguna {
            let _ = fs::remove_file(self.marca_restaurada());
        } else if estado.conexion == Conexion::Ilegible {
            self.avisar(
                "No se pueden leer las llaves de la sincronización. Mira Ajustes, en Celular",
                None,
            );
            self.reprogramar();
        } else if self.marca_restaurada().exists() && !estado.reemplazo_a_medias {
            self.preguntar_tras_restaurar();
        } else {
            // También con la elección pendiente: así se vuelve a preguntar.
            self.lanzar(Tarea::sincronizar(), Motivo::Fondo);
        }
    }

    fn estado_celular(self: &Rc<Self>) -> Option<EstadoSincronizacion> {
        let r = self
            .taller
            .borrow()
            .as_ref()
            .map(|t| self.celular.motor().estado(t))?;
        r.map_err(|e| self.avisar(textos::error_al_leer(&e), None))
            .ok()
    }

    fn marca_restaurada(&self) -> PathBuf {
        junto_a(&self.rutas.base, RESTAURADA)
    }

    /// Hay algo hablando con el servidor, o esperando turno.
    pub fn red_ocupada(&self) -> bool {
        self.celular.en_curso.borrow().is_some() || !self.celular.cola.borrow().is_empty()
    }

    /// Cuánto falta, como se programó, para la próxima sincronización sola.
    pub fn proxima_sincronizacion(&self) -> Option<Duration> {
        self.celular.proxima.get()
    }

    /// Recuperó una copia y todavía no dice qué pasa con los otros equipos.
    fn falta_decidir_la_copia(self: &Rc<Self>) -> bool {
        self.marca_restaurada().exists()
            && self.estado_celular().is_some_and(|e| !e.reemplazo_a_medias)
    }

    /// Lo que la app está esperando de la red y ella también: la ventana está ocupada, pero
    /// se puede cerrar. Mientras se cambia la base, no.
    pub(super) fn celular_bloquea(&self) -> bool {
        let en_curso = match self.celular.en_curso.borrow().as_ref() {
            Some(EnCurso {
                espera: Espera::Base(_),
                ..
            }) => return false,
            Some(e) => e.motivo.bloquea(),
            None => false,
        };
        en_curso || self.celular.cola.borrow().iter().any(|c| c.1.bloquea())
    }

    /// Ella anotó algo: se envía a los tres segundos del último cambio.
    pub(super) fn celular_cambio(self: &Rc<Self>) {
        if self.celular.proxima.get().is_none() {
            return;
        }
        self.celular.cambios.set(true);
        // Con fallos se respetan las esperas del contrato.
        if self.celular.fallos.get() == 0 {
            self.programar(TRAS_CAMBIO);
        }
    }

    fn programar(self: &Rc<Self>, en: Duration) {
        self.celular.proxima.set(Some(en));
        let yo = Rc::downgrade(self);
        self.celular
            .reloj
            .start(TimerMode::SingleShot, en, move || {
                con(&yo, App::vencer_reloj);
            });
    }

    fn reprogramar(self: &Rc<Self>) {
        let estado = self.estado_celular();
        let marcada = self.marca_restaurada().exists();
        let puede = estado.as_ref().is_some_and(|e| match e.conexion {
            // Puede ser pasajero: se vuelve a probar, cada vez más tarde.
            Conexion::Ilegible => true,
            // Hasta que se le pueda preguntar.
            Conexion::PorDecidir => !self.celular.preguntado.get() && !marcada,
            _ => se_reintenta(e, marcada),
        });
        if !puede {
            self.celular.reloj.stop();
            self.celular.proxima.set(None);
            return;
        }
        let ilegible = estado.is_some_and(|e| e.conexion == Conexion::Ilegible);
        let fallos = self.celular.fallos.get().max(u32::from(ilegible));
        self.programar(if fallos > 0 {
            espera_antes_de_reintentar(fallos)
        } else if self.celular.cambios.get() {
            TRAS_CAMBIO
        } else {
            CADA
        });
    }

    /// Se cumplió el plazo.
    pub fn vencer_reloj(self: &Rc<Self>) {
        let de_rutina = self.celular.fallos.get() == 0 && !self.celular.cambios.get();
        if de_rutina && !(self.celular.activa)() {
            self.programar(CADA);
        } else {
            self.lanzar(Tarea::sincronizar(), Motivo::Fondo);
        }
    }

    // ---------- La tarea en curso ----------

    /// Antes de reemplazar la base: nada de lo que estuviera en camino se le aplica.
    pub(super) fn celular_suspender(&self) {
        self.celular.en_curso.borrow_mut().take();
        self.celular.cola.borrow_mut().clear();
        self.celular.reloj_red.stop();
        self.celular.reloj.stop();
        self.celular.proxima.set(None);
    }

    /// Con la base abierta otra vez.
    pub(super) fn celular_reanudar(self: &Rc<Self>) {
        self.reprogramar();
    }

    fn lanzar(self: &Rc<Self>, tarea: Tarea, motivo: Motivo) {
        // Sin base abierta no hay nada que sincronizar todavía.
        if self.taller.borrow().is_none() {
            return;
        }
        // Con una copia sin decidir, sincronizar la mezclaría sin preguntar.
        if matches!(
            motivo,
            Motivo::Fondo | Motivo::Ahora | Motivo::AntesDeInvitar
        ) && self.falta_decidir_la_copia()
        {
            if motivo.lo_pidio() && self.dialogo_actual().is_none() {
                self.preguntar_tras_restaurar();
            }
            return;
        }
        // Otra tarea que sincroniza, en curso o en espera, ya hace lo de fondo.
        if motivo == Motivo::Fondo {
            let ya = self
                .celular
                .en_curso
                .borrow()
                .as_ref()
                .is_some_and(|e| e.motivo.sincroniza())
                || self.celular.cola.borrow().iter().any(|c| c.1.sincroniza());
            if ya {
                return;
            }
        }
        {
            let mut cola = self.celular.cola.borrow_mut();
            if motivo.lo_pidio() {
                let turno = cola.iter().take_while(|c| c.1.lo_pidio()).count();
                cola.insert(turno, (tarea, motivo));
            } else {
                cola.push_back((tarea, motivo));
            }
        }
        if motivo.bloquea() {
            self.ver(|v| v.set_ocupado(true));
        }
        self.mover();
    }

    /// Avanza lo que esté en la cola mientras no haya una petición en camino.
    fn mover(self: &Rc<Self>) {
        loop {
            if self.celular.en_curso.borrow().is_some() {
                return;
            }
            let siguiente = self.celular.cola.borrow_mut().pop_front();
            let Some((tarea, motivo)) = siguiente else {
                self.celular.reloj_red.stop();
                return;
            };
            self.avanzar(tarea, motivo, Anotado::default());
        }
    }

    /// Pide el paso siguiente: una petición, que sale en otro hilo, o el final.
    fn avanzar(self: &Rc<Self>, mut tarea: Tarea, motivo: Motivo, mut anotado: Anotado) {
        if motivo.sincroniza() {
            self.celular.cambios.set(false);
        }
        let paso = self
            .taller
            .borrow_mut()
            .as_mut()
            .map(|t| self.celular.motor().preparar(t, &mut tarea));
        match paso {
            // Sin base abierta: se hará después.
            None => {}
            Some(Err(e)) => self.no_se_pudo(&e, motivo),
            Some(Ok(Paso::Pedir(peticion))) => {
                let (envia, recibe) = channel();
                let transporte = self.celular.transporte.clone();
                std::thread::spawn(move || {
                    // Si nadie espera la respuesta, la app se está cerrando.
                    let _ = envia.send(peticion.enviar(transporte.as_ref()));
                });
                *self.celular.en_curso.borrow_mut() = Some(EnCurso {
                    motivo,
                    anotado,
                    espera: Espera::Red(Box::new(tarea), recibe),
                });
                if !self.celular.reloj_red.running() {
                    let yo = Rc::downgrade(self);
                    self.celular.reloj_red.start(
                        TimerMode::Repeated,
                        Duration::from_millis(30),
                        move || con(&yo, App::recoger),
                    );
                }
            }
            Some(Ok(Paso::Listo(fin))) => {
                self.desocupar(motivo);
                self.terminar(motivo, fin.resultado, &fin.informe, &mut anotado);
            }
        }
    }

    fn recoger(self: &Rc<Self>) {
        let lista = match self.celular.en_curso.borrow().as_ref().map(|e| &e.espera) {
            Some(Espera::Red(_, recibe)) => match recibe.try_recv() {
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => Ok(Err(SinRed)),
                Ok(r) => Ok(r),
            },
            Some(Espera::Base(recibe)) => match recibe.try_recv() {
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => Err(None),
                Ok(aplicada) => Err(Some(aplicada)),
            },
            None => return,
        };
        let Some(actual) = self.celular.en_curso.borrow_mut().take() else {
            return;
        };
        let (motivo, anotado) = (actual.motivo, actual.anotado);
        match (actual.espera, lista) {
            (Espera::Red(mut tarea, _), Ok(respuesta)) => {
                let demora = self
                    .taller
                    .borrow()
                    .as_ref()
                    .is_some_and(|t| tarea.aplicar_demora(t, &respuesta));
                if demora {
                    self.aplicar_aparte(*tarea, respuesta, motivo, anotado);
                    return;
                }
                let aplicado = self
                    .taller
                    .borrow_mut()
                    .as_mut()
                    .map(|t| self.celular.motor().aplicar(t, &mut tarea, respuesta));
                if let Some(r) = aplicado {
                    self.tras_aplicar(*tarea, r, motivo, anotado);
                }
            }
            (Espera::Base(_), Err(Some((taller, tarea, r)))) => {
                *self.taller.borrow_mut() = Some(taller);
                self.desocupar(motivo);
                if !motivo.bloquea() && !self.celular_bloquea() && !self.trabajando() {
                    self.ver(|v| v.set_ocupado(false));
                }
                self.tras_aplicar(tarea, r, motivo, anotado);
            }
            // El hilo murió con la base: se vuelve a abrir.
            (Espera::Base(_), _) => {
                self.ver(|v| v.set_ocupado(false));
                self.reabrir();
            }
            _ => {}
        }
        self.mover();
    }

    /// Cambiar un taller grande tarda segundos: la base pasa a otro hilo y la ventana
    /// muestra que está trabajando.
    fn aplicar_aparte(
        self: &Rc<Self>,
        mut tarea: Tarea,
        respuesta: Result<Respuesta, SinRed>,
        motivo: Motivo,
        anotado: Anotado,
    ) {
        let Some(mut taller) = self.taller.borrow_mut().take() else {
            return;
        };
        let motor = self.celular.motor.clone();
        let (envia, recibe) = channel();
        std::thread::spawn(move || {
            let r = motor
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .aplicar(&mut taller, &mut tarea, respuesta);
            // Si nadie espera, la app se está cerrando: la transacción ya terminó.
            let _ = envia.send((taller, tarea, r));
        });
        *self.celular.en_curso.borrow_mut() = Some(EnCurso {
            motivo,
            anotado,
            espera: Espera::Base(recibe),
        });
        self.ver(|v| v.set_ocupado(true));
    }

    fn tras_aplicar(
        self: &Rc<Self>,
        tarea: Tarea,
        aplicado: nucleo::Result<()>,
        motivo: Motivo,
        mut anotado: Anotado,
    ) {
        // Antes que nada: lo que cambió la base queda avisado.
        self.avisar_cambios(tarea.informe(), &mut anotado);
        if let Err(e) = aplicado {
            self.no_se_pudo(&e, motivo);
        } else if !motivo.lo_pidio() && self.celular.cola.borrow().iter().any(|c| c.1.lo_pidio()) {
            let informe = tarea.informe().clone();
            self.atender_informe(&informe, motivo, &mut anotado);
        } else {
            self.avanzar(tarea, motivo, anotado);
        }
    }

    /// Ya no se espera nada de `motivo`: se libera la ventana, salvo que otra cosa la ocupe.
    fn desocupar(self: &Rc<Self>, motivo: Motivo) {
        if motivo.bloquea() && !self.celular_bloquea() && !self.trabajando() {
            self.ver(|v| v.set_ocupado(false));
        }
    }

    fn no_se_pudo(self: &Rc<Self>, e: &nucleo::Error, motivo: Motivo) {
        self.celular.fallos.set(self.celular.fallos.get() + 1);
        self.desocupar(motivo);
        if motivo.lo_pidio() {
            self.avisar(textos::error(e), None);
        }
        self.reprogramar();
    }

    // ---------- Cómo terminó ----------

    /// Avisa, apenas pasa, lo que la tarea cambió en la base.
    fn avisar_cambios(self: &Rc<Self>, informe: &Informe, anotado: &mut Anotado) {
        if informe.servidor_atras && !anotado.atras {
            anotado.atras = true;
            self.anotar_aviso(textos::SERVIDOR_ATRAS, "La sincronización volvió atrás");
        }
        // Con la hora, dos reemplazos seguidos son dos avisos.
        let cuando = Local::now().format("%d/%m %H:%M:%S");
        if informe.relevo != anotado.relevo
            && let Some(relevo) = informe.relevo
        {
            anotado.relevo = informe.relevo;
            self.anotar_aviso(
                &format!("{cuando}. {}", textos::relevo(relevo)),
                "Otro equipo reemplazó los datos",
            );
        }
        if informe.reemplazo == anotado.reemplazo {
            return;
        }
        anotado.reemplazo = informe.reemplazo;
        match informe.reemplazo {
            Some(r @ Reemplazo::Hecho { posteriores }) => {
                // Termine como termine la tarea, los otros equipos ya tienen la copia.
                let _ = fs::remove_file(self.marca_restaurada());
                let sin_pasar =
                    informe.retenidas + self.estado_celular().map_or(0, |e| e.con_hora_futura);
                let texto = textos::reemplazo(r, sin_pasar);
                if posteriores > 0 || sin_pasar > 0 {
                    self.anotar_aviso(&format!("{cuando}. {texto}"), "Listo, con un detalle");
                } else {
                    self.avisar(&texto, None);
                }
            }
            Some(r @ Reemplazo::Abandonado) => {
                self.anotar_aviso(
                    &format!("{cuando}. {}", textos::reemplazo(r, 0)),
                    "No se cambiaron los datos de los demás",
                );
            }
            None => {}
        }
    }

    /// Lo que hay que avisar o redibujar, haya terminado o no la tarea.
    fn atender_informe(self: &Rc<Self>, informe: &Informe, motivo: Motivo, anotado: &mut Anotado) {
        self.avisar_cambios(informe, anotado);
        if informe.hora_dudosa {
            self.celular.hora_mal.set(true);
            self.anotar_aviso(
                textos::HORA_DUDOSA,
                "Revisa la fecha y hora de este computador",
            );
        }
        if informe.ilegibles > 0 {
            self.anotar_aviso(
                &textos::ilegibles(informe.ilegibles),
                "Hay cambios sin leer",
            );
        }
        if informe.retenidas > 0 && motivo == Motivo::Ahora {
            self.anotar_aviso(
                &textos::retenidas(informe.retenidas),
                "Hay anotaciones sin enviar",
            );
        }
        let cambio = informe.recibidas > 0
            || !informe.copias.is_empty()
            || informe.reemplazo.is_some()
            || informe.servidor_atras;
        if cambio {
            self.refrescar_de_fondo();
        }
    }

    fn terminar(
        self: &Rc<Self>,
        motivo: Motivo,
        resultado: Resultado,
        informe: &Informe,
        anotado: &mut Anotado,
    ) {
        self.atender_informe(informe, motivo, anotado);
        if !matches!(resultado, Resultado::Fallo(_)) && motivo != Motivo::Esperando {
            self.celular.fallos.set(0);
            self.celular.sin_conexion.set(None);
        }
        match resultado {
            Resultado::Sincronizado => self.al_sincronizar(motivo, informe),
            Resultado::Fallo(f) => {
                if f != Fallo::Interrumpido && motivo != Motivo::Esperando {
                    self.celular.fallos.set(self.celular.fallos.get() + 1);
                    self.celular.sin_conexion.set(Some(f));
                }
                let marcada = self.marca_restaurada().exists();
                let solo = motivo.sincroniza()
                    && self
                        .estado_celular()
                        .is_some_and(|e| se_reintenta(&e, marcada));
                if motivo == Motivo::AntesDeRestaurar {
                    self.celular.al_comprobar.borrow_mut().take();
                    self.avisar(
                        "Sin conexión a internet. No se cambió nada: inténtalo cuando vuelva",
                        None,
                    );
                } else if motivo.lo_pidio() {
                    self.avisar(textos::fallo(f, solo), None);
                }
            }
            Resultado::HayQueElegir { .. } => {
                let libre = self.dialogo_actual().is_none();
                if libre && (motivo.lo_pidio() || !self.celular.preguntado.get()) {
                    self.elegir_datos();
                }
            }
            Resultado::Invitacion { codigo, .. } => self.mostrar_codigo(&codigo),
            Resultado::Equipos(equipos) => self.al_listar(motivo, equipos),
            Resultado::Revocado => {
                self.avisar("Equipo quitado", None);
                self.lanzar(Tarea::listar_equipos(), Motivo::Equipos);
            }
            Resultado::SinAcceso => {
                self.celular.equipos.borrow_mut().clear();
                let _ = fs::remove_file(self.marca_restaurada());
                if let Some(t) = textos::resultado(&Resultado::SinAcceso) {
                    self.anotar_aviso(&t, "Este computador ya no sincroniza");
                }
            }
            Resultado::Dejado { conviene_revocar } => {
                self.celular.equipos.borrow_mut().clear();
                let _ = fs::remove_file(self.marca_restaurada());
                if let Some(t) = textos::resultado(&Resultado::Dejado { conviene_revocar }) {
                    self.avisar(&t, None);
                }
            }
            Resultado::Rechazado(r) => {
                let texto = textos::rechazo(r, motivo == Motivo::Crear);
                self.anotar_aviso(texto, texto);
            }
            otro => {
                if motivo == Motivo::AntesDeRestaurar {
                    self.celular.al_comprobar.borrow_mut().take();
                }
                if motivo.lo_pidio()
                    && let Some(t) = textos::resultado(&otro)
                {
                    self.avisar(&t, None);
                }
            }
        }
        self.reprogramar();
        if self.pantalla() == Pantalla::Ajustes {
            self.refrescar_celular();
        }
    }

    fn al_sincronizar(self: &Rc<Self>, motivo: Motivo, informe: &Informe) {
        if motivo == Motivo::AntesDeRestaurar {
            let seguir = self.celular.al_comprobar.borrow_mut().take();
            if let Some(seguir) = seguir {
                seguir(self);
            }
            return;
        }
        // Con la hora mal no se envió nada: no cuenta como sincronizado.
        if !informe.hora_dudosa {
            let ahora = chrono::Utc::now().timestamp_millis();
            let _ = fs::write(junto_a(&self.rutas.base, ULTIMA), ahora.to_string());
            self.celular.hora_mal.set(false);
        }
        self.celular.preguntado.set(false);
        match motivo {
            Motivo::AntesDeInvitar => {
                let futuras = self.estado_celular().map_or(0, |e| e.con_hora_futura);
                if informe.hora_dudosa {
                    self.avisar(textos::HORA_DUDOSA, None);
                } else if futuras > 0 {
                    self.avisar(
                        "Antes de conectar el celular, repara en Ajustes la fecha de las anotaciones adelantadas",
                        None,
                    );
                } else {
                    self.lanzar(Tarea::listar_equipos(), Motivo::ListaParaInvitar);
                }
            }
            Motivo::Elegir | Motivo::Reemplazar => {
                let _ = fs::remove_file(self.marca_restaurada());
                if informe.reemplazo.is_none() && !informe.hora_dudosa {
                    self.avisar("Listo. Este computador está al día", None);
                }
            }
            Motivo::Crear => self.abrir_hoja(),
            Motivo::Recuperar => self.avisar("Listo. Este computador ya tiene tus datos", None),
            Motivo::Ahora if informe.hora_dudosa => self.avisar(textos::HORA_DUDOSA, None),
            Motivo::Ahora if informe.retenidas == 0 => self.avisar("Todo al día", None),
            _ => {}
        }
    }

    /// Un aviso importante: queda en Ajustes hasta que ella lo quite, y abajo sale corto.
    /// Lo que ya está pendiente no vuelve a salir.
    fn anotar_aviso(self: &Rc<Self>, texto: &str, corto: &str) {
        let ruta = junto_a(&self.rutas.base, AVISOS);
        let mut avisos = leer_lineas(&ruta);
        if avisos.iter().any(|a| a == texto) {
            return;
        }
        avisos.push(texto.to_owned());
        if fs::write(&ruta, avisos.join("\n")).is_err() {
            self.avisar(texto, None);
        } else if corto == texto {
            self.avisar(corto, None);
        } else {
            self.avisar(&format!("{corto}. Mira Ajustes, en Celular"), None);
        }
    }

    pub(super) fn hay_avisos_del_celular(&self) -> bool {
        junto_a(&self.rutas.base, AVISOS).exists()
    }

    // ---------- Ajustes ----------

    pub(super) fn accion_celular(self: &Rc<Self>, accion: &str) {
        match accion {
            "activar" => self.pedir_codigo(true),
            "recuperar" => self.pedir_codigo(false),
            "hoja" => self.abrir_hoja(),
            "ahora" => self.lanzar(Tarea::sincronizar(), Motivo::Ahora),
            "conectar" => self.lanzar(Tarea::sincronizar(), Motivo::AntesDeInvitar),
            "llaves" => self.confirmar_quitar_llaves(),
            "elegir" => {
                if self.marca_restaurada().exists() {
                    self.preguntar_tras_restaurar();
                } else {
                    self.elegir_datos();
                }
            }
            "reparar" => self.confirmar_reparar(),
            "dejar" => self.confirmar_dejar(),
            otra => {
                if let Some(texto) = otra.strip_prefix("entendido:") {
                    self.quitar_aviso_anotado(texto);
                }
            }
        }
    }

    /// «Entendido» quita solo ese aviso.
    fn quitar_aviso_anotado(self: &Rc<Self>, texto: &str) {
        let ruta = junto_a(&self.rutas.base, AVISOS);
        let mut avisos = leer_lineas(&ruta);
        avisos.retain(|a| a != texto);
        let escrito = if avisos.is_empty() {
            fs::remove_file(&ruta)
        } else {
            fs::write(&ruta, avisos.join("\n"))
        };
        if escrito.is_err() {
            self.avisar("No se pudo quitar el aviso", None);
        }
        self.refrescar_celular();
    }

    fn confirmar_quitar_llaves(self: &Rc<Self>) {
        self.preguntar(
            "¿Quitar las llaves dañadas?",
            "Tus datos quedan en este computador. Para volver a sincronizar vas a necesitar tu hoja de recuperación.",
            "Quitar",
            true,
            |app| app.lanzar(Tarea::dejar(), Motivo::Dejar),
        );
    }

    /// Al entrar a Ajustes se pide la lista de equipos.
    pub(super) fn celular_al_ver_ajustes(self: &Rc<Self>) {
        let activa = self
            .estado_celular()
            .is_some_and(|e| e.conexion == Conexion::Activa);
        let en_eso = self
            .celular
            .en_curso
            .borrow()
            .as_ref()
            .is_some_and(|e| e.motivo == Motivo::Equipos);
        if activa && !en_eso {
            self.lanzar(Tarea::listar_equipos(), Motivo::Equipos);
        }
    }

    pub(super) fn refrescar_celular(self: &Rc<Self>) {
        let Some(estado) = self.estado_celular() else {
            return;
        };
        let ahora = Local::now().naive_local();
        let numero = match estado.conexion {
            Conexion::Ninguna => 0,
            Conexion::Registrando => 1,
            Conexion::Activa => 2,
            Conexion::PorDecidir => 3,
            Conexion::Ilegible => 4,
        };
        let marcada = self.marca_restaurada().exists();
        let mut lineas: Vec<String> = Vec::new();
        if !matches!(estado.conexion, Conexion::Ninguna | Conexion::Ilegible) {
            if estado.conexion == Conexion::Registrando {
                lineas.push("Falta terminar de activar. Se intentará solo".into());
            } else {
                let ultima = fs::read_to_string(junto_a(&self.rutas.base, ULTIMA))
                    .ok()
                    .and_then(|t| fecha_local(t.trim().parse().ok()?));
                lineas.push(ultima.map_or_else(
                    || "Todavía no se ha sincronizado".into(),
                    |f| format!("Última sincronización: {}", textos::momento(f, ahora)),
                ));
                lineas.push(textos::por_enviar(estado.pendientes));
            }
            if estado.reemplazo_a_medias {
                lineas.push("Falta terminar de pasar tus datos a los otros equipos".into());
            }
            if let Some(f) = self.celular.sin_conexion.get() {
                lineas.push(textos::fallo(f, se_reintenta(&estado, marcada)).into());
            }
        }

        let aviso = |texto: String, boton: &str, accion: &str| AvisoCelular {
            texto: texto.into(),
            boton: boton.into(),
            accion: accion.into(),
        };
        let mut avisos = Vec::new();
        if estado.hoja_sin_guardar {
            avisos.push(aviso(
                "Todavía no guardas tu hoja de recuperación. Sin ella, si pierdes tus equipos pierdes tus datos".into(),
                "Guardar la hoja",
                "hoja",
            ));
        }
        if estado.conexion == Conexion::Ilegible {
            avisos.push(aviso(
                "No se pueden leer las llaves de la sincronización de este computador. Tus datos están aquí y no se borró nada".into(),
                "Quitar las llaves",
                "llaves",
            ));
        } else if estado.conexion != Conexion::Ninguna && marcada {
            avisos.push(aviso(
                "Recuperaste una copia y falta decidir qué pasa con los otros equipos".into(),
                "Elegir",
                "elegir",
            ));
        } else if estado.conexion == Conexion::PorDecidir && self.celular.hora_mal.get() {
            avisos.push(aviso(
                "Todavía no se ha enviado nada: revisa la fecha y la hora de este computador"
                    .into(),
                "Probar otra vez",
                "ahora",
            ));
        } else if estado.conexion == Conexion::PorDecidir {
            avisos.push(aviso(
                "Falta elegir con qué datos quedarte. Mientras tanto no se sincroniza".into(),
                "Elegir",
                "elegir",
            ));
        }
        if estado.puede_reparar_hora {
            let n = i64::try_from(estado.con_hora_futura).unwrap_or(i64::MAX);
            avisos.push(aviso(
                format!(
                    "Hay {} con la fecha adelantada que no se pueden enviar",
                    plural(n, "anotación", "anotaciones")
                ),
                "Reparar",
                "reparar",
            ));
        }
        for texto in leer_lineas(&junto_a(&self.rutas.base, AVISOS)) {
            let accion = format!("entendido:{texto}");
            avisos.push(aviso(texto, "Entendido", &accion));
        }

        let equipos: Vec<FilaEquipo> =
            if matches!(estado.conexion, Conexion::Ninguna | Conexion::Ilegible) {
                Vec::new()
            } else {
                self.celular
                    .equipos
                    .borrow()
                    .iter()
                    .map(|e| FilaEquipo {
                        id: e.id.as_str().into(),
                        nombre: e.nombre.as_deref().unwrap_or("Equipo sin nombre").into(),
                        detalle: if e.este {
                            "Este computador".into()
                        } else {
                            fecha_local(e.visto)
                                .map_or_else(String::new, |f| {
                                    format!("Última conexión {}", textos::momento(f, ahora))
                                })
                                .into()
                        },
                        este: e.este,
                    })
                    .collect()
            };
        self.ver(|v| {
            let g = global::<Ajustes>(v);
            g.set_celular_estado(numero);
            g.set_celular_lineas(modelo(
                lineas.iter().map(slint::SharedString::from).collect(),
            ));
            g.set_celular_avisos(modelo(avisos));
            g.set_celular_equipos(modelo(equipos));
        });
    }

    fn al_listar(self: &Rc<Self>, motivo: Motivo, equipos: Vec<Equipo>) {
        let ids: HashSet<String> = equipos.iter().map(|e| e.id.clone()).collect();
        let nuevo = if motivo == Motivo::Esperando {
            let invitacion = self.celular.invitacion.borrow();
            invitacion.as_ref().and_then(|i| {
                equipos
                    .iter()
                    .find(|e| !i.conocidos.contains(&e.id))
                    .map(|e| (i.dialogo.clone(), e.nombre.clone()))
            })
        } else {
            None
        };
        let mut equipos = equipos;
        // Este computador primero y los demás por nombre: el servidor no promete un orden.
        equipos.sort_by(|a, b| (!a.este, &a.nombre, &a.id).cmp(&(!b.este, &b.nombre, &b.id)));
        *self.celular.equipos.borrow_mut() = equipos;
        if motivo == Motivo::ListaParaInvitar {
            *self.celular.conocidos.borrow_mut() = ids;
            self.lanzar(Tarea::invitar(), Motivo::Invitar);
        }
        if let Some((dialogo, nombre)) = nuevo {
            self.celular.invitacion.borrow_mut().take();
            self.celular.reloj_codigo.stop();
            if self
                .dialogo_actual()
                .is_some_and(|d| Rc::ptr_eq(&d, &dialogo))
            {
                self.cerrar_dialogo();
            }
            self.avisar(
                &format!(
                    "Se conectó {}",
                    nombre.as_deref().unwrap_or("un equipo nuevo")
                ),
                None,
            );
            // Para mandarle lo que haya sin enviar.
            self.lanzar(Tarea::sincronizar(), Motivo::Fondo);
        }
    }

    // ---------- Activar, recuperar y la hoja ----------

    fn pedir_codigo(self: &Rc<Self>, crear: bool) {
        let etiqueta = if crear {
            "Código de activación"
        } else {
            "Código de la hoja"
        };
        let form = self.formulario(vec![
            vec![Campo::parrafo("codigo", etiqueta).obligatorio()],
            vec![
                Campo::texto("equipo", "Nombre de este equipo")
                    .obligatorio()
                    .valor("Computador"),
            ],
        ]);
        let (titulo, texto, aceptar) = if crear {
            (
                "Activar la sincronización",
                "Pega aquí el código de activación que te dieron.",
                "Activar",
            )
        } else {
            (
                "Recuperar con la hoja",
                "Pega el código que está debajo del dibujo, en tu hoja de recuperación.",
                "Recuperar",
            )
        };
        self.abrir(
            Dialogo::new(titulo, form, aceptar, move |app, f| {
                let (codigo, nombre) = (f.texto("codigo"), f.texto("equipo"));
                let tarea = if crear {
                    app.celular.motor().crear(&codigo, &nombre)
                } else {
                    app.celular.motor().recuperar(&codigo, &nombre)
                };
                match tarea {
                    Ok(tarea) => {
                        // Una cuenta nueva: la copia de antes ya no tiene con quién decidirse.
                        let _ = fs::remove_file(app.marca_restaurada());
                        let _ = fs::remove_file(junto_a(&app.rutas.base, ULTIMA));
                        app.lanzar(
                            tarea,
                            if crear {
                                Motivo::Crear
                            } else {
                                Motivo::Recuperar
                            },
                        );
                        Tras::Cerrar
                    }
                    Err(nucleo::Error::DatoInvalido("código")) => {
                        f.error(
                            "codigo",
                            if crear {
                                "Ese no es un código de activación. Cópialo completo"
                            } else {
                                "Ese no es el código de una hoja. Cópialo completo"
                            },
                        );
                        Tras::Quedar
                    }
                    Err(e) => {
                        app.informar(&e);
                        Tras::Quedar
                    }
                }
            })
            .texto(texto),
        );
    }

    fn abrir_hoja(self: &Rc<Self>) {
        let Ok(Some(_)) = self.celular.motor().hoja_de_recuperacion() else {
            return;
        };
        let form = self.formulario(Vec::new());
        self.abrir(
            Dialogo::new(
                "Guarda tu hoja de recuperación",
                form,
                "Guardar la hoja",
                |app, _| {
                    app.guardar_hoja();
                    Tras::Quedar
                },
            )
            .volver("Después")
            .texto("Es la forma de recuperar tus datos si pierdes tus equipos. Quien tenga esta hoja puede ver tus datos. Guárdala como guardas tus documentos."),
        );
    }

    fn guardar_hoja(self: &Rc<Self>) {
        let Ok(Some(codigo)) = self.celular.motor().hoja_de_recuperacion() else {
            return;
        };
        let Some(destino) = self.archivos.guardar(
            "Guardar la hoja de recuperación",
            "Hoja de recuperación de Taller.pdf",
            "pdf",
        ) else {
            return;
        };
        let hoy = self.hoy();
        let fecha = textos::dia_largo(hoy, hoy.succ_opt().unwrap_or(hoy)).to_lowercase();
        let escrita = hoja::pdf(&codigo, &fecha).map(|pdf| fs::write(&destino, pdf));
        if !matches!(escrita, Some(Ok(()))) {
            self.avisar("No se pudo guardar ahí. Prueba en otra carpeta", None);
            return;
        }
        let form = self.formulario(vec![vec![
            Campo::boton("abrir", "Abrir la hoja").con_borde(),
        ]]);
        self.abrir(
            Dialogo::new(
                "¿Ya guardaste la hoja?",
                form,
                "Ya la imprimí o la guardé en otro lugar",
                |app, _| {
                    // Antes del `match`: redibujar vuelve a tomar el motor.
                    let guardada = app.celular.motor().hoja_guardada();
                    match guardada {
                        Ok(()) => app.refrescar(),
                        Err(e) => app.informar(&e),
                    }
                    Tras::Cerrar
                },
            )
            .volver("Todavía no")
            .al_accionar(move |app, _, _| app.archivos.mostrar(&destino))
            .texto("Ábrela e imprímela, o guarda el archivo fuera de este computador: si el computador se pierde, la hoja no debe perderse con él."),
        );
    }

    // ---------- Conectar un celular ----------

    fn mostrar_codigo(self: &Rc<Self>, codigo: &Codigo) {
        // En pantalla no hay manchas ni dobleces: con menos corrección el dibujo es más chico
        // y el diálogo cabe entero en la ventana mínima.
        let Some(qr) = hoja::qr_de_pantalla(&codigo.escribir()) else {
            return;
        };
        let form = self.formulario(vec![
            vec![Campo::imagen("qr", hoja::imagen(&qr, LADO_QR))],
            vec![Campo::nota(
                "",
                "1. Abre Taller en el celular y elige conectarlo con el computador.\n2. Apunta la cámara a este dibujo.",
            )],
            vec![Campo::nota("vence", "Vence en 10:00")],
        ]);
        let dialogo = Dialogo::new("Conectar un celular", form, "", |_, _| Tras::Cerrar)
            .volver("Cerrar")
            .al_accionar(|app, _, id| {
                if id == "otro" {
                    app.lanzar(Tarea::invitar(), Motivo::Invitar);
                }
            });
        self.abrir(dialogo);
        let Some(dialogo) = self.dialogo_actual() else {
            return;
        };
        *self.celular.invitacion.borrow_mut() = Some(Invitacion {
            dialogo,
            vence: Instant::now() + VIGENCIA,
            conocidos: self.celular.conocidos.borrow().clone(),
            segundos: 0,
        });
        let yo = Rc::downgrade(self);
        self.celular
            .reloj_codigo
            .start(TimerMode::Repeated, Duration::from_secs(1), move || {
                con(&yo, |app| app.latir_codigo(false))
            });
    }

    /// Como si hubiera pasado ese tiempo, para las pruebas.
    #[doc(hidden)]
    pub fn vencer_codigo(self: &Rc<Self>, pasado: Duration) {
        if let Some(i) = self.celular.invitacion.borrow_mut().as_mut() {
            i.vence = i.vence.checked_sub(pasado).unwrap_or_else(Instant::now);
        }
        self.latir_codigo(true);
    }

    /// Cada segundo con el código a la vista: la cuenta regresiva y, cada cinco, ver si ya
    /// apareció el celular.
    fn latir_codigo(self: &Rc<Self>, preguntar_ya: bool) {
        let visible = self.dialogo_actual();
        let (dialogo, resta, preguntar) = {
            let mut invitacion = self.celular.invitacion.borrow_mut();
            let Some(i) = invitacion.as_mut() else {
                self.celular.reloj_codigo.stop();
                return;
            };
            if !visible.is_some_and(|d| Rc::ptr_eq(&d, &i.dialogo)) {
                invitacion.take();
                self.celular.reloj_codigo.stop();
                return;
            }
            i.segundos += 1;
            let resta = i.vence.saturating_duration_since(Instant::now());
            (
                i.dialogo.clone(),
                resta,
                preguntar_ya || i.segundos.is_multiple_of(5),
            )
        };
        let form = &dialogo.form;
        if resta.is_zero() {
            if form.existe("otro") {
                return;
            }
            form.quitar_campo("qr");
            form.rotular("vence", "El código venció");
            form.insertar(
                usize::MAX,
                vec![Campo::boton("otro", "Crear otro código").con_borde()],
            );
            return;
        }
        let segundos = resta.as_secs() + u64::from(resta.subsec_nanos() > 0);
        form.rotular(
            "vence",
            &format!("Vence en {}:{:02}", segundos / 60, segundos % 60),
        );
        if preguntar && !self.red_ocupada() {
            self.lanzar(Tarea::listar_equipos(), Motivo::Esperando);
        }
    }

    fn quitar_equipo(self: &Rc<Self>, id: &str) {
        let Some(nombre) = self
            .celular
            .equipos
            .borrow()
            .iter()
            .find(|e| e.id == id)
            .map(|e| e.nombre.clone().unwrap_or_else(|| "este equipo".into()))
        else {
            return;
        };
        let id = id.to_owned();
        self.preguntar(
            &format!("¿Quitar {nombre}?"),
            "Ese equipo deja de sincronizar. Lo que tiene anotado no se borra.",
            "Quitar",
            true,
            move |app| app.lanzar(Tarea::revocar(id.clone()), Motivo::Revocar),
        );
    }

    fn confirmar_dejar(self: &Rc<Self>) {
        let sin_hoja = self.estado_celular().is_some_and(|e| e.hoja_sin_guardar);
        let mut texto = String::from(
            "Tus datos quedan en este computador. Para volver a sincronizarlo vas a necesitar tu hoja de recuperación.",
        );
        if sin_hoja {
            texto.push_str(" Todavía no la guardas: hazlo antes.");
        }
        self.preguntar(
            "¿Dejar de sincronizar?",
            &texto,
            "Dejar de sincronizar",
            true,
            |app| app.lanzar(Tarea::dejar(), Motivo::Dejar),
        );
    }

    // ---------- Con qué datos quedarse ----------

    fn elegir_datos(self: &Rc<Self>) {
        self.celular.preguntado.set(true);
        let form = self.formulario(vec![
            vec![Campo::segmentos(
                "datos",
                "Me quedo con",
                &[
                    "Los de los otros equipos (recomendado)",
                    "Los de este computador",
                ],
                0,
            )],
            vec![Campo::nota(
                "",
                "Los de los otros equipos: aquí verás lo de ellos. Lo de este computador queda en la copia.",
            )],
            vec![Campo::nota(
                "",
                "Los de este computador: reemplazan lo anotado en todos los equipos.",
            )],
        ]);
        self.abrir(
            Dialogo::new("Elige con qué datos quedarte", form, "Continuar", |app, f| {
                if f.segmento("datos") == 0 {
                    app.lanzar(Tarea::usar_los_del_taller(), Motivo::Elegir);
                } else {
                    app.confirmar_reemplazo();
                }
                Tras::Cerrar
            })
            .volver("Decidir después")
            .texto("Este computador y los otros equipos tienen datos distintos. Antes de cambiar nada se guarda una copia de lo que hay aquí."),
        );
    }

    fn confirmar_reemplazo(self: &Rc<Self>) {
        let mut texto = String::from(
            "Lo anotado en los otros equipos se cambia por lo de este computador. Cada uno guarda antes una copia.",
        );
        if let Some(e) = self.estado_celular()
            && e.con_hora_futura > 0
        {
            texto.push_str(
                " Algunas anotaciones tienen la fecha adelantada y no se van a enviar: puedes repararlas antes en Ajustes.",
            );
        }
        self.preguntar(
            "¿Cambiar los datos de todos los equipos?",
            &texto,
            "Cambiar en todos",
            true,
            |app| app.lanzar(Tarea::reemplazar_los_de_todos(), Motivo::Reemplazar),
        );
    }

    fn confirmar_reparar(self: &Rc<Self>) {
        self.preguntar(
            "¿Reparar la fecha de esas anotaciones?",
            "Se guarda antes una copia. Las anotaciones quedan con la fecha de ahora, en el mismo orden, y se pueden enviar.",
            "Reparar",
            false,
            |app| {
                let r = app
                    .taller
                    .borrow_mut()
                    .as_mut()
                    .map(|t| app.celular.motor().reparar_hora(t));
                match r {
                    Some(Ok(_)) => {
                        app.refrescar();
                        app.avisar("Listo. Ya se pueden enviar", None);
                        app.celular_cambio();
                    }
                    Some(Err(e)) => app.informar(&e),
                    None => {}
                }
            },
        );
    }

    // ---------- Copias ----------

    /// Si sincroniza, recuperar una copia tiene dos sentidos y hay que preguntar.
    pub(super) fn sincroniza_con_otros(self: &Rc<Self>) -> bool {
        self.estado_celular()
            .is_some_and(|e| matches!(e.conexion, Conexion::Activa | Conexion::PorDecidir))
    }

    /// Antes de recuperar una copia para llevarla a todos se comprueba que haya internet:
    /// sin él no se importa.
    pub(super) fn comprobar_y(self: &Rc<Self>, seguir: impl FnOnce(&Rc<App>) + 'static) {
        *self.celular.al_comprobar.borrow_mut() = Some(Box::new(seguir));
        self.lanzar(Tarea::comprobar_conexion(), Motivo::AntesDeRestaurar);
    }

    /// Lo que se hace con los otros equipos después de recuperar una copia. `opcion` es 0
    /// para solo reparar este computador y 1 para llevar la copia a todos. La marca queda
    /// hasta que resulte: mientras esté, nada se sincroniza solo.
    pub(super) fn tras_restaurar(self: &Rc<Self>, opcion: usize) {
        if opcion == 0 {
            let por_decidir = self
                .estado_celular()
                .is_some_and(|e| e.conexion == Conexion::PorDecidir);
            let tarea = if por_decidir {
                Tarea::usar_los_del_taller()
            } else {
                // Sigue desde el punto que trae la copia: no hay nada más que decidir.
                let _ = fs::remove_file(self.marca_restaurada());
                Tarea::sincronizar()
            };
            self.lanzar(tarea, Motivo::Elegir);
        } else {
            self.lanzar(Tarea::reemplazar_los_de_todos(), Motivo::Reemplazar);
        }
    }

    fn preguntar_tras_restaurar(self: &Rc<Self>) {
        let form = self.formulario(campos_de_restaurar());
        self.abrir(
            Dialogo::new("Recuperaste una copia", form, "Continuar", |app, f| {
                app.tras_restaurar(f.segmento("equipos"));
                Tras::Cerrar
            })
            .volver("Decidir después")
            .texto("Elige qué pasa con los otros equipos. Mientras no elijas, no se sincroniza."),
        );
    }
}
