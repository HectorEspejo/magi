use std::path::Path;

use anyhow::{Context, Result};
use rusqlite::Connection;
use serde::Serialize;

use crate::ficheros::escribir_atomico;
use crate::modelo::{fecha_ahora, EntradaRegistro};

pub use crate::modelo::ResultadoRegistro;

/// Tipos de evento admitidos en el registro. Los valores se validan en código,
/// nunca con `CHECK` en SQLite.
pub const CONEXION_ABIERTA: &str = "conexion_abierta";
pub const CONEXION_FALLIDA: &str = "conexion_fallida";
pub const HUELLA_ACEPTADA: &str = "huella_aceptada";
pub const HUELLA_SUSTITUIDA: &str = "huella_sustituida";
pub const IMPORTACION: &str = "importacion";
pub const EXPORTACION: &str = "exportacion";
pub const CLAVE_GENERADA: &str = "clave_generada";
pub const CLAVE_IMPORTADA: &str = "clave_importada";
/// Fase 26: se borró una clave del móvil (nombre y huella).
pub const CLAVE_BORRADA: &str = "clave_borrada";
pub const REFERENCIA_REVOCADA: &str = "referencia_revocada";
pub const SONDEO_FALLIDO: &str = "sondeo_fallido";
pub const SONDEO_RECUPERADO: &str = "sondeo_recuperado";
pub const SESION_CERRADA: &str = "sesion_cerrada";
pub const SESION_RECONECTADA: &str = "sesion_reconectada";
pub const SERVIDOR_ARRANCADO: &str = "servidor_arrancado";
pub const SERVIDOR_DETENIDO: &str = "servidor_detenido";
pub const SERVIDOR_CAIDO: &str = "servidor_caido";
/// Fase 4: una transferencia terminada (dirección, rutas, bytes y resultado).
pub const TRANSFERENCIA: &str = "transferencia";
/// Fase 4: borrado remoto por SFTP.
pub const BORRADO_REMOTO: &str = "borrado_remoto";
/// Fase 5: un túnel queda escuchando.
pub const TUNEL_ABIERTO: &str = "tunel_abierto";
/// Fase 5: un túnel se para, con el motivo y los totales.
pub const TUNEL_CERRADO: &str = "tunel_cerrado";
/// Fase 5: un túnel no llega a levantarse (bind ocupado, host que rechaza).
pub const TUNEL_FALLIDO: &str = "tunel_fallido";
/// Fase 6: un snippet terminó en un host (código, duración y bytes; nunca la
/// salida) o se escribió en una pestaña.
pub const SNIPPET_EJECUTADO: &str = "snippet_ejecutado";
/// Fase 6: una ejecución deliberada con consenso terminó.
pub const DELIBERACION_APROBADA: &str = "deliberacion_aprobada";
/// Fase 6: una ejecución forzada (con motivo) terminó.
pub const DELIBERACION_FORZADA: &str = "deliberacion_forzada";
/// Fase 6: el usuario canceló una deliberación.
pub const DELIBERACION_CANCELADA: &str = "deliberacion_cancelada";
/// Fase 8: una sincronización de directorio terminó (nombre o «ad hoc»,
/// dirección, creados, actualizados, borrados, omitidos, bytes, resultado).
pub const SINCRONIZACION: &str = "sincronizacion";
/// Fase 8: `chmod` remoto (host, rutas, modo, alcance, afectados).
pub const PERMISOS_CAMBIADOS: &str = "permisos_cambiados";
// Fase 12: escritorios remotos. Solo metadatos: nunca píxeles, teclas,
/// portapapeles ni contraseñas (T44).
pub const ESCRITORIO_ABIERTO: &str = "escritorio_abierto";
pub const ESCRITORIO_CERRADO: &str = "escritorio_cerrado";
pub const ESCRITORIO_FALLIDO: &str = "escritorio_fallido";
/// Certificado RDP aceptado o sustituido (detalle: `aceptada`/`sustituida`
/// y la huella nueva).
pub const HUELLA_ESCRITORIO: &str = "huella_escritorio";

