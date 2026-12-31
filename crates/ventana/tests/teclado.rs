//! Teclado, foco y ratón sin abrir ventanas. Slint guarda la plataforma por hilo: una por prueba.
#![allow(clippy::unwrap_used)]

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Key, Platform, PointerEventButton, WindowAdapter, WindowEvent};
use slint::{
    ComponentHandle, LogicalPosition, Model, ModelRc, PhysicalSize, PlatformError, SharedString,
    VecModel,
};
use std::cell::Cell;
use std::{rc::Rc, time::Duration};
use ventana::interfaz::*;

struct SinVentana(Rc<MinimalSoftwareWindow>);
impl Platform for SinVentana {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.0.clone())
    }
}

/// La ventana con un controlador mínimo que cuenta lo que le piden.
struct Banco {
    v: Principal,
    cerrados: Rc<Cell<u32>>,
    aceptados: Rc<Cell<u32>>,
    idas: Rc<Cell<u32>>,
}

fn contador() -> (Rc<Cell<u32>>, impl Fn() + 'static) {
    let c = Rc::new(Cell::new(0));
    let d = c.clone();
    (c, move || d.set(d.get() + 1))
}

impl Banco {
    fn new() -> Self {
        let w = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        slint::platform::set_platform(Box::new(SinVentana(w.clone()))).unwrap();
        let v = Principal::new().unwrap();
        w.set_size(PhysicalSize::new(1180, 760));
        v.set_sin_movimiento(true);
        v.show().unwrap();

        let (cerrados, cerrar) = contador();
        let debil = v.as_weak();
        v.global::<Formularios>().on_cerrar(move || {
            cerrar();
            let v = debil.unwrap();
            v.set_dialogo(false);
            v.global::<Capas>().set_actual(0);
            v.global::<Pedidos>().set_editando(false);
        });
        let (aceptados, aceptar) = contador();
        v.global::<Formularios>().on_aceptar(aceptar);
        let (idas, ir) = contador();
        let debil = v.as_weak();
        v.on_ir(move |n| {
            ir();
            debil.unwrap().set_pantalla(n);
        });

        let b = Self {
            v,
            cerrados,
            aceptados,
            idas,
        };
        b.evento(WindowEvent::WindowActiveChanged(true));
        b
    }

    /// Lo que hace el bucle de eventos entre dos entradas: avisos de cambios y dibujo.
    fn asentar(&self) -> Vec<u8> {
        slint::platform::update_timers_and_animations();
        let imagen = self.v.window().take_snapshot().unwrap();
        slint::platform::update_timers_and_animations();
        imagen.as_bytes().to_vec()
    }
    fn evento(&self, e: WindowEvent) {
        self.v.window().dispatch_event(e);
        self.asentar();
    }
    fn tecla(&self, t: impl Into<SharedString>) {
        let text = t.into();
        self.evento(WindowEvent::KeyPressed { text: text.clone() });
        self.evento(WindowEvent::KeyReleased { text });
    }
    fn repetida(&self, t: impl Into<SharedString>) {
        self.evento(WindowEvent::KeyPressRepeated { text: t.into() });
    }
    fn ctrl(&self, t: &str) {
        let control: SharedString = Key::Control.into();
        self.evento(WindowEvent::KeyPressed {
            text: control.clone(),
        });
        self.tecla(t);
        self.evento(WindowEvent::KeyReleased { text: control });
    }
    fn escribir(&self, texto: &str) {
        for c in texto.chars() {
            self.tecla(c.to_string());
        }
    }
    fn clic(&self, x: f32, y: f32) {
        let position = LogicalPosition::new(x, y);
        let button = PointerEventButton::Left;
        self.evento(WindowEvent::PointerMoved { position });
        self.evento(WindowEvent::PointerPressed { position, button });
        self.evento(WindowEvent::PointerReleased { position, button });
    }
    fn abrir_dialogo(&self, campos: Vec<CampoForm>) {
        let filas: Vec<FilaForm> = campos.into_iter().map(|c| fila(vec![c])).collect();
        self.v.set_d_titulo("Diálogo".into());
        self.v.set_d_filas(modelo(filas));
        self.v.set_d_aceptar("Aceptar".into());
        self.v.set_d_cancelar("Cancelar".into());
        self.v.global::<Capas>().set_actual(1);
        self.v.set_dialogo(true);
        self.asentar();
    }
    fn elegido(&self, f: usize) -> i32 {
        let campos = self.v.get_d_filas().row_data(f).unwrap().campos;
        campos.row_data(0).unwrap().elegido
    }
    /// Hay una opción elegida dibujada: una franja azul casi del ancho del diálogo.
    fn hay_azul_en_el_dialogo(&self) -> bool {
        let imagen = self.v.window().take_snapshot().unwrap();
        let ancho = imagen.width() as usize;
        imagen.as_slice().chunks(ancho).any(|fila| {
            fila.iter()
                .filter(|p| (p.r, p.g, p.b) == (0x24, 0x50, 0x7F))
                .count()
                > 300
        })
    }
    fn valor(&self, f: usize) -> String {
        let campos = self.v.get_d_filas().row_data(f).unwrap().campos;
        campos.row_data(0).unwrap().valor.into()
    }
}

