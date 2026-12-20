//! Diálogo SUDO RETENIDO (Fase 18c, §4.3 y §6.4): lo que se ve al pulsar `L`
//! en Servicios o `l` en la vista Agentes y en el panel de la pestaña. Muestra
//! el motivo y lo que cambió desde la foto de antes, con una foto rápida con
//! procesos tomada en el momento bajo el cerrojo de sudo; `Ctrl+K` solo libera
//! lo que se ha pintado entero y con el `aviso_n` vigente. Un aviso que cambia
//! se repinta desde arriba y vuelve a exigir verlo. Si el host no responde, lo
//! dice y se puede liberar igual (queda anotado `sin_respuesta`).
//!
//! La ventana no decide nada de la retención: pide el aviso al servidor y pide
//! liberarla; el servidor compara, libera, guarda y anota en REGISTRO.

use std::time::Instant;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::agentes::peticiones::InfoRetencionSudo;
use crate::protocolo::{MensajeCliente, MensajeServidor};
use crate::ui::disposicion::Lista;

use super::{App, Dialogo};

/// Desde dónde se abrió el diálogo (para REGISTRO y para el rango de la
/// petición).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrigenRetencion {
    Servicios,
    Vista,
    Panel,
}

impl OrigenRetencion {
    /// El porqué que va a REGISTRO.
    #[must_use]
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Servicios => "servicios",
            Self::Vista => "vista",
            Self::Panel => "panel",
        }
    }
}

/// En qué está el diálogo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaseRetencion {
    /// Esperando `AvisoRetencion`.
    Pidiendo,
    /// Con el aviso del servidor a la vista.
    Mostrando,
    /// `LiberarRetencion` enviado, esperando la respuesta.
    Liberando,
}

/// El diálogo SUDO RETENIDO de un host.
#[derive(Debug)]
pub struct DialogoRetencion {
    pub host_id: i64,
    pub host: String,
    pub origen: OrigenRetencion,
    pub fase: FaseRetencion,
    /// La petición en vuelo (aviso o liberación).
    pub peticion: Option<u64>,
    /// Motivo canónico de la retención.
    pub motivo: String,
    /// El `aviso_n` que se está mostrando.
    pub aviso_n: u64,
    /// Las líneas del aviso (cambios, procesos vivos, «y N más», ptrace).
    pub lineas: Vec<String>,
    pub sin_respuesta: bool,
    /// Si se pudo pintar hasta el final (lo apunta el último pintado).
    pub final_visto: bool,
    /// Renglones desplazados.
    pub desplazamiento: usize,
    /// Un aviso o una pista local (error del servidor, «baja hasta el final»).
    pub aviso: Option<String>,
    pub pista: Option<String>,
    /// Cuándo se abrió (para que el repintado no se quede quieto si el host no
    /// contesta).
    pub abierto_en: Instant,
}

impl DialogoRetencion {
    #[must_use]
    pub fn nuevo(
        host_id: i64,
        host: impl Into<String>,
        origen: OrigenRetencion,
        peticion: u64,
    ) -> Self {
        Self {
            host_id,
            host: host.into(),
            origen,
            fase: FaseRetencion::Pidiendo,
            peticion: Some(peticion),
            motivo: "recuperada".to_string(),
            aviso_n: 0,
            lineas: Vec::new(),
            sin_respuesta: false,
            final_visto: false,
            desplazamiento: 0,
            aviso: None,
            pista: None,
            abierto_en: Instant::now(),
        }
    }

    /// Llega `AvisoRetencion` para esta petición: se pinta desde arriba y
    /// vuelve a exigir verlo entero. Si ya había un aviso, se dice.
    pub fn recibir_aviso(
        &mut self,
        aviso_n: u64,
        motivo: String,
        lineas: Vec<String>,
        sin_respuesta: bool,
    ) {
        let habia = matches!(
            self.fase,
            FaseRetencion::Mostrando | FaseRetencion::Liberando
        );
        self.fase = FaseRetencion::Mostrando;
        self.aviso_n = aviso_n;
        self.motivo = motivo;
        self.lineas = lineas;
        self.sin_respuesta = sin_respuesta;
        self.final_visto = false;
        self.desplazamiento = 0;
        self.pista = None;
        if habia {
            self.aviso = Some("Ha cambiado algo desde que lo abriste: míralo otra vez".to_string());
        }
    }
}

