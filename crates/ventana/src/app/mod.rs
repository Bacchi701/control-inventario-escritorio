//! Une la ventana con el núcleo. Un archivo por pantalla; aquí, lo que comparten:
//! leer y escribir datos, diálogos, avisos, navegación y trabajos largos.
//!
//! Regla: nunca se mantiene un préstamo de `taller`, `dialogo` o `editor` mientras se
//! llama a otra función de `App`, porque una acción puede abrir otro diálogo.

mod ajustes;
mod celular;
mod clientas;
mod dinero;
mod editor;
mod historial;
pub mod hoja;
mod hoy;
mod inventario;
mod mezcla;
mod pedidos;
pub mod textos;

pub use celular::Enlace;
pub(crate) use celular::RESTAURADA;

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use chrono::{Datelike, Local, NaiveDate};
use nucleo::{Error, Taller, identificadores};
use slint::{
    CloseRequestResponse, ComponentHandle, Global, Model, ModelRc, Timer, TimerMode, VecModel,
};

use crate::form::{Campo, Form};
use crate::interfaz::*;

/// Pantallas, en el orden de la barra lateral.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pantalla {
    Hoy,
    Pedidos,
    Inventario,
    Clientas,
    Dinero,
    Historial,
    Ajustes,
}

impl Pantalla {
    const TODAS: [Pantalla; 7] = [
        Self::Hoy,
        Self::Pedidos,
        Self::Inventario,
        Self::Clientas,
        Self::Dinero,
        Self::Historial,
        Self::Ajustes,
    ];
    fn desde(n: i32) -> Self {
        usize::try_from(n)
            .ok()
            .and_then(|n| Self::TODAS.get(n).copied())
            .unwrap_or(Self::Hoy)
    }
    fn numero(self) -> i32 {
        Self::TODAS
            .iter()
            .position(|p| *p == self)
            .and_then(|n| i32::try_from(n).ok())
            .unwrap_or(0)
    }
}

/// Diálogos de archivos del sistema. En las pruebas se reemplazan.
pub trait Archivos {
    /// Abre un archivo con el programa que Windows tenga para él.
    fn mostrar(&self, ruta: &Path);
    /// Dónde guardar. `None` si ella cancela.
    fn guardar(&self, titulo: &str, nombre: &str, extension: &str) -> Option<PathBuf>;
    fn abrir(&self, titulo: &str, extension: &str) -> Option<PathBuf>;
}

pub struct Rutas {
    pub base: PathBuf,
    pub copias: PathBuf,
}

/// Lo que ocurre con el diálogo después de aceptar.
pub enum Tras {
    Cerrar,
    /// Sigue abierto, por ejemplo porque hay un error en un campo.
    Quedar,
}

type AlAceptar = Box<dyn Fn(&Rc<App>, &Form) -> Tras>;
type AlCambiar = Box<dyn Fn(&Rc<App>, &Form, &str)>;

/// Un diálogo por abrir. `cambio` y `accion` reciben el `id` del campo o del botón.
pub struct Dialogo {
    pub titulo: String,
    pub texto: String,
    pub form: Form,
    pub aceptar: String,
    pub volver: String,
    pub peligro: bool,
    pub al_aceptar: AlAceptar,
    pub al_cambiar: Option<AlCambiar>,
    pub al_accionar: Option<AlCambiar>,
}