fn modelo<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}
fn fila(campos: Vec<CampoForm>) -> FilaForm {
    FilaForm {
        campos: modelo(campos),
        ..Default::default()
    }
}
fn campo(clase: ClaseCampo) -> CampoForm {
    CampoForm {
        clase,
        etiqueta: "Dato".into(),
        ancho: 1.0,
        ..Default::default()
    }
}

#[test]
fn esc_cierra_el_dialogo_y_los_atajos_siguen_respondiendo() {
    let b = Banco::new();
    // Sin campos, con un campo y con una casilla de primer control.
    for (n, campos) in [
        vec![],
        vec![campo(ClaseCampo::Campo)],
        vec![campo(ClaseCampo::Casilla)],
    ]
    .into_iter()
    .enumerate()
    {
        b.abrir_dialogo(campos);
        b.tecla(Key::Escape);
        assert_eq!(b.cerrados.get(), n as u32 + 1, "Esc no cerró el caso {n}");
        b.ctrl("3");
        assert_eq!(b.v.get_pantalla(), 2, "sin atajos tras el caso {n}");
        b.ctrl("1");
    }
}

#[test]
fn los_atajos_siguen_tras_dejar_un_buscador_con_el_cursor() {
    let b = Banco::new();
    b.ctrl("2");
    b.ctrl("f");
    b.escribir("a");
    assert_eq!(b.v.global::<Pedidos>().get_buscar(), "a");
    b.ctrl("3");
    b.ctrl("4");
    assert_eq!(b.v.get_pantalla(), 3);
}

#[test]
fn en_el_editor_enter_no_guarda_y_al_salir_siguen_los_atajos() {
    let b = Banco::new();
    let p = b.v.global::<Pedidos>();
    p.set_form(modelo(vec![
        fila(vec![campo(ClaseCampo::Buscador)]),
        fila(vec![campo(ClaseCampo::Campo)]),
    ]));
    b.ctrl("2");
    p.set_editando(true);
    b.asentar();
    let primero = || {
        let campos = p.get_form().row_data(0).unwrap().campos;
        campos.row_data(0).unwrap().valor
    };
    b.escribir("a");
    assert_eq!(primero(), "a", "el buscador no tomó el foco");
    b.tecla(Key::Tab);
    b.tecla(Key::Return);
    assert_eq!(b.aceptados.get(), 0, "Enter guardó el pedido");
    b.ctrl("s");
    assert_eq!(b.aceptados.get(), 1);
    // Salir a otra pantalla y volver no toca lo escrito, y el teclado sigue vivo.
    b.ctrl("3");
    b.ctrl("2");
    b.escribir("b");
    assert_eq!(primero(), "a", "al volver se pisó lo que había escrito");
    b.tecla(Key::Escape);
    assert_eq!(b.cerrados.get(), 1);
    b.ctrl("3");
    assert_eq!(b.v.get_pantalla(), 2);
}

#[test]
fn enter_mantenido_no_acepta() {
    let b = Banco::new();
    for campos in [vec![], vec![campo(ClaseCampo::Campo)]] {
        let antes = b.aceptados.get();
        b.abrir_dialogo(campos);
        b.repetida(Key::Return);
        assert_eq!(b.aceptados.get(), antes, "una repetición aceptó");
        b.tecla(Key::Return);
        assert_eq!(b.aceptados.get(), antes + 1);
        b.tecla(Key::Escape);
    }
}