// Fase 10: inventario sincronizado entre equipos.
/// Una huella recibida se añadió a known_hosts (no había ninguna).
pub const HUELLA_SINCRONIZADA: &str = "huella_sincronizada";
/// Una importación aplicada (equipos, creados, actualizados, borrados,
/// conflictos).
pub const INVENTARIO_IMPORTADO: &str = "inventario_importado";
/// Conflicto nuevo detectado al fusionar.
pub const INVENTARIO_CONFLICTO: &str = "inventario_conflicto";
/// Se quitó un equipo de la sincronización.
pub const INVENTARIO_EQUIPO_QUITADO: &str = "inventario_equipo_quitado";
/// Se rotó la clave de sincronización.
pub const INVENTARIO_CLAVE_CAMBIADA: &str = "inventario_clave_cambiada";
/// Se activó la sincronización en este equipo.
pub const INVENTARIO_SINC_ACTIVADA: &str = "inventario_sinc_activada";
/// Se desactivó la sincronización en este equipo.
pub const INVENTARIO_SINC_DESACTIVADA: &str = "inventario_sinc_desactivada";
/// La sincronización se detuvo o falló (solo al cambiar de estado).
pub const INVENTARIO_SINC_ERROR: &str = "inventario_sinc_error";
/// Fase 11 (móvil): la clave del móvil se instaló en un host.
pub const CLAVE_INSTALADA: &str = "clave_instalada";
/// Fase 13: una acción de servicio terminó (objetivo, acción, resultado,
/// duración y deliberación; nunca la salida de las órdenes, T44).
pub const SERVICIO_ACCION: &str = "servicio_accion";
/// Fase 15: la reconexión automática se rindió (pestaña, intentos y causa).
pub const RECONEXION_AGOTADA: &str = "reconexion_agotada";
/// Fase 15: empezó una escritura en varios (pestañas, hosts y deliberación).
pub const ESCRITURA_VARIOS_ACTIVADA: &str = "escritura_varios_activada";
/// Fase 15: terminó la escritura en varios (duración, envíos y motivo).
pub const ESCRITURA_VARIOS_TERMINADA: &str = "escritura_varios_terminada";
/// Fase 15: se guardó una captura del historial (ruta, líneas y bytes; nunca
/// el contenido).
pub const HISTORIAL_GUARDADO: &str = "historial_guardado";
/// Fase 15: MAGI terminó una sesión de tmux del host (host y nombre).
pub const TMUX_TERMINADA: &str = "tmux_terminada";
// Fase 16: sesiones persistentes (§3.3). Solo metadatos: host, nombre y
// origen; nunca comandos, títulos, vistas previas ni contenido (T44).
/// Una sesión persistente existe ya en el host y su ficha está guardada
/// (host, nombre y origen).
pub const SESION_PERSISTENTE_CREADA: &str = "sesion_persistente_creada";
/// Una ficha terminada se volvió a crear (host, nombre y si se usó el comando
/// de reanudación).
pub const SESION_PERSISTENTE_REABIERTA: &str = "sesion_persistente_reabierta";
/// El usuario se enganchó desde la lista, el diálogo o la CLI, nunca en una
/// reconexión (host, nombre y «soltando a <equipo>» o «compartiendo»).
pub const SESION_PERSISTENTE_ENGANCHADA: &str = "sesion_persistente_enganchada";
/// Se borró una ficha (host, nombre y «la sesión sigue en el host» si vivía).
pub const SESION_PERSISTENTE_BORRADA: &str = "sesion_persistente_borrada";
/// Fase 27: se encendieron los avisos con la app cerrada (solo el servidor,
/// nunca la dirección completa).
pub const AVISOS_PUSH_ACTIVADOS: &str = "avisos_push_activados";
/// Fase 27: se apagaron los avisos con la app cerrada.
pub const AVISOS_PUSH_APAGADOS: &str = "avisos_push_apagados";