impl Dialogo {
    pub fn new(
        titulo: &str,
        form: Form,
        aceptar: &str,
        al_aceptar: impl Fn(&Rc<App>, &Form) -> Tras + 'static,
    ) -> Self {
        Self {
            titulo: titulo.into(),
            texto: String::new(),
            form,
            aceptar: aceptar.into(),
            volver: "Cancelar".into(),
            peligro: false,
            al_aceptar: Box::new(al_aceptar),
            al_cambiar: None,
            al_accionar: None,
        }
    }
    pub fn texto(mut self, t: impl Into<String>) -> Self {
        self.texto = t.into();
        self
    }
    /// Texto del botón que no hace nada, cuando «Cancelar» se podría confundir.
    pub fn volver(mut self, t: &str) -> Self {
        self.volver = t.into();
        self
    }
    pub fn peligro(mut self) -> Self {
        self.peligro = true;
        self
    }
    pub fn al_cambiar(mut self, f: impl Fn(&Rc<App>, &Form, &str) + 'static) -> Self {
        self.al_cambiar = Some(Box::new(f));
        self
    }
    pub fn al_accionar(mut self, f: impl Fn(&Rc<App>, &Form, &str) + 'static) -> Self {
        self.al_accionar = Some(Box::new(f));
        self
    }
}

pub struct App {
    ventana: slint::Weak<Principal>,
    /// Vacío solo mientras se reemplaza la base al recuperar una copia.
    taller: RefCell<Option<Taller>>,
    rutas: Rutas,
    archivos: Box<dyn Archivos>,
    dialogo: RefCell<Option<Rc<Dialogo>>>,
    editor: RefCell<Option<Rc<editor::Editor>>>,
    /// `grupo_id` que deshace el botón del aviso.
    ultimo: RefCell<Option<String>>,
    reloj_aviso: Timer,
    reloj_trabajo: Timer,
    /// Vigila el cambio de día con la app abierta.
    reloj_dia: Timer,
    dia_visto: Cell<NaiveDate>,
    /// Primer día del mes que muestra Dinero.
    mes: Cell<NaiveDate>,
    /// Cuántos sucesos muestra Historial.
    sucesos: Cell<usize>,
    /// La ficha abierta en cada pantalla se recuerda por `id`: la lista puede cambiar.
    pedido: RefCell<Option<String>>,
    articulo: RefCell<Option<String>>,
    clienta: RefCell<Option<String>>,
    /// Se está redibujando por algo que llegó, no por algo que ella hizo.
    de_fondo: Cell<bool>,
    celular: celular::Celular,
}

/// Reemplaza el contenido de un modelo de la ventana.
pub(crate) fn modelo<T: Clone + 'static>(datos: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(datos))
}
/// Lista para dibujar. Cada fila tiene un alto fijo: un salto de línea que llegó del celular
/// o de un texto pegado la rompería.
pub(crate) fn modelo_filas(mut filas: Vec<FilaLista>) -> ModelRc<FilaLista> {
    for f in &mut filas {
        for t in [&mut f.titulo, &mut f.apoyo] {
            if t.contains(char::is_control) {
                *t = t.split_whitespace().collect::<Vec<_>>().join(" ").into();
            }
        }
    }
    modelo(filas)
}
/// Identificador de la fila `i` de una lista.
pub(crate) fn id_de(lista: &ModelRc<FilaLista>, i: i32) -> Option<String> {
    Some(lista.row_data(usize::try_from(i).ok()?)?.id.to_string())
}
/// Posición de un identificador en la lista, o -1.
pub(crate) fn posicion(lista: &[FilaLista], id: Option<&str>) -> i32 {
    id.and_then(|id| lista.iter().position(|f| f.id == id))
        .and_then(|i| i32::try_from(i).ok())
        .unwrap_or(-1)
}
pub(crate) fn clave() -> String {
    identificadores::nuevo()
}