#[test]
fn con_proteger_el_segundo_clic_no_llega_atras() {
    let b = Banco::new();
    let pedidos = || b.clic(88.0, 127.0); // destino «Pedidos» de la barra lateral
    pedidos();
    assert_eq!(b.idas.get(), 1);
    b.v.invoke_proteger();
    b.asentar();
    pedidos();
    assert_eq!(b.idas.get(), 1, "el clic atravesó la protección");
    std::thread::sleep(Duration::from_millis(450));
    b.asentar();
    pedidos();
    assert_eq!(b.idas.get(), 2, "la protección no se quitó");
}

#[test]
fn tab_no_sale_del_dialogo() {
    let b = Banco::new();
    b.ctrl("2");
    b.abrir_dialogo(vec![campo(ClaseCampo::Campo), campo(ClaseCampo::Casilla)]);
    // Campo, casilla y dos botones: cuatro Tab dan la vuelta, sin paradas invisibles.
    for _ in 0..4 {
        b.tecla(Key::Tab);
    }
    b.escribir("x");
    assert_eq!(b.valor(0), "x", "hay una parada de Tab de más");
    // Ctrl+S solo acepta si el foco sigue dentro del diálogo.
    for vuelta in 1..=10 {
        b.tecla(Key::Tab);
        b.ctrl("s");
        assert_eq!(b.aceptados.get(), vuelta, "Tab número {vuelta}");
    }
    for vuelta in 11..=20 {
        b.tecla(Key::Backtab);
        b.ctrl("s");
        assert_eq!(b.aceptados.get(), vuelta, "Mayús+Tab, vuelta {vuelta}");
    }
}

#[test]
fn esc_cierra_primero_solo_las_sugerencias() {
    let b = Banco::new();
    b.abrir_dialogo(vec![CampoForm {
        opciones: modelo(vec![Opcion {
            texto: "Lino crudo".into(),
            detalle: "".into(),
        }]),
        ..campo(ClaseCampo::Buscador)
    }]);
    b.tecla(Key::Escape);
    assert_eq!(b.cerrados.get(), 0, "Esc cerró el diálogo con la lista");
    b.repetida(Key::Escape);
    assert_eq!(b.cerrados.get(), 0, "Esc mantenido cerró el diálogo");
    b.tecla(Key::Escape);
    assert_eq!(b.cerrados.get(), 1);
}

#[test]
fn el_primer_campo_toma_el_foco_aunque_sea_buscador() {
    let b = Banco::new();
    b.abrir_dialogo(vec![campo(ClaseCampo::Buscador), campo(ClaseCampo::Campo)]);
    b.escribir("lin");
    assert_eq!(b.valor(0), "lin");
}

#[test]
fn un_texto_largo_deja_el_cursor_a_la_vista() {
    let b = Banco::new();
    b.abrir_dialogo(vec![campo(ClaseCampo::Campo)]);
    b.escribir(&"a".repeat(80));
    let antes = b.asentar();
    b.escribir("WWW");
    assert_eq!(b.valor(0).len(), 83);
    assert!(antes != b.asentar(), "el final del texto no se ve");
}

#[test]
fn un_parrafo_largo_deja_el_cursor_a_la_vista() {
    let b = Banco::new();
    b.abrir_dialogo(vec![campo(ClaseCampo::Parrafo)]);
    for _ in 0..6 {
        b.escribir("a");
        b.tecla(Key::Return);
    }
    let antes = b.asentar();
    b.escribir("WWW");
    assert!(antes != b.asentar(), "la última línea no se ve");
}

#[test]
fn trabajando_no_deja_pasar_teclas() {
    let b = Banco::new();
    b.v.set_ocupado(true);
    b.asentar();
    b.ctrl("3");
    b.tecla(Key::Tab);
    b.ctrl("4");
    assert_eq!(b.idas.get(), 0);
    b.v.set_ocupado(false);
    b.asentar();
    b.ctrl("3");
    assert_eq!(b.v.get_pantalla(), 2);
}

#[test]
fn abrir_el_editor_desde_otra_pantalla_enfoca_su_primer_campo() {
    let b = Banco::new();
    let p = b.v.global::<Pedidos>();
    p.set_form(modelo(vec![fila(vec![campo(ClaseCampo::Buscador)])]));
    b.ctrl("1");
    b.v.set_pantalla(1);
    p.set_editando(true);
    b.asentar();
    b.escribir("x");
    let campos = p.get_form().row_data(0).unwrap().campos;
    assert_eq!(campos.row_data(0).unwrap().valor, "x");
}