impl App {
    /// Abre SUDO RETENIDO para un host: pide el aviso al servidor, con el rango
    /// de Servicios o el de la vista/panel.
    pub fn abrir_retencion(&mut self, host_id: i64, origen: OrigenRetencion) {
        if self.avisar_si_no_hay_servidor() {
            return;
        }
        let host = self
            .hosts
            .iter()
            .find(|host| host.id == host_id)
            .map(|host| host.nombre.clone())
            .or_else(|| {
                self.agentes
                    .retencion(host_id)
                    .map(|retencion| retencion.host.clone())
            })
            .unwrap_or_else(|| format!("host #{host_id}"));
        let peticion = self.nueva_peticion_retencion(origen);
        self.servidor.enviar(MensajeCliente::PedirAvisoRetencion {
            peticion_id: peticion,
            host_id,
        });
        let dialogo = DialogoRetencion::nuevo(host_id, host, origen, peticion);
        self.mostrar_dialogo_servidor(Dialogo::Retencion(Box::new(dialogo)));
        self.sucio = true;
    }

    /// Un `peticion_id` para `PedirAvisoRetencion` o `LiberarRetencion`, en el
    /// rango de su origen: Servicios (2^45), la vista (2^50 + 2^44) o el
    /// subrango propio del panel dentro del de la vista.
    fn nueva_peticion_retencion(&mut self, origen: OrigenRetencion) -> u64 {
        match origen {
            OrigenRetencion::Servicios => {
                let id = self.siguiente_peticion_servicios;
                self.siguiente_peticion_servicios += 1;
                id
            }
            OrigenRetencion::Vista => self.agentes.nueva_peticion(),
            OrigenRetencion::Panel => self.agentes.nueva_peticion_panel_retencion(),
        }
    }

    /// Atiende `AvisoRetencion`, `RetencionLiberada` y los `Error` de este
    /// diálogo. Devuelve si el mensaje era suyo.
    pub(crate) fn evento_retencion(&mut self, mensaje: &MensajeServidor) -> bool {
        match mensaje {
            MensajeServidor::AvisoRetencion {
                peticion_id,
                host_id,
                host,
                aviso_n,
                motivo,
                lineas,
                sin_respuesta,
            } => {
                let Some(Dialogo::Retencion(dialogo)) = self.dialogo.as_mut() else {
                    return false;
                };
                if dialogo.host_id != *host_id || dialogo.peticion != Some(*peticion_id) {
                    return false;
                }
                let _ = host;
                dialogo.recibir_aviso(*aviso_n, motivo.clone(), lineas.clone(), *sin_respuesta);
                self.sucio = true;
                true
            }
            MensajeServidor::RetencionLiberada {
                peticion_id,
                host_id,
                host,
            } => {
                let auto = match self.dialogo.as_ref() {
                    Some(Dialogo::Retencion(dialogo))
                        if dialogo.host_id == *host_id
                            && dialogo.peticion == Some(*peticion_id) =>
                    {
                        Some(dialogo.fase == FaseRetencion::Pidiendo)
                    }
                    _ => None,
                };
                if let Some(auto) = auto {
                    self.dialogo = None;
                    self.restaurar_dialogo_apilado();
                    let texto = if auto {
                        format!("sudo de {host} liberado: la foto salió limpia")
                    } else {
                        format!(
                            "sudo de {host} liberado: la contraseña vuelve a salir como siempre"
                        )
                    };
                    self.mensaje(texto, false);
                    self.sucio = true;
                    // Al volver a una vista de Servicios, refresca su aviso.
                    if self.vista == crate::ui::Vista::Servicios {
                        if let Some(host_id) = self.servicios_host_seleccionado() {
                            self.pedir_listado(host_id);
                        }
                    }
                }
                true
            }
            MensajeServidor::Error {
                peticion_id: Some(peticion_id),
                mensaje,
            } => {
                let Some(Dialogo::Retencion(dialogo)) = self.dialogo.as_mut() else {
                    return false;
                };
                if dialogo.peticion != Some(*peticion_id) {
                    return false;
                }
                if mensaje.starts_with("ya no hay sudo retenido") {
                    self.dialogo = None;
                    self.restaurar_dialogo_apilado();
                    self.mensaje(mensaje.clone(), false);
                } else {
                    dialogo.fase = FaseRetencion::Mostrando;
                    dialogo.aviso = Some(mensaje.clone());
                }
                self.sucio = true;
                true
            }
            _ => false,
        }
    }