/// Se escribió por primera vez `llavero.age` (Fase 17, Termux). Ningún
/// registro del llavero guarda frases, secretos ni su contenido.
pub const LLAVERO_CREADO: &str = "llavero_creado";
/// El llavero recifrado con la frase nueva ya está escrito.
pub const LLAVERO_FRASE_CAMBIADA: &str = "llavero_frase_cambiada";
/// El fichero del llavero ya no existe.
pub const LLAVERO_BORRADO: &str = "llavero_borrado";
/// Al quinto fallo seguido de una serie de desbloqueo (detalle: intentos).
pub const LLAVERO_DESBLOQUEO_FALLIDO: &str = "llavero_desbloqueo_fallido";
/// El llavero dañado ya está apartado (detalle: nombre de la copia).
pub const LLAVERO_APARTADO: &str = "llavero_apartado";
/// `termux.properties` ya está escrito con la fila de MAGI (detalle: nombre de
/// la copia, o «no existía»).
pub const TERMUX_TECLAS_INSTALADAS: &str = "termux_teclas_instaladas";

// Fase 18: agentes de IA (§3, «Registro»). Solo metadatos: nombre y prefijo de
// la clave, nivel, destinos y caducidad; nunca la clave, la salida de lo que
// vio el agente ni la orden sin tapar (T44). Desde la Fase 18b ya no se anotan
// los de fichas y permisos (`agente_creado`, `agente_clave_cambiada`,
// `agente_retirado` y `permiso_agente_*`): siguen admitidos y en su filtro
// porque hay filas viejas con ellos.
/// Se creó la ficha de un agente (nombre y prefijo de su clave).
pub const AGENTE_CREADO: &str = "agente_creado";
/// Se rehízo la clave de un agente (nombre y prefijo nuevo).
pub const AGENTE_CLAVE_CAMBIADA: &str = "agente_clave_cambiada";
/// Se retiró la ficha de un agente (nombre).
pub const AGENTE_RETIRADO: &str = "agente_retirado";
/// Se dio un permiso a un agente (agente, nivel, destinos, caducidad y
/// «sensibles»).
pub const PERMISO_AGENTE_DADO: &str = "permiso_agente_dado";
/// Se renovó un permiso (agente, permiso y caducidad nueva).
pub const PERMISO_AGENTE_RENOVADO: &str = "permiso_agente_renovado";
/// Se retiró un permiso con `x` (agente y permiso).
pub const PERMISO_AGENTE_RETIRADO: &str = "permiso_agente_retirado";
/// Corte de todos los agentes con `X` o `magi agentes cortar` (modos quitados,
/// con las vías libres entre ellos, y peticiones pendientes y en curso
/// cortadas; en la F18, permisos retirados).
pub const AGENTES_CORTADOS: &str = "agentes_cortados";
/// Lo anota el servidor al terminar una petición de un agente: agente, prefijo
/// de la clave, cliente, herramienta, modo (en la F18, nivel), aprobación,
/// resultado, código de salida, duración, bytes, tapados, sudo, lo escrito
/// (bytes y SHA-256), host y objetivo tapado y recortado; nunca la salida.
pub const AGENTE_ACCION: &str = "agente_accion";
/// Una conexión a la puerta con una clave que no vale (prefijo si lo tiene;
/// como mucho una por minuto).
pub const AGENTE_CLAVE_RECHAZADA: &str = "agente_clave_rechazada";