#[test]
fn proteger_no_quita_el_cursor_de_un_campo() {
    let b = Banco::new();
    let p = b.v.global::<Pedidos>();
    p.set_form(modelo(vec![fila(vec![campo(ClaseCampo::Campo)])]));
    b.ctrl("2");
    p.set_editando(true);
    b.asentar();
    b.escribir("a");
    b.v.invoke_proteger();
    b.asentar();
    b.escribir("b");
    let campos = p.get_form().row_data(0).unwrap().campos;
    assert_eq!(campos.row_data(0).unwrap().valor, "ab");
}

#[test]
fn quitar_la_fila_con_el_cursor_no_deja_el_teclado_sin_dueno() {
    let b = Banco::new();
    b.abrir_dialogo(vec![campo(ClaseCampo::Campo)]);
    let filas = b.v.get_d_filas();
    let filas = filas.as_any().downcast_ref::<VecModel<FilaForm>>().unwrap();
    filas.remove(0);
    b.v.invoke_recuperar_foco();
    b.asentar();
    let antes = b.cerrados.get();
    b.tecla(Key::Escape);
    assert_eq!(b.cerrados.get(), antes + 1);
}

#[test]
fn el_foco_no_salta_a_la_barra_lateral() {
    let b = Banco::new();
    assert!(b.v.get_atajos_con_foco(), "al abrir la ventana");
    b.abrir_dialogo(vec![campo(ClaseCampo::Campo)]);
    b.escribir("a");
    b.tecla(Key::Escape);
    assert!(b.v.get_atajos_con_foco(), "al cerrar un diálogo");
    // Aceptar: el aviso, la protección y el cierre ocurren en la misma vuelta.
    b.abrir_dialogo(vec![campo(ClaseCampo::Campo)]);
    b.v.set_aviso("Pago registrado".into());
    b.v.invoke_proteger();
    b.v.set_dialogo(false);
    b.v.global::<Capas>().set_actual(0);
    b.v.invoke_proteger();
    b.asentar();
    assert!(b.v.get_atajos_con_foco(), "al aceptar un diálogo");
    b.evento(WindowEvent::WindowActiveChanged(false));
    b.evento(WindowEvent::WindowActiveChanged(true));
    assert!(b.v.get_atajos_con_foco(), "al volver a la ventana");
}

#[test]
fn con_texto_libre_enter_no_elige_una_sugerencia_sin_bajar_a_ella() {
    let b = Banco::new();
    let elegidas = Rc::new(Cell::new(-1));
    let guarda = elegidas.clone();
    b.v.global::<Formularios>()
        .on_opcion(move |_, _, i| guarda.set(i));
    let sugerencias = |libre| CampoForm {
        libre,
        opciones: modelo(vec![Opcion {
            texto: "Vestido de fiesta".into(),
            detalle: "Modelo guardado".into(),
        }]),
        ..campo(ClaseCampo::Buscador)
    };
    b.abrir_dialogo(vec![sugerencias(true)]);
    b.tecla(Key::Return);
    assert_eq!(elegidas.get(), -1, "Enter reemplazó lo que escribía");
    b.tecla(Key::DownArrow);
    b.tecla(Key::Return);
    assert_eq!(elegidas.get(), 0);
    // En un buscador cerrado, Enter sí toma la primera.
    b.tecla(Key::Escape);
    b.tecla(Key::Escape);
    elegidas.set(-1);
    b.abrir_dialogo(vec![sugerencias(false)]);
    b.tecla(Key::Return);
    assert_eq!(elegidas.get(), 0);
}

#[test]
fn elegir_con_flechas_desplaza_una_lista_larga() {
    let b = Banco::new();
    let opciones: Vec<SharedString> = (0..40).map(|n| format!("Copia {n}").into()).collect();
    b.abrir_dialogo(vec![CampoForm {
        columnas: 1,
        segmentos: modelo(opciones),
        ..campo(ClaseCampo::Segmentos)
    }]);
    b.tecla(Key::Tab);
    let arriba = b.asentar();
    for _ in 0..39 {
        b.tecla(Key::DownArrow);
    }
    assert_eq!(b.elegido(0), 39);
    // La última queda a la vista, marcada con el azul de la elegida.
    assert_ne!(arriba, b.asentar());
    assert!(
        b.hay_azul_en_el_dialogo(),
        "la opción elegida quedó fuera de la vista"
    );
}