    /// Teclas del diálogo SUDO RETENIDO.
    pub(crate) fn tecla_retencion(&mut self, mut dialogo: Box<DialogoRetencion>, tecla: KeyEvent) {
        let control = tecla.modifiers.contains(KeyModifiers::CONTROL);
        let ventana = self.disposicion.lista(Lista::Modal).unwrap_or_default();
        let maximo = ventana.total.saturating_sub(ventana.filas);
        let pagina = self.disposicion.filas(Lista::Modal).max(1);
        let desplazar = |actual: usize, tecla: &KeyEvent| -> Option<usize> {
            Some(match tecla.code {
                KeyCode::Up | KeyCode::Char('k') if !control => actual.saturating_sub(1),
                KeyCode::Down | KeyCode::Char('j') if !control => (actual + 1).min(maximo),
                KeyCode::PageUp => actual.saturating_sub(pagina),
                KeyCode::PageDown => (actual + pagina).min(maximo),
                KeyCode::Home => 0,
                KeyCode::End => maximo,
                _ => return None,
            })
        };
        if let Some(nuevo) = desplazar(dialogo.desplazamiento, &tecla) {
            dialogo.desplazamiento = nuevo;
            dialogo.pista = None;
            self.dialogo = Some(Dialogo::Retencion(dialogo));
            self.sucio = true;
            return;
        }
        match tecla.code {
            KeyCode::Esc => {
                self.dialogo = None;
                self.restaurar_dialogo_apilado();
                self.sucio = true;
            }
            KeyCode::Char('q') if !control => {
                self.dialogo = None;
                self.restaurar_dialogo_apilado();
                self.sucio = true;
            }
            KeyCode::Char('k') | KeyCode::Char('K') if control => {
                match dialogo.fase {
                    FaseRetencion::Pidiendo => {
                        dialogo.pista = Some("esperando el aviso del servidor…".to_string());
                        self.dialogo = Some(Dialogo::Retencion(dialogo));
                    }
                    FaseRetencion::Liberando => {
                        dialogo.pista = Some("liberando…".to_string());
                        self.dialogo = Some(Dialogo::Retencion(dialogo));
                    }
                    FaseRetencion::Mostrando => {
                        if !dialogo.final_visto {
                            dialogo.pista = Some("baja hasta el final".to_string());
                            self.dialogo = Some(Dialogo::Retencion(dialogo));
                        } else if self.avisar_si_no_hay_servidor() {
                            self.dialogo = Some(Dialogo::Retencion(dialogo));
                        } else {
                            let peticion = self.nueva_peticion_retencion(dialogo.origen);
                            self.servidor.enviar(MensajeCliente::LiberarRetencion {
                                peticion_id: peticion,
                                host_id: dialogo.host_id,
                                aviso_n: dialogo.aviso_n,
                            });
                            dialogo.fase = FaseRetencion::Liberando;
                            dialogo.peticion = Some(peticion);
                            dialogo.pista = None;
                            dialogo.aviso = None;
                            self.dialogo = Some(Dialogo::Retencion(dialogo));
                        }
                    }
                }
                self.sucio = true;
            }
            _ => {
                self.dialogo = Some(Dialogo::Retencion(dialogo));
            }
        }
    }
}

/// La retención de un host, saneada para la cabecera del diálogo.
#[must_use]
pub fn texto_de_retencion(retencion: &InfoRetencionSudo) -> String {
    let desde = chrono::DateTime::from_timestamp(retencion.desde_epoca, 0)
        .map(|fecha| {
            fecha
                .with_timezone(&chrono::Local)
                .format("%H:%M")
                .to_string()
        })
        .unwrap_or_else(|| "?".to_string());
    format!(
        "{} · desde {} · {}",
        retencion.host,
        desde,
        retencion.motivo_corto()
    )
}
