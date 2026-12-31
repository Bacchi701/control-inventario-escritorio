//! Banco común: la app real sobre una base temporal, sin ventana en pantalla.
#![allow(clippy::unwrap_used, clippy::expect_used, dead_code)]

// El servidor falso, el llavero en memoria y el equipo sin ventana son los del núcleo.
#[path = "../../../nucleo/tests/comun/equipo.rs"]
pub mod equipo;
pub mod red;
#[path = "../../../nucleo/tests/comun/servidor.rs"]
pub mod servidor;

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use slint::{ComponentHandle, Model, ModelRc, PhysicalSize, PlatformError};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use ventana::app::{App, Archivos, Enlace, Rutas};
use ventana::interfaz::*;

use self::equipo::Llaves;
use self::red::RedFalsa;

thread_local! {
    static ULTIMA: RefCell<Option<Rc<MinimalSoftwareWindow>>> = const { RefCell::new(None) };
}

/// Cada app tiene su propia ventana, para poder tener dos a la vez.
struct SinVentana(Instant);
impl Platform for SinVentana {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        let w = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        ULTIMA.with(|u| *u.borrow_mut() = Some(w.clone()));
        Ok(w)
    }
    fn duration_since_start(&self) -> Duration {
        self.0.elapsed()
    }
}

/// Responde siempre con la última ruta que puso la prueba.
struct Falsos(Rc<RefCell<Option<PathBuf>>>, Rc<RefCell<Vec<PathBuf>>>);
impl Archivos for Falsos {
    fn mostrar(&self, ruta: &Path) {
        self.1.borrow_mut().push(ruta.to_path_buf());
    }
    fn guardar(&self, _: &str, _: &str, _: &str) -> Option<PathBuf> {
        self.0.borrow().clone()
    }
    fn abrir(&self, _: &str, _: &str) -> Option<PathBuf> {
        self.0.borrow().clone()
    }
}

pub struct Prueba {
    pub v: Principal,
    pub app: Rc<App>,
    pub archivo: Rc<RefCell<Option<PathBuf>>>,
    pub w: Rc<MinimalSoftwareWindow>,
    pub dir: Rc<tempfile::TempDir>,
    /// Los archivos que la app pidió abrir con el sistema.
    pub mostrados: Rc<RefCell<Vec<PathBuf>>>,
    pub red: Arc<RedFalsa>,
    pub llaves: Llaves,
    /// Si la ventana está en primer plano.
    pub activa: Rc<Cell<bool>>,
}

impl Prueba {
    pub fn filas(&self) -> ModelRc<FilaForm> {
        if self.v.get_dialogo() {
            self.v.get_d_filas()
        } else {
            self.v.global::<Pedidos>().get_form()
        }
    }
    /// Campo cuyo id empieza con `prefijo`; `n` elige entre varios.
    pub fn campo(&self, prefijo: &str, n: usize) -> (i32, i32, CampoForm) {
        let mut vistos = 0;
        for (f, fila) in self.filas().iter().enumerate() {
            for (k, c) in fila.campos.iter().enumerate() {
                if c.id == prefijo || c.id.starts_with(&format!("{prefijo}-")) {
                    if vistos == n {
                        return (f as i32, k as i32, c);
                    }
                    vistos += 1;
                }
            }
        }
        panic!("no está el campo {prefijo} número {n}");
    }
    pub fn poner(&self, f: i32, k: i32, cambio: impl FnOnce(&mut CampoForm)) {
        let campos = self.filas().row_data(f as usize).unwrap().campos;
        let mut c = campos.row_data(k as usize).unwrap();
        cambio(&mut c);
        campos.set_row_data(k as usize, c);
        self.v.global::<Formularios>().invoke_cambiado(f, k);
    }
    pub fn escribir(&self, id: &str, n: usize, texto: &str) {
        let (f, k, _) = self.campo(id, n);
        self.poner(f, k, |c| c.valor = texto.into());
    }
    pub fn elegir(&self, id: &str, n: usize, texto: &str, opcion: &str) {
        self.escribir(id, n, texto);
        let (f, k, c) = self.campo(id, n);
        let i = c.opciones.iter().position(|o| o.texto == opcion);
        let i = i.unwrap_or_else(|| panic!("{opcion} no aparece al buscar {texto}"));
        self.v.global::<Formularios>().invoke_opcion(f, k, i as i32);
    }
    pub fn tocar(&self, id: &str, n: usize) {
        let (_, _, c) = self.campo(id, n);
        self.v.global::<Formularios>().invoke_accion(c.id);
    }
    pub fn valor(&self, id: &str, n: usize) -> String {
        self.campo(id, n).2.valor.to_string()
    }
    pub fn aceptar(&self) {
        self.v.global::<Formularios>().invoke_aceptar();
    }
    /// Acepta el diálogo y exige que se haya cerrado.
    pub fn aceptar_y_cerrar(&self) {
        assert!(self.v.get_dialogo(), "no había diálogo");
        self.aceptar();
        let errores: Vec<String> = self
            .filas()
            .iter()
            .flat_map(|f| {
                f.campos
                    .iter()
                    .map(|c| format!("{}: {}", c.id, c.error))
                    .collect::<Vec<_>>()
            })
            .collect();
        assert!(
            !self.v.get_dialogo(),
            "sigue abierto «{}»; aviso «{}»; {errores:?}",
            self.v.get_d_titulo(),
            self.v.get_aviso()
        );
    }
    pub fn pedido(&self, accion: &str) {
        self.v.global::<Pedidos>().invoke_accion(accion.into());
    }
    pub fn detalle(&self) -> DetallePedido {
        self.v.global::<Pedidos>().get_detalle()
    }
    pub fn dinero(&self) -> (String, String) {
        self.v.invoke_ir(4);
        let d = self.v.global::<Dinero>();
        (d.get_ganancia().into(), d.get_caja().into())
    }
    pub fn disponible(&self, nombre: &str, tipo: i32) -> String {
        self.v.invoke_ir(2);
        let i = self.v.global::<Inventario>();
        i.set_tipo(tipo);
        i.set_buscar("".into());
        i.invoke_filtrar();
        i.get_lista()
            .iter()
            .find(|f| f.titulo == nombre)
            .map(|f| f.derecha.to_string())
            .expect("artículo en la lista")
    }
    pub fn esperar(&self) {
        let desde = Instant::now();
        while self.v.get_ocupado() {
            assert!(
                desde.elapsed() < Duration::from_secs(60),
                "el trabajo no termina"
            );
            std::thread::sleep(Duration::from_millis(20));
            slint::platform::update_timers_and_animations();
        }
    }
    pub fn foto(&self, nombre: &str) {
        slint::platform::update_timers_and_animations();
        if std::env::var_os("CAPTURAS").is_none() {
            return;
        }
        std::thread::sleep(Duration::from_millis(270));
        slint::platform::update_timers_and_animations();
        let b = self.v.window().take_snapshot().unwrap();
        if std::env::var_os("FOCO").is_some() {
            println!(
                "{nombre}: atajos={} dialogo={}",
                self.v.get_atajos_con_foco(),
                self.v.get_dialogo()
            );
        }
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/capturas");
        std::fs::create_dir_all(&dir).unwrap();
        let f = std::fs::File::create(dir.join(format!("real-{nombre}.png"))).unwrap();
        let mut e = png::Encoder::new(std::io::BufWriter::new(f), b.width(), b.height());
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        e.write_header()
            .unwrap()
            .write_image_data(b.as_bytes())
            .unwrap();
    }
}

