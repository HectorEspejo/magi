//! Fase 7: redimensionado adaptable. Reproducciones de los dos fallos (R36),
//! tubería de tamaño del cliente y tamaño del PTY remoto de extremo a extremo.

#![allow(dead_code)]

mod comun;

#[path = "redimensionado/arnes.rs"]
mod arnes;
#[path = "redimensionado/barrido.rs"]
mod barrido;
#[path = "redimensionado/extremo.rs"]
mod extremo;
#[path = "redimensionado/tuberia.rs"]
mod tuberia;
#[path = "redimensionado/vistas_a.rs"]
mod vistas_a;
#[path = "redimensionado/vistas_b.rs"]
mod vistas_b;
#[path = "redimensionado/vistas_c.rs"]
mod vistas_c;
#[path = "redimensionado/vistas_d.rs"]
mod vistas_d;
#[path = "redimensionado/vistas_e.rs"]
mod vistas_e;
#[path = "redimensionado/vistas_f.rs"]
mod vistas_f;
#[path = "redimensionado/vistas_g.rs"]
mod vistas_g;
// Fase 8: edición, permisos, sincronizar y guardadas.
#[path = "redimensionado/vistas_h.rs"]
mod vistas_h;
#[path = "redimensionado/vistas_i.rs"]
mod vistas_i;
#[path = "redimensionado/vistas_j.rs"]
mod vistas_j;
#[path = "redimensionado/vistas_k.rs"]
mod vistas_k;
// Fase 9: diálogo SERVIDOR DE SESIONES ANTERIOR.
#[path = "redimensionado/vistas_l.rs"]
mod vistas_l;
// Fase 10: vistas SINCRONIZACIÓN y CONFLICTOS y sus diálogos.
#[path = "redimensionado/vistas_m.rs"]
mod vistas_m;
// Fase 12: Hosts con escritorios, formulario RDP, ficha, pestaña ▣ y
// diálogos de certificado.
#[path = "redimensionado/vistas_n.rs"]
mod vistas_n;
// Fase 13: vista Servicios, detalle, panel de logs, «Toda la flota» y sus
// diálogos.
#[path = "redimensionado/vistas_o.rs"]
mod vistas_o;
// Fase 17: los diálogos del llavero con frase maestra y las vistas a 48×20.
#[path = "redimensionado/vistas_p.rs"]
mod vistas_p;
// Fase 17: el diálogo FILA DE TECLAS DE TERMUX.
#[path = "redimensionado/vistas_q.rs"]
mod vistas_q;
// Fase 18: la vista Agentes, la barra de peticiones y sus diálogos.
#[path = "redimensionado/vistas_r.rs"]
mod vistas_r;
// Fase 18: los diálogos de aprobación de las peticiones de agente.
#[path = "redimensionado/vistas_s.rs"]
mod vistas_s;
// Fase 18b: la barra con la vía libre y FIN DE LA VÍA LIBRE.
#[path = "redimensionado/vistas_t.rs"]
mod vistas_t;
// Fase 18b: el panel de agentes de la pestaña y MODO con el destino fijo.
#[path = "redimensionado/vistas_u.rs"]
mod vistas_u;
// Fase 18c: SUDO RETENIDO y la retención en MODOS.
#[path = "redimensionado/vistas_v.rs"]
mod vistas_v;

#[path = "redimensionado/remoto.rs"]
mod remoto;
#[path = "redimensionado/revision.rs"]
mod revision;
#[path = "redimensionado/secuencias.rs"]
mod secuencias;
#[path = "redimensionado/semilla.rs"]
mod semilla;