// Fase 18b: una clave para todos los agentes, modos y vía libre (§3,
// «Registro»). Solo metadatos: prefijo de la clave, modo, destinos, caducidad,
// recuentos y rutas; nunca la clave, el contenido de un fichero ni la salida.
/// Se creó la clave de agentes del equipo (prefijo).
pub const CLAVE_AGENTES_CREADA: &str = "clave_agentes_creada";
/// Se rehízo la clave de agentes (prefijo nuevo).
pub const CLAVE_AGENTES_CAMBIADA: &str = "clave_agentes_cambiada";
/// Se dio un modo (modo, destinos y caducidad).
pub const MODO_AGENTES_DADO: &str = "modo_agentes_dado";
/// Se renovó un modo (modo y caducidad nueva).
pub const MODO_AGENTES_RENOVADO: &str = "modo_agentes_renovado";
/// Se quitó un modo (modo y por qué: `usuario` o `corte`).
pub const MODO_AGENTES_QUITADO: &str = "modo_agentes_quitado";
/// La migración 13 retiró las fichas y los permisos de la Fase 18 (cuántos;
/// solo si había).
pub const AGENTES_MIGRADOS: &str = "agentes_migrados";
/// El servidor tomó la foto de antes de una vía libre en un host (host y
/// número de entradas; sin rutas ni contenido).
pub const AGENTE_LIBRE_FOTO: &str = "agente_libre_foto";
/// Acabó una vía libre: por host, recuentos, rutas escritas, cambios de la foto
/// (rutas y clase), procesos que siguen (tapados) y si se pudo comprobar.
pub const AGENTE_LIBRE_CERRADO: &str = "agente_libre_cerrado";
/// Se liberó una retención de la contraseña de sudo (host, motivo, cambios,
/// procesos, ptrace, sin_respuesta y por qué; Fase 18c).
pub const SUDO_RETENCION_LIBERADA: &str = "sudo_retencion_liberada";
/// Fase 25: no se mandó la contraseña de sudo a un host con una marca de otro
/// equipo (host, equipo, tipo y si tenía ptrace).
pub const MARCA_SUDO_RESPETADA: &str = "marca_sudo_respetada";

pub const TIPOS: [&str; 78] = [
    CONEXION_ABIERTA,
    CONEXION_FALLIDA,
    HUELLA_ACEPTADA,
    HUELLA_SUSTITUIDA,
    IMPORTACION,
    EXPORTACION,
    CLAVE_GENERADA,
    CLAVE_IMPORTADA,
    CLAVE_BORRADA,
    REFERENCIA_REVOCADA,
    SONDEO_FALLIDO,
    SONDEO_RECUPERADO,
    SESION_CERRADA,
    SESION_RECONECTADA,
    SERVIDOR_ARRANCADO,
    SERVIDOR_DETENIDO,
    SERVIDOR_CAIDO,
    TRANSFERENCIA,
    BORRADO_REMOTO,
    TUNEL_ABIERTO,
    TUNEL_CERRADO,
    TUNEL_FALLIDO,
    SNIPPET_EJECUTADO,
    DELIBERACION_APROBADA,
    DELIBERACION_FORZADA,
    DELIBERACION_CANCELADA,
    SINCRONIZACION,
    PERMISOS_CAMBIADOS,
    HUELLA_SINCRONIZADA,
    INVENTARIO_IMPORTADO,
    INVENTARIO_CONFLICTO,
    INVENTARIO_EQUIPO_QUITADO,
    INVENTARIO_CLAVE_CAMBIADA,
    INVENTARIO_SINC_ACTIVADA,
    INVENTARIO_SINC_DESACTIVADA,
    INVENTARIO_SINC_ERROR,
    CLAVE_INSTALADA,
    ESCRITORIO_ABIERTO,
    ESCRITORIO_CERRADO,
    ESCRITORIO_FALLIDO,
    HUELLA_ESCRITORIO,
    SERVICIO_ACCION,
    RECONEXION_AGOTADA,
    ESCRITURA_VARIOS_ACTIVADA,
    ESCRITURA_VARIOS_TERMINADA,
    HISTORIAL_GUARDADO,
    TMUX_TERMINADA,
    SESION_PERSISTENTE_CREADA,
    SESION_PERSISTENTE_REABIERTA,
    SESION_PERSISTENTE_ENGANCHADA,
    SESION_PERSISTENTE_BORRADA,
    AVISOS_PUSH_ACTIVADOS,
    AVISOS_PUSH_APAGADOS,
    LLAVERO_CREADO,
    LLAVERO_FRASE_CAMBIADA,
    LLAVERO_BORRADO,
    LLAVERO_DESBLOQUEO_FALLIDO,
    LLAVERO_APARTADO,
    TERMUX_TECLAS_INSTALADAS,
    AGENTE_CREADO,
    AGENTE_CLAVE_CAMBIADA,
    AGENTE_RETIRADO,
    PERMISO_AGENTE_DADO,
    PERMISO_AGENTE_RENOVADO,
    PERMISO_AGENTE_RETIRADO,
    AGENTES_CORTADOS,
    AGENTE_ACCION,
    AGENTE_CLAVE_RECHAZADA,
    CLAVE_AGENTES_CREADA,
    CLAVE_AGENTES_CAMBIADA,
    MODO_AGENTES_DADO,
    MODO_AGENTES_RENOVADO,
    MODO_AGENTES_QUITADO,
    AGENTES_MIGRADOS,
    AGENTE_LIBRE_FOTO,
    AGENTE_LIBRE_CERRADO,
    SUDO_RETENCION_LIBERADA,
    MARCA_SUDO_RESPETADA,
];

