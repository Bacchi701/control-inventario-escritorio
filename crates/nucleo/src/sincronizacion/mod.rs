//! Intercambiar operaciones con los otros equipos por medio del servidor, según
//! `contrato/SINCRONIZACION.md`. No usa hilos ni red: el transporte se lo dan.
//!
//! Una acción es una `Tarea` que avanza en pasos, para que la red no ocurra con una
//! transacción abierta ni con el `Taller` prestado:
//!
//! 1. `Motor::preparar` (con el `Taller`) da la `Peticion` o el final.
//! 2. `Peticion::enviar` hace la red, en el hilo que se quiera.
//! 3. `Motor::aplicar` (con el `Taller`) guarda lo que respondió, y se vuelve a 1.
//!
//! Solo una tarea a la vez. Ella puede seguir anotando entre un paso y otro.

mod cifrado;
mod codigos;
mod datos;
mod motor;
mod protocolo;
mod secretos;

pub use cifrado::{cifrar_con, descifrar, huella};
pub use codigos::Codigo;
pub use motor::{
    Conexion, Equipo, EstadoSincronizacion, Fallo, Fin, Informe, Llavero, Motor, Paso, Rechazo,
    Reemplazo, Relevo, Resultado, Tarea, espera_antes_de_reintentar,
};
pub use protocolo::{Metodo, Peticion, Respuesta, SinRed, Transporte};