impl App {
    /// Conecta la ventana y muestra la primera pantalla.
    /// Quien llama conserva el `Rc`: las conexiones solo guardan referencias débiles.
    pub fn conectar(
        ventana: &Principal,
        taller: Taller,
        rutas: Rutas,
        archivos: Box<dyn Archivos>,
        enlace: Enlace,
    ) -> Rc<App> {
        let hoy = Local::now().date_naive();
        let celular = celular::Celular::new(enlace, &rutas);
        let app = Rc::new(App {
            ventana: ventana.as_weak(),
            taller: RefCell::new(Some(taller)),
            rutas,
            archivos,
            dialogo: RefCell::default(),
            editor: RefCell::default(),
            ultimo: RefCell::default(),
            reloj_aviso: Timer::default(),
            reloj_trabajo: Timer::default(),
            reloj_dia: Timer::default(),
            dia_visto: Cell::new(hoy),
            mes: Cell::new(primero_del_mes(hoy)),
            sucesos: Cell::new(historial::PAGINA),
            pedido: RefCell::default(),
            articulo: RefCell::default(),
            clienta: RefCell::default(),
            de_fondo: Cell::new(false),
            celular,
        });
        app.conectar_comun(ventana);
        app.conectar_celular(ventana);
        app.conectar_hoy(ventana);
        app.conectar_pedidos(ventana);
        app.conectar_inventario(ventana);
        app.conectar_clientas(ventana);
        app.conectar_dinero(ventana);
        app.conectar_historial(ventana);
        app.conectar_ajustes(ventana);
        app.conectar_cierre(ventana);
        let yo = Rc::downgrade(&app);
        app.reloj_dia
            .start(TimerMode::Repeated, Duration::from_secs(60), move || {
                con(&yo, |app| app.revisar_dia(app.hoy()));
            });
        app.refrescar();
        // Lo que un cierre a mitad de exportar o importar dejó sin cifrar.
        nucleo::respaldo::limpiar_temporales(&app.rutas.base);
        app.celular_al_abrir();
        app
    }

    fn conectar_comun(self: &Rc<Self>, v: &Principal) {
        v.on_ir(self.al(|app, n| app.ir(Pantalla::desde(n))));
        let yo = Rc::downgrade(self);
        v.on_crear(move || con(&yo, App::crear));
        let yo = Rc::downgrade(self);
        v.on_deshacer_ultimo(move || con(&yo, App::deshacer_ultimo));
        let yo = Rc::downgrade(self);
        v.on_cerrar_aviso(move || con(&yo, |app| app.quitar_aviso()));

        let f = v.global::<Formularios>();
        let yo = Rc::downgrade(self);
        f.on_cambiado(move |fila, columna| con(&yo, |app| app.al_escribir(fila, columna)));
        let yo = Rc::downgrade(self);
        f.on_entro(move |fila, columna| {
            con(&yo, |app| app.con_form(|f| f.al_entrar(fila, columna)))
        });
        let yo = Rc::downgrade(self);
        f.on_salio(move |fila, columna| {
            con(&yo, |app| app.con_form(|f| f.al_salir(fila, columna)))
        });
        let yo = Rc::downgrade(self);
        f.on_opcion(move |fila, columna, i| con(&yo, |app| app.al_elegir(fila, columna, i)));
        f.on_accion(self.al(|app, id: slint::SharedString| app.al_accionar(&id)));
        let yo = Rc::downgrade(self);
        f.on_aceptar(move || con(&yo, App::aceptar));
        let yo = Rc::downgrade(self);
        f.on_cerrar(move || con(&yo, App::cerrar));
    }

    fn conectar_cierre(self: &Rc<Self>, v: &Principal) {
        let yo = Rc::downgrade(self);
        v.window().on_close_requested(move || {
            yo.upgrade()
                .map_or(CloseRequestResponse::HideWindow, |app| app.al_cerrar())
        });
    }