/// Filtros rápidos de la vista Registro (`t` cicla por ellos).
pub const FILTROS: [(&str, &[&str]); 11] = [
    ("todos", &[]),
    (
        "conexiones",
        &[
            CONEXION_ABIERTA,
            CONEXION_FALLIDA,
            SESION_CERRADA,
            SESION_RECONECTADA,
            SERVIDOR_ARRANCADO,
            SERVIDOR_DETENIDO,
            SERVIDOR_CAIDO,
            TUNEL_ABIERTO,
            TUNEL_CERRADO,
            TUNEL_FALLIDO,
        ],
    ),
    (
        "huellas",
        &[HUELLA_ACEPTADA, HUELLA_SUSTITUIDA, HUELLA_SINCRONIZADA],
    ),
    (
        "claves",
        &[
            CLAVE_GENERADA,
            CLAVE_IMPORTADA,
            CLAVE_BORRADA,
            REFERENCIA_REVOCADA,
        ],
    ),
    ("importación", &[IMPORTACION, EXPORTACION]),
    (
        "inventario",
        &[
            INVENTARIO_IMPORTADO,
            INVENTARIO_CONFLICTO,
            INVENTARIO_EQUIPO_QUITADO,
            INVENTARIO_CLAVE_CAMBIADA,
            INVENTARIO_SINC_ACTIVADA,
            INVENTARIO_SINC_DESACTIVADA,
            INVENTARIO_SINC_ERROR,
        ],
    ),
    ("sondeos", &[SONDEO_FALLIDO, SONDEO_RECUPERADO]),
    (
        "archivos",
        &[
            TRANSFERENCIA,
            BORRADO_REMOTO,
            SINCRONIZACION,
            PERMISOS_CAMBIADOS,
        ],
    ),
    (
        "snippets",
        &[
            SNIPPET_EJECUTADO,
            DELIBERACION_APROBADA,
            DELIBERACION_FORZADA,
            DELIBERACION_CANCELADA,
        ],
    ),
    ("servicios", &[SERVICIO_ACCION]),
    (
        "agentes",
        &[
            AGENTE_CREADO,
            AGENTE_CLAVE_CAMBIADA,
            AGENTE_RETIRADO,
            PERMISO_AGENTE_DADO,
            PERMISO_AGENTE_RENOVADO,
            PERMISO_AGENTE_RETIRADO,
            AGENTES_CORTADOS,
            AGENTE_ACCION,
            AGENTE_CLAVE_RECHAZADA,
            CLAVE_AGENTES_CREADA,
            CLAVE_AGENTES_CAMBIADA,
            MODO_AGENTES_DADO,
            MODO_AGENTES_RENOVADO,
            MODO_AGENTES_QUITADO,
            AGENTES_MIGRADOS,
            AGENTE_LIBRE_FOTO,
            AGENTE_LIBRE_CERRADO,
            SUDO_RETENCION_LIBERADA,
            MARCA_SUDO_RESPETADA,
        ],
    ),
];