pub fn abrir() -> Prueba {
    abrir_con(|_| ())
}

/// `preparar` llena la base antes de abrir la ventana.
pub fn abrir_con(preparar: impl FnOnce(&mut nucleo::Taller)) -> Prueba {
    abrir_en(Arc::default(), preparar)
}

/// Una app que habla con esa red.
pub fn abrir_en(red: Arc<RedFalsa>, preparar: impl FnOnce(&mut nucleo::Taller)) -> Prueba {
    let dir = Rc::new(tempfile::tempdir().unwrap());
    let base = dir.path().join("taller.db");
    let mut taller = nucleo::Taller::abrir(&base).unwrap();
    preparar(&mut taller);
    drop(taller);
    arrancar(dir, red, Llaves::default())
}

/// Como al abrir la app sobre una carpeta que ya tiene datos.
pub fn arrancar(dir: Rc<tempfile::TempDir>, red: Arc<RedFalsa>, llaves: Llaves) -> Prueba {
    // Solo la primera vez en el hilo.
    let _ = slint::platform::set_platform(Box::new(SinVentana(Instant::now())));
    let base = dir.path().join("taller.db");
    let taller = nucleo::Taller::abrir(&base).unwrap();
    let v = Principal::new().unwrap();
    v.global::<Palette>()
        .set_color_scheme(slint::language::ColorScheme::Light);
    v.show().unwrap();
    let w = ULTIMA.with(|u| u.borrow().clone()).unwrap();
    w.set_size(PhysicalSize::new(1180, 760));
    let archivo = Rc::new(RefCell::new(None));
    let mostrados = Rc::new(RefCell::new(Vec::new()));
    let activa = Rc::new(Cell::new(true));
    let rutas = Rutas {
        base,
        copias: dir.path().join("copias"),
    };
    let en_primer_plano = activa.clone();
    let enlace = Enlace {
        transporte: red.clone(),
        llavero: Box::new(llaves.clone()),
        activa: Box::new(move || en_primer_plano.get()),
    };
    let app = App::conectar(
        &v,
        taller,
        rutas,
        Box::new(Falsos(archivo.clone(), mostrados.clone())),
        enlace,
    );
    v.window()
        .dispatch_event(slint::platform::WindowEvent::WindowActiveChanged(true));
    Prueba {
        v,
        app,
        w,
        archivo,
        dir,
        mostrados,
        red,
        llaves,
        activa,
    }
}

impl Prueba {
    /// Elige la opción `i` de un campo de opciones.
    pub fn elegir_segmento(&self, id: &str, i: usize) {
        let (f, k, _) = self.campo(id, 0);
        self.poner(f, k, |c| c.elegido = i as i32);
    }
}