    /// La X o Alt+F4: no se cierra a mitad de un trabajo, y un pedido a medio escribir
    /// se pregunta antes de perderlo.
    fn al_cerrar(self: &Rc<Self>) -> CloseRequestResponse {
        // A la red no se la espera: lo que quede a medias se retoma al abrir.
        if self.ventana.upgrade().is_some_and(|v| v.get_ocupado()) && !self.celular_bloquea() {
            return CloseRequestResponse::KeepWindowShown;
        }
        if !self.editor_con_cambios() {
            return CloseRequestResponse::HideWindow;
        }
        if self.dialogo_actual().is_some() {
            self.cerrar_dialogo();
        }
        self.ir(Pantalla::Pedidos);
        self.preguntar(
            "¿Cerrar sin guardar este pedido?",
            "Lo que escribiste en este pedido se perderá.",
            "Cerrar sin guardar",
            true,
            |app| {
                app.editor.borrow_mut().take();
                app.ver(|v| {
                    global::<crate::interfaz::Pedidos>(v).set_editando(false);
                    // Si no se puede ocultar, la ventana sigue ahí y puede cerrarla otra vez.
                    let _ = v.hide();
                });
            },
        );
        CloseRequestResponse::KeepWindowShown
    }

    /// Envuelve una función de un argumento para dársela a un callback de la ventana.
    pub(crate) fn al<A>(
        self: &Rc<Self>,
        f: impl Fn(&Rc<App>, A) + 'static,
    ) -> impl Fn(A) + 'static {
        let yo = Rc::downgrade(self);
        move |a| con(&yo, |app| f(app, a))
    }

    // ---------- Ventana ----------

    /// Ejecuta `f` si la ventana sigue viva.
    pub(crate) fn ver(&self, f: impl FnOnce(&Principal)) {
        if let Some(v) = self.ventana.upgrade() {
            f(&v);
        }
    }
    pub(crate) fn hoy(&self) -> NaiveDate {
        Local::now().date_naive()
    }
    pub(crate) fn pantalla(&self) -> Pantalla {
        self.ventana
            .upgrade()
            .map_or(Pantalla::Hoy, |v| Pantalla::desde(v.get_pantalla()))
    }
    pub(crate) fn ir(self: &Rc<Self>, p: Pantalla) {
        if self.dialogo.borrow().is_some() {
            return;
        }
        // Un pedido a medio escribir se conserva: al volver a Pedidos sigue ahí.
        self.ver(|v| v.set_pantalla(p.numero()));
        self.refrescar();
        if p == Pantalla::Ajustes {
            self.celular_al_ver_ajustes();
        }
    }
    /// Vuelve a leer lo que se ve porque llegaron cambios: sin tocar un pedido o un
    /// diálogo abierto y sin quitarle el foco a lo que ella usa.
    pub(crate) fn refrescar_de_fondo(self: &Rc<Self>) {
        self.de_fondo.set(true);
        self.refrescar();
        self.de_fondo.set(false);
        self.ver(|v| v.invoke_recuperar_fila());
    }
    /// Vuelve a leer lo que se ve. Se llama después de cada escritura.
    pub(crate) fn refrescar(self: &Rc<Self>) {
        match self.pantalla() {
            Pantalla::Hoy => self.refrescar_hoy(),
            Pantalla::Pedidos => self.refrescar_pedidos(),
            Pantalla::Inventario => self.refrescar_inventario(),
            Pantalla::Clientas => self.refrescar_clientas(),
            Pantalla::Dinero => self.refrescar_dinero(),
            Pantalla::Historial => self.refrescar_historial(),
            Pantalla::Ajustes => self.refrescar_ajustes(),
        }
    }
    /// Ctrl+N: lo que se crea en la pantalla actual.
    fn crear(self: &Rc<Self>) {
        match self.pantalla() {
            Pantalla::Inventario => self.nuevo_articulo(),
            Pantalla::Clientas => self.editar_clienta(None),
            Pantalla::Dinero => self.registrar_gasto(),
            _ => self.nuevo_pedido(None, None),
        }
    }

    // ---------- Datos ----------

    /// Lee del núcleo. Si falla, lo dice y devuelve `None`.
    pub(crate) fn leer<T>(
        self: &Rc<Self>,
        f: impl FnOnce(&Taller) -> nucleo::Result<T>,
    ) -> Option<T> {
        let r = self.taller.borrow().as_ref().map(f)?;
        r.map_err(|e| self.avisar(textos::error_al_leer(&e), None))
            .ok()
    }
    /// Escribe, refresca lo visible y muestra un aviso. `deshacer` es el `grupo_id` que
    /// anula lo escrito; sin él, el aviso no ofrece Deshacer.
    /// Devuelve si se guardó.
    pub(crate) fn escribir(
        self: &Rc<Self>,
        aviso: &str,
        deshacer: Option<&str>,
        f: impl FnOnce(&mut Taller) -> nucleo::Result<()>,
    ) -> bool {
        match self.intentar(aviso, deshacer, f) {
            Ok(()) => true,
            Err(e) => {
                self.informar(&e);
                false
            }
        }
    }
    /// Como `escribir`, para quien quiera ofrecer una salida según el error.
    pub(crate) fn intentar(
        self: &Rc<Self>,
        aviso: &str,
        deshacer: Option<&str>,
        f: impl FnOnce(&mut Taller) -> nucleo::Result<()>,
    ) -> nucleo::Result<()> {
        self.taller
            .borrow_mut()
            .as_mut()
            .map_or(Err(Error::BaseEnUso), f)?;
        self.refrescar();
        self.avisar(aviso, deshacer);
        self.ver(|v| v.invoke_proteger());
        self.celular_cambio();
        Ok(())
    }
    /// Explica un error sin perder lo que ella escribió: si hay un diálogo, sigue abierto
    /// y el mensaje sale como aviso.
    pub(crate) fn informar(self: &Rc<Self>, e: &Error) {
        self.avisar(textos::error(e), None);
    }

    // ---------- Avisos ----------

    pub(crate) fn avisar(self: &Rc<Self>, texto: &str, deshacer: Option<&str>) {
        *self.ultimo.borrow_mut() = deshacer.map(Into::into);
        self.ver(|v| {
            v.set_aviso(texto.into());
            v.set_aviso_deshacer(deshacer.is_some());
        });
        let yo = Rc::downgrade(self);
        // Con Deshacer dura más: hay que leerlo y decidir.
        let dura = Duration::from_secs(if deshacer.is_some() { 12 } else { 7 });
        self.reloj_aviso
            .start(TimerMode::SingleShot, dura, move || {
                con(&yo, |app| app.quitar_aviso())
            });
    }
    fn quitar_aviso(&self) {
        self.reloj_aviso.stop();
        self.ultimo.borrow_mut().take();
        self.ver(|v| v.set_aviso("".into()));
    }
    fn deshacer_ultimo(self: &Rc<Self>) {
        let grupo = self.ultimo.borrow_mut().take();
        if let Some(grupo) = grupo {
            self.escribir("Deshecho", None, |t| t.deshacer(&grupo));
        }
    }

    // ---------- Diálogos ----------

    pub(crate) fn abrir(self: &Rc<Self>, d: Dialogo) {
        self.ver(|v| {
            v.set_d_titulo(d.titulo.as_str().into());
            v.set_d_texto(d.texto.as_str().into());
            v.set_d_filas(d.form.modelo());
            v.set_d_aceptar(d.aceptar.as_str().into());
            v.set_d_cancelar(d.volver.as_str().into());
            v.set_d_peligro(d.peligro);
            v.set_d_compacto(d.form.tiene_imagen());
            v.global::<Capas>().set_actual(1);
        });
        *self.dialogo.borrow_mut() = Some(Rc::new(d));
        self.ver(|v| v.set_dialogo(true));
    }
    /// Pregunta de sí o no.
    pub(crate) fn preguntar(
        self: &Rc<Self>,
        titulo: &str,
        texto: &str,
        aceptar: &str,
        peligro: bool,
        si: impl Fn(&Rc<App>) + 'static,
    ) {
        let form = Form::new(self.hoy(), Vec::new());
        let mut d = Dialogo::new(titulo, form, aceptar, move |app, _| {
            si(app);
            Tras::Cerrar
        })
        .texto(texto);
        d.peligro = peligro;
        if peligro {
            d.volver = "No, volver".into();
        }
        self.abrir(d);
    }
    pub(crate) fn formulario(&self, filas: Vec<Vec<Campo>>) -> Form {
        Form::new(self.hoy(), filas)
    }
    fn dialogo_actual(&self) -> Option<Rc<Dialogo>> {
        self.dialogo.borrow().clone()
    }
    fn cerrar_dialogo(&self) {
        self.dialogo.borrow_mut().take();
        self.ver(|v| {
            v.set_dialogo(false);
            v.global::<Capas>().set_actual(0);
            v.invoke_proteger();
        });
    }

    /// El formulario que está encima: el del diálogo o el del editor.
    fn con_form(&self, f: impl Fn(&Form)) {
        if let Some(d) = self.dialogo_actual() {
            f(&d.form);
        } else if let Some(e) = self.editor_actual() {
            f(&e.form);
        }
    }

    // Los callbacks de `Formularios` son de quien esté encima: el diálogo o el editor.
    fn al_escribir(self: &Rc<Self>, fila: i32, columna: i32) {
        if let Some(d) = self.dialogo_actual() {
            if let (Some(id), Some(f)) = (d.form.al_escribir(fila, columna), &d.al_cambiar) {
                f(self, &d.form, &id);
            }
        } else if let Some(e) = self.editor_actual()
            && let Some(id) = e.form.al_escribir(fila, columna)
        {
            self.editor_cambiado(&e, &id);
        }
    }
    fn al_elegir(self: &Rc<Self>, fila: i32, columna: i32, opcion: i32) {
        if let Some(d) = self.dialogo_actual() {
            if let (Some((id, _)), Some(f)) =
                (d.form.al_elegir(fila, columna, opcion), &d.al_cambiar)
            {
                f(self, &d.form, &id);
            }
        } else if let Some(e) = self.editor_actual()
            && let Some((id, _)) = e.form.al_elegir(fila, columna, opcion)
        {
            self.editor_cambiado(&e, &id);
        }
    }
    fn al_accionar(self: &Rc<Self>, id: &str) {
        let filas = |app: &App| {
            app.dialogo_actual()
                .map(|d| d.form.modelo())
                .or_else(|| app.editor_actual().map(|e| e.form.modelo()))
                .map_or(0, |m| m.row_count())
        };
        let antes = filas(self);
        if let Some(d) = self.dialogo_actual() {
            if let Some(f) = &d.al_accionar {
                f(self, &d.form, id);
            }
        } else if let Some(e) = self.editor_actual() {
            self.editor_accion(&e, id);
        }
        // La fila quitada pudo tener el cursor: sin esto el teclado quedaría sin dueño.
        if filas(self) < antes {
            self.ver(|v| {
                v.invoke_recuperar_foco();
                // El segundo clic de un doble clic quitaría también la fila que subió.
                v.invoke_proteger();
            });
        }
    }
    fn aceptar(self: &Rc<Self>) {
        if let Some(d) = self.dialogo_actual() {
            if !d.form.validar() {
                return;
            }
            let tras = (d.al_aceptar)(self, &d.form);
            // La acción pudo abrir otro diálogo: ese no se cierra.
            let sigue = self.dialogo_actual().is_some_and(|a| Rc::ptr_eq(&a, &d));
            if sigue && matches!(tras, Tras::Cerrar) {
                self.cerrar_dialogo();
            }
        } else if let Some(e) = self.editor_actual() {
            self.guardar_editor(&e);
        }
    }
    fn cerrar(self: &Rc<Self>) {
        if self.dialogo_actual().is_some() {
            self.cerrar_dialogo();
        } else if self.editor_actual().is_some() {
            self.salir_editor();
        }
    }

    // ---------- Trabajos largos ----------

    /// Hay un trabajo con archivos en otro hilo.
    pub(crate) fn trabajando(&self) -> bool {
        self.reloj_trabajo.running()
    }

    /// Hace `trabajo` en otro hilo con la ventana ocupada y entrega el resultado aquí.
    pub(crate) fn en_segundo_plano<T: Any + Send + 'static>(
        self: &Rc<Self>,
        trabajo: impl FnOnce() -> T + Send + 'static,
        al_terminar: impl FnOnce(&Rc<App>, Option<T>) + 'static,
    ) {
        let (envia, recibe) = channel();
        std::thread::spawn(move || {
            // Si nadie espera el resultado, la app se está cerrando.
            let _ = envia.send(trabajo());
        });
        self.ver(|v| v.set_ocupado(true));
        self.esperar(recibe, al_terminar);
    }
    fn esperar<T: 'static>(
        self: &Rc<Self>,
        recibe: Receiver<T>,
        al_terminar: impl FnOnce(&Rc<App>, Option<T>) + 'static,
    ) {
        let yo = Rc::downgrade(self);
        let mut al_terminar = Some(al_terminar);
        // El reloj solo existe mientras hay trabajo: en reposo la app no despierta.
        self.reloj_trabajo
            .start(TimerMode::Repeated, Duration::from_millis(50), move || {
                let r = match recibe.try_recv() {
                    Err(TryRecvError::Empty) => return,
                    // El hilo murió sin responder.
                    Err(TryRecvError::Disconnected) => None,
                    Ok(r) => Some(r),
                };
                con(&yo, |app| {
                    app.reloj_trabajo.stop();
                    app.ver(|v| v.set_ocupado(false));
                    if let Some(f) = al_terminar.take() {
                        f(app, r);
                    }
                });
            });
    }

    /// Copia diaria. Se llama una vez al abrir; falla en silencio solo hacia el registro
    /// de Ajustes, que muestra la fecha de la última copia buena.
    pub fn copia_diaria(self: &Rc<Self>) {
        self.copiar(self.hoy());
    }
    fn copiar(self: &Rc<Self>, hoy: NaiveDate) {
        let r = self
            .taller
            .borrow()
            .as_ref()
            .map(|t| t.respaldo_diario(&self.rutas.copias, hoy));
        if let Some(Err(_)) = r {
            self.avisar("No se pudo hacer la copia de seguridad de hoy", None);
        }
    }
    pub(crate) fn ruta_base(&self) -> &Path {
        &self.rutas.base
    }

    /// Lo que cambia al pasar la medianoche con la app abierta: la copia diaria, el mes de
    /// Dinero y lo que se ve. Con un diálogo o un trabajo en curso espera al minuto siguiente.
    pub fn revisar_dia(self: &Rc<Self>, hoy: NaiveDate) {
        let antes = self.dia_visto.get();
        let ocupado = self.ventana.upgrade().is_some_and(|v| v.get_ocupado());
        if hoy == antes || ocupado || self.dialogo.borrow().is_some() {
            return;
        }
        self.dia_visto.set(hoy);
        // Si estaba mirando otro mes, se queda ahí.
        if self.mes.get() == primero_del_mes(antes) {
            self.mes.set(primero_del_mes(hoy));
        }
        self.copiar(hoy);
        self.refrescar();
    }
}

fn primero_del_mes(f: NaiveDate) -> NaiveDate {
    f.with_day(1).unwrap_or(f)
}

/// Ejecuta `f` si la app sigue viva.
fn con(yo: &Weak<App>, f: impl FnOnce(&Rc<App>)) {
    if let Some(app) = yo.upgrade() {
        f(&app);
    }
}

/// Acceso corto a un global de la ventana.
pub(crate) fn global<'a, G: Global<'a, Principal>>(v: &'a Principal) -> G {
    v.global::<G>()
}