#[derive(Debug, Clone, Default)]
pub struct FiltroRegistro {
    pub texto: String,
    pub tipos: Vec<&'static str>,
}

impl FiltroRegistro {
    pub fn indice_tipo(&self) -> usize {
        FILTROS
            .iter()
            .position(|(_, tipos)| *tipos == self.tipos.as_slice())
            .unwrap_or(0)
    }

    pub fn etiqueta_tipo(&self) -> &'static str {
        FILTROS[self.indice_tipo()].0
    }

    pub fn ciclo_tipo(&mut self) {
        let siguiente = (self.indice_tipo() + 1) % FILTROS.len();
        self.tipos = FILTROS[siguiente].1.to_vec();
    }
}

/// Única puerta de escritura en `REGISTRO`. Las filas nunca se editan: solo se
/// purgan por antigüedad.
pub fn anotar(
    conexion: &Connection,
    tipo: &str,
    host_id: Option<i64>,
    identidad_id: Option<i64>,
    detalle: &str,
    resultado: ResultadoRegistro,
) -> Result<()> {
    if !TIPOS.contains(&tipo) {
        anyhow::bail!("tipo de registro desconocido: «{tipo}»");
    }
    conexion
        .execute(
            "INSERT INTO REGISTRO (fecha, tipo, host_id, identidad_id, detalle, resultado)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            rusqlite::params![
                fecha_ahora(),
                tipo,
                host_id,
                identidad_id,
                detalle,
                resultado.como_texto(),
            ],
        )
        .context("escribiendo en REGISTRO")?;
    Ok(())
}

#[derive(Debug, Serialize)]
pub struct FilaExportada {
    pub fecha: String,
    pub tipo: String,
    pub host: String,
    pub identidad: String,
    pub resultado: String,
    pub detalle: String,
}

pub fn filas_exportables(entradas: &[EntradaRegistro]) -> Vec<FilaExportada> {
    entradas
        .iter()
        .map(|entrada| FilaExportada {
            fecha: entrada.fecha.clone(),
            tipo: entrada.tipo.clone(),
            host: entrada
                .host_nombre
                .clone()
                .unwrap_or_else(|| "—".to_string()),
            identidad: entrada
                .identidad_alias
                .clone()
                .unwrap_or_else(|| "—".to_string()),
            resultado: entrada.resultado.como_texto().to_string(),
            detalle: entrada.detalle.clone(),
        })
        .collect()
}

/// Exporta las entradas a CSV con permisos 600.
pub fn exportar_csv(ruta: &Path, entradas: &[EntradaRegistro]) -> Result<usize> {
    let filas = filas_exportables(entradas);
    let mut escritor = csv::Writer::from_writer(Vec::new());
    for fila in &filas {
        escritor.serialize(fila)?;
    }
    let contenido = escritor
        .into_inner()
        .map_err(|error| anyhow::anyhow!("serializando CSV: {error}"))?;
    escribir_atomico(ruta, &contenido, 0o600)?;
    Ok(filas.len())
}

/// Exporta las entradas a JSON con permisos 600.
pub fn exportar_json(ruta: &Path, entradas: &[EntradaRegistro]) -> Result<usize> {
    let filas = filas_exportables(entradas);
    let contenido = serde_json::to_vec_pretty(&filas)?;
    escribir_atomico(ruta, &contenido, 0o600)?;
    Ok(filas.len())
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_filtro_rapido_cicla_por_todos_los_grupos() {
        let mut filtro = FiltroRegistro::default();
        assert_eq!(filtro.etiqueta_tipo(), "todos");
        for etiqueta in [
            "conexiones",
            "huellas",
            "claves",
            "importación",
            "inventario",
            "sondeos",
            "archivos",
            "snippets",
            "servicios",
            "agentes",
            "todos",
        ] {
            filtro.ciclo_tipo();
            assert_eq!(filtro.etiqueta_tipo(), etiqueta);
        }
    }

    #[test]
    fn los_tipos_de_la_fase_18_estan_admitidos_y_en_su_filtro() {
        let nuevos = [
            (AGENTE_CREADO, "agente_creado"),
            (AGENTE_CLAVE_CAMBIADA, "agente_clave_cambiada"),
            (AGENTE_RETIRADO, "agente_retirado"),
            (PERMISO_AGENTE_DADO, "permiso_agente_dado"),
            (PERMISO_AGENTE_RENOVADO, "permiso_agente_renovado"),
            (PERMISO_AGENTE_RETIRADO, "permiso_agente_retirado"),
            (AGENTES_CORTADOS, "agentes_cortados"),
            (AGENTE_ACCION, "agente_accion"),
            (AGENTE_CLAVE_RECHAZADA, "agente_clave_rechazada"),
        ];
        let filtro_agentes = FILTROS
            .iter()
            .find(|(nombre, _)| *nombre == "agentes")
            .map(|(_, tipos)| *tipos)
            .expect("el filtro «agentes» existe");
        // Desde la Fase 18b ya no se anotan los de fichas y permisos, pero hay
        // filas viejas con ellos: siguen admitidos y en su filtro.
        for (constante, texto) in nuevos {
            assert_eq!(constante, texto);
            assert!(TIPOS.contains(&constante), "{texto} no está en TIPOS");
            assert!(filtro_agentes.contains(&constante), "{texto} sin filtro");
        }
    }

    #[test]
    fn los_tipos_de_la_fase_18b_estan_admitidos_y_en_el_filtro_de_agentes() {
        let nuevos = [
            (CLAVE_AGENTES_CREADA, "clave_agentes_creada"),
            (CLAVE_AGENTES_CAMBIADA, "clave_agentes_cambiada"),
            (MODO_AGENTES_DADO, "modo_agentes_dado"),
            (MODO_AGENTES_RENOVADO, "modo_agentes_renovado"),
            (MODO_AGENTES_QUITADO, "modo_agentes_quitado"),
            (AGENTES_MIGRADOS, "agentes_migrados"),
            (AGENTE_LIBRE_FOTO, "agente_libre_foto"),
            (AGENTE_LIBRE_CERRADO, "agente_libre_cerrado"),
            (SUDO_RETENCION_LIBERADA, "sudo_retencion_liberada"),
            (MARCA_SUDO_RESPETADA, "marca_sudo_respetada"),
        ];
        assert_eq!(
            TIPOS.len(),
            78,
            "65 de antes, los ocho de la 18b, uno de la 18c, uno de la 25 y clave_borrada de la 26"
        );
        let filtro_agentes = FILTROS
            .iter()
            .find(|(nombre, _)| *nombre == "agentes")
            .map(|(_, tipos)| *tipos)
            .expect("el filtro «agentes» existe");
        assert_eq!(
            filtro_agentes.len(),
            19,
            "los nueve de la F18, los ocho de la 18b, uno de la 18c y uno de la 25"
        );
        for (constante, texto) in nuevos {
            assert_eq!(constante, texto);
            assert!(TIPOS.contains(&constante), "{texto} no está en TIPOS");
            assert!(filtro_agentes.contains(&constante), "{texto} sin filtro");
        }
    }

    #[test]
    fn los_tipos_no_se_repiten_y_cada_filtro_solo_usa_tipos_admitidos() {
        let mut todos: Vec<&str> = TIPOS.to_vec();
        todos.sort_unstable();
        let total = todos.len();
        todos.dedup();
        assert_eq!(todos.len(), total, "hay tipos repetidos");
        for (nombre, tipos) in FILTROS {
            for tipo in tipos {
                assert!(TIPOS.contains(tipo), "el filtro {nombre} usa {tipo}");
            }
        }
    }
}
