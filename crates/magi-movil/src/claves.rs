//! Claves del móvil (Fase 26): CLAVES_MOVIL y el Firmante del Keystore con
//! varios tipos. La parte privada nunca sale del Keystore: aquí solo se piden
//! públicas, firmas e importaciones PKCS#8 en memoria.

use magi_nucleo::almacen::claves_movil::{self as bd, NuevaClave, TIPO_ECDSA_P256, TIPO_ED25519};
use magi_nucleo::almacen::movil as movil_bd;
use magi_nucleo::almacen::versiones::Tabla;
use magi_nucleo::claves::movil::{leer_clave, ErrorImportacion};
use magi_nucleo::claves::spki::{cambiar_comentario, spki_a_openssh, tipo_y_bits_de_linea};
use magi_nucleo::claves::Firmante;
use magi_nucleo::conexion::huellas::huella;
use magi_nucleo::registro::{self, ResultadoRegistro};
use zeroize::Zeroizing;

use crate::api::{ClaveMovilMovil, ClavePublicaMovil, ErrorNucleo};
use crate::estado::{con_almacen, EstadoNucleo};

fn a_dto(estado: &EstadoNucleo, clave: bd::ClaveMovil) -> ClaveMovilMovil {
    let hosts = con_almacen(estado, {
        let id = clave.id;
        move |almacen| bd::hosts_que_usan(almacen.conexion(), id)
    })
    .ok()
    .and_then(|resultado| resultado.ok())
    .unwrap_or_default();
    ClaveMovilMovil {
        id: u64::try_from(clave.id).unwrap_or(0),
        alias: clave.alias.clone(),
        nombre: clave.nombre.clone(),
        tipo: clave.tipo.clone(),
        bits: clave.bits,
        origen: clave.origen.clone(),
        publica: clave.publica.clone(),
        huella: clave.huella.clone(),
        seguridad: clave.seguridad.clone(),
        por_defecto: clave.por_defecto,
        invalidada: clave.esta_invalidada(),
        creada_en: clave.creada_en,
        ultimo_uso_en: clave.ultimo_uso_en,
        invalidada_en: clave.invalidada_en,
        hosts: hosts.len() as u32,
        hosts_nombres: hosts.into_iter().map(|(_, nombre)| nombre).collect(),
    }
}

/// Registra la clave heredada de la Fase 11 como primera fila de CLAVES_MOVIL
/// («móvil», origen f11, por defecto) la primera vez que arranca la 0.4.0.
pub fn asegurar_clave_legado(estado: &EstadoNucleo) {
    let vacia = con_almacen(estado, |almacen| {
        bd::listar(almacen.conexion()).map(|lista| lista.is_empty())
    })
    .ok()
    .and_then(|resultado| resultado.ok())
    .unwrap_or(false);
    if !vacia {
        return;
    }
    let Ok(publica) = estado.clave_publica() else {
        return;
    };
    let (tipo, bits) = match tipo_y_bits_de_linea(&publica.linea_openssh) {
        Ok(valores) => valores,
        Err(_) => return,
    };
    let alias = estado.firmante.alias_legado();
    let seguridad = if estado.firmante.seguridad(&alias) == "strongbox" {
        bd::SEGURIDAD_STRONGBOX
    } else {
        bd::SEGURIDAD_TEE
    };
    let creada = chrono::Utc::now().timestamp();
    let linea = publica.linea_openssh;
    let huella = publica.huella_sha256;
    let _ = con_almacen(estado, move |almacen| {
        bd::crear(
            almacen.conexion(),
            &NuevaClave {
                alias: &alias,
                nombre: "móvil",
                tipo: &tipo,
                bits,
                origen: bd::ORIGEN_F11,
                publica: &linea,
                huella: &huella,
                seguridad,
                por_defecto: true,
                creada_en: creada,
            },
        )
    });
}

/// Todas las claves del móvil con sus hosts.
pub fn claves_movil(estado: &EstadoNucleo) -> Result<Vec<ClaveMovilMovil>, ErrorNucleo> {
    let claves = con_almacen(estado, |almacen| bd::listar(almacen.conexion()))
        .map_err(|error| ErrorNucleo::General {
            detalle: error.to_string(),
        })?
        .map_err(|error| ErrorNucleo::General {
            detalle: format!("leyendo las claves del móvil: {error:#}"),
        })?;
    Ok(claves
        .into_iter()
        .map(|clave| a_dto(estado, clave))
        .collect())
}

fn comentario_de(nombre: &str) -> String {
    nombre
        .chars()
        .filter(|caracter| !caracter.is_control())
        .take(64)
        .collect()
}

fn anotar_clave(estado: &EstadoNucleo, tipo: &'static str, detalle: String) {
    let _ = estado.escritor.con_almacen(move |almacen| {
        registro::anotar(
            almacen.conexion(),
            tipo,
            None,
            None,
            &detalle,
            ResultadoRegistro::Ok,
        )
    });
}

/// Crea una clave con nombre: Ed25519 si el Keystore lo admite; si no, P-256.
pub fn crear_clave(estado: &EstadoNucleo, nombre: String) -> Result<ClaveMovilMovil, ErrorNucleo> {
    let nombre =
        bd::validar_nombre(&nombre).map_err(|motivo| ErrorNucleo::General { detalle: motivo })?;
    if con_almacen(estado, {
        let nombre = nombre.clone();
        move |almacen| bd::por_nombre(almacen.conexion(), &nombre)
    })
    .map_err(|error| ErrorNucleo::General {
        detalle: error.to_string(),
    })?
    .map_err(|error| ErrorNucleo::General {
        detalle: format!("{error:#}"),
    })?
    .is_some()
    {
        return Err(ErrorNucleo::General {
            detalle: format!("ya existe una clave con el nombre «{nombre}»"),
        });
    }
    let tipo = if estado.firmante.admite_ed25519() {
        TIPO_ED25519
    } else {
        TIPO_ECDSA_P256
    };
    let alias = bd::generar_alias();
    let x509 = estado
        .firmante
        .crear(&alias, tipo)
        .map_err(|detalle| ErrorNucleo::Firmante { detalle })?;
    let linea = spki_a_openssh(&x509, &comentario_de(&nombre))
        .map_err(|detalle| ErrorNucleo::Firmante { detalle })?;
    let (tipo_real, bits) =
        tipo_y_bits_de_linea(&linea).map_err(|detalle| ErrorNucleo::Firmante { detalle })?;
    let publica =
        russh::keys::PublicKey::from_openssh(&linea).map_err(|error| ErrorNucleo::Firmante {
            detalle: error.to_string(),
        })?;
    let huella = huella(&publica);
    let seguridad = if estado.firmante.seguridad(&alias) == "strongbox" {
        bd::SEGURIDAD_STRONGBOX
    } else {
        bd::SEGURIDAD_TEE
    };
    let alias_bd = alias.clone();
    let linea_bd = linea.clone();
    let huella_bd = huella.clone();
    let nombre_bd = nombre.clone();
    let tipo_bd = tipo_real.clone();
    let creada = chrono::Utc::now().timestamp();
    let insertada = con_almacen(estado, move |almacen| {
        bd::crear(
            almacen.conexion(),
            &NuevaClave {
                alias: &alias_bd,
                nombre: &nombre_bd,
                tipo: &tipo_bd,
                bits,
                origen: bd::ORIGEN_CREADA,
                publica: &linea_bd,
                huella: &huella_bd,
                seguridad,
                por_defecto: false,
                creada_en: creada,
            },
        )
    })
    .map_err(|error| ErrorNucleo::General {
        detalle: error.to_string(),
    })?
    .map_err(|error| {
        let _ = estado.firmante.borrar_clave(&alias);
        ErrorNucleo::General {
            detalle: format!("no se pudo guardar la clave: {error:#}"),
        }
    })?;
    anotar_clave(
        estado,
        registro::CLAVE_GENERADA,
        format!("clave «{nombre}» creada ({tipo_real}) · {huella}"),
    );
    Ok(a_dto(estado, insertada))
}

fn nombre_importado_libre(estado: &EstadoNucleo, propuesto: &str) -> Result<String, ErrorNucleo> {
    let base =
        bd::validar_nombre(propuesto).map_err(|motivo| ErrorNucleo::General { detalle: motivo })?;
    let ocupados: Vec<String> = con_almacen(estado, |almacen| bd::listar(almacen.conexion()))
        .map_err(|error| ErrorNucleo::General {
            detalle: error.to_string(),
        })?
        .map_err(|error| ErrorNucleo::General {
            detalle: format!("{error:#}"),
        })?
        .into_iter()
        .map(|clave| clave.nombre)
        .collect();
    if !ocupados.iter().any(|nombre| nombre == &base) {
        return Ok(base);
    }
    for sufijo in 2..1000 {
        let recorte: String = base.chars().take(40 - 5).collect();
        let candidato = format!("{} ({sufijo})", recorte.trim());
        if !ocupados.iter().any(|nombre| nombre == &candidato) {
            return Ok(candidato);
        }
    }
    Err(ErrorNucleo::General {
        detalle: "no se encontró un nombre libre para la clave importada".to_string(),
    })
}

/// Importa una clave OpenSSH o PEM al Keystore. El contenido y la frase se
/// leen una vez y se borran de la memoria; nunca se escriben en disco.
pub fn importar_clave(
    estado: &EstadoNucleo,
    contenido: Vec<u8>,
    frase: Option<String>,
) -> Result<ClaveMovilMovil, ErrorNucleo> {
    let contenido = Zeroizing::new(contenido);
    let frase = Zeroizing::new(frase.unwrap_or_default());
    let texto = std::str::from_utf8(&contenido).map_err(|_| ErrorNucleo::General {
        detalle: "no es una clave privada OpenSSH ni PEM".to_string(),
    })?;
    let frase_opcional = if frase.is_empty() {
        None
    } else {
        Some(frase.as_str())
    };
    let privada = leer_clave(texto, frase_opcional).map_err(|error| match error {
        ErrorImportacion::NecesitaFrase => ErrorNucleo::NecesitaFrase,
        ErrorImportacion::FraseIncorrecta => ErrorNucleo::FraseIncorrecta,
        ErrorImportacion::Invalida(motivo) => ErrorNucleo::General { detalle: motivo },
    })?;
    // Comprobaciones antes de tocar el Keystore.
    if let Some(otra) = con_almacen(estado, {
        let huella = privada.huella.clone();
        move |almacen| bd::por_huella(almacen.conexion(), &huella)
    })
    .map_err(|error| ErrorNucleo::General {
        detalle: error.to_string(),
    })?
    .map_err(|error| ErrorNucleo::General {
        detalle: format!("{error:#}"),
    })? {
        return Err(ErrorNucleo::General {
            detalle: format!("ya está como «{}»", otra.nombre),
        });
    }
    if privada.tipo == TIPO_ED25519 && !estado.firmante.admite_ed25519() {
        return Err(ErrorNucleo::General {
            detalle: "este móvil no guarda claves Ed25519 en el Keystore: crea una nueva o usa RSA o ECDSA"
                .to_string(),
        });
    }
    let nombre =
        nombre_importado_libre(estado, privada.comentario.as_deref().unwrap_or("importada"))?;
    let alias = bd::generar_alias();
    if let Err(detalle) =
        estado
            .firmante
            .importar(&alias, &privada.tipo, &privada.pkcs8, &privada.publica_spki)
    {
        let detalle = if detalle.to_lowercase().contains("no admitid")
            || detalle.to_lowercase().contains("not admitted")
            || detalle.to_lowercase().contains("unsupported")
        {
            format!(
                "este móvil no guarda claves {} en el Keystore: crea una nueva o usa RSA o ECDSA",
                privada.tipo
            )
        } else {
            detalle
        };
        return Err(ErrorNucleo::Firmante { detalle });
    }
    let publica = cambiar_comentario(&privada.publica, &comentario_de(&nombre))
        .unwrap_or_else(|_| privada.publica.clone());
    let seguridad = if estado.firmante.seguridad(&alias) == "strongbox" {
        bd::SEGURIDAD_STRONGBOX
    } else {
        bd::SEGURIDAD_TEE
    };
    let alias_bd = alias.clone();
    let publica_bd = publica.clone();
    let huella_bd = privada.huella.clone();
    let tipo_bd = privada.tipo.clone();
    let bits = privada.bits;
    let nombre_bd = nombre.clone();
    let creada = chrono::Utc::now().timestamp();
    let insertada = con_almacen(estado, move |almacen| {
        bd::crear(
            almacen.conexion(),
            &NuevaClave {
                alias: &alias_bd,
                nombre: &nombre_bd,
                tipo: &tipo_bd,
                bits,
                origen: bd::ORIGEN_IMPORTADA,
                publica: &publica_bd,
                huella: &huella_bd,
                seguridad,
                por_defecto: false,
                creada_en: creada,
            },
        )
    })
    .map_err(|error| ErrorNucleo::General {
        detalle: error.to_string(),
    })?
    .map_err(|error| {
        let _ = estado.firmante.borrar_clave(&alias);
        ErrorNucleo::General {
            detalle: format!("no se pudo guardar la clave importada: {error:#}"),
        }
    })?;
    anotar_clave(
        estado,
        registro::CLAVE_IMPORTADA,
        format!(
            "clave «{nombre}» importada ({}) · {}",
            privada.tipo, privada.huella
        ),
    );
    Ok(a_dto(estado, insertada))
}

pub fn renombrar_clave(
    estado: &EstadoNucleo,
    id: u64,
    nombre: String,
) -> Result<ClaveMovilMovil, ErrorNucleo> {
    let id_i64 = i64::try_from(id).unwrap_or(i64::MAX);
    let clave = con_almacen(estado, move |almacen| {
        bd::por_id(almacen.conexion(), id_i64)
    })
    .map_err(|error| ErrorNucleo::General {
        detalle: error.to_string(),
    })?
    .map_err(|error| ErrorNucleo::General {
        detalle: format!("{error:#}"),
    })?
    .ok_or_else(|| ErrorNucleo::NoEncontrado {
        detalle: format!("la clave {id}"),
    })?;
    let nombre =
        bd::validar_nombre(&nombre).map_err(|motivo| ErrorNucleo::General { detalle: motivo })?;
    if clave.nombre != nombre
        && con_almacen(estado, {
            let nombre = nombre.clone();
            move |almacen| bd::por_nombre(almacen.conexion(), &nombre)
        })
        .map_err(|error| ErrorNucleo::General {
            detalle: error.to_string(),
        })?
        .map_err(|error| ErrorNucleo::General {
            detalle: format!("{error:#}"),
        })?
        .is_some()
    {
        return Err(ErrorNucleo::General {
            detalle: format!("ya existe una clave con el nombre «{nombre}»"),
        });
    }
    let publica = cambiar_comentario(&clave.publica, &comentario_de(&nombre))
        .unwrap_or_else(|_| clave.publica.clone());
    let id_bd = clave.id;
    let nombre_bd = nombre.clone();
    let publica_bd = publica.clone();
    con_almacen(estado, move |almacen| {
        let conexion = almacen.conexion();
        bd::renombrar(conexion, id_bd, &nombre_bd)?;
        bd::fijar_publica(conexion, id_bd, &publica_bd)?;
        bd::por_id(conexion, id_bd)?.ok_or_else(|| anyhow::anyhow!("la clave desapareció"))
    })
    .map_err(|error| ErrorNucleo::General {
        detalle: error.to_string(),
    })?
    .map_err(|error| ErrorNucleo::General {
        detalle: format!("{error:#}"),
    })
    .map(|clave| a_dto(estado, clave))
}

pub fn marcar_por_defecto(estado: &EstadoNucleo, id: u64) -> Result<(), ErrorNucleo> {
    let id_i64 = i64::try_from(id).unwrap_or(i64::MAX);
    con_almacen(estado, move |almacen| {
        bd::marcar_por_defecto(almacen.conexion(), id_i64)
    })
    .map_err(|error| ErrorNucleo::General {
        detalle: error.to_string(),
    })?
    .map_err(|error| ErrorNucleo::General {
        detalle: format!("{error:#}"),
    })
}

pub fn borrar_clave(estado: &EstadoNucleo, id: u64) -> Result<(), ErrorNucleo> {
    let id_i64 = i64::try_from(id).unwrap_or(i64::MAX);
    let clave = con_almacen(estado, move |almacen| {
        bd::por_id(almacen.conexion(), id_i64)
    })
    .map_err(|error| ErrorNucleo::General {
        detalle: error.to_string(),
    })?
    .map_err(|error| ErrorNucleo::General {
        detalle: format!("{error:#}"),
    })?
    .ok_or_else(|| ErrorNucleo::NoEncontrado {
        detalle: format!("la clave {id}"),
    })?;
    if clave.por_defecto {
        return Err(ErrorNucleo::EstadoInvalido {
            detalle: format!(
                "la clave «{}» es la de por defecto: elige otra antes de borrarla",
                clave.nombre
            ),
        });
    }
    estado
        .firmante
        .borrar_clave(&clave.alias)
        .map_err(|detalle| ErrorNucleo::Firmante { detalle })?;
    let nombre = clave.nombre.clone();
    let huella = clave.huella.clone();
    let id_bd = clave.id;
    con_almacen(estado, move |almacen| bd::borrar(almacen.conexion(), id_bd))
        .map_err(|error| ErrorNucleo::General {
            detalle: error.to_string(),
        })?
        .map_err(|error| ErrorNucleo::General {
            detalle: format!("{error:#}"),
        })?;
    anotar_clave(
        estado,
        registro::CLAVE_BORRADA,
        format!("clave «{nombre}» borrada · {huella}"),
    );
    Ok(())
}

/// Pública de una clave del móvil, lista para copiar o compartir.
pub fn publica_de_clave(estado: &EstadoNucleo, id: u64) -> Result<ClavePublicaMovil, ErrorNucleo> {
    let id_i64 = i64::try_from(id).unwrap_or(i64::MAX);
    let clave = con_almacen(estado, move |almacen| {
        bd::por_id(almacen.conexion(), id_i64)
    })
    .map_err(|error| ErrorNucleo::General {
        detalle: error.to_string(),
    })?
    .map_err(|error| ErrorNucleo::General {
        detalle: format!("{error:#}"),
    })?
    .ok_or_else(|| ErrorNucleo::NoEncontrado {
        detalle: format!("la clave {id}"),
    })?;
    Ok(ClavePublicaMovil {
        linea_openssh: clave.publica,
        huella_sha256: clave.huella,
    })
}

/// Elige la clave del móvil de un host (`None` = la de por defecto).
pub fn clave_de_host(
    estado: &EstadoNucleo,
    host_uuid: String,
    clave: Option<String>,
) -> Result<(), ErrorNucleo> {
    let clave_id = match clave {
        Some(uuid) => {
            let clave_id = uuid
                .parse::<u64>()
                .ok()
                .and_then(|id| i64::try_from(id).ok());
            // La API acepta el id numérico como cadena o el nombre de la clave.
            let fila = if let Some(id) = clave_id {
                con_almacen(estado, move |almacen| bd::por_id(almacen.conexion(), id))
            } else {
                con_almacen(estado, {
                    let nombre = uuid.clone();
                    move |almacen| bd::por_nombre(almacen.conexion(), &nombre)
                })
            }
            .map_err(|error| ErrorNucleo::General {
                detalle: error.to_string(),
            })?
            .map_err(|error| ErrorNucleo::General {
                detalle: format!("{error:#}"),
            })?
            .ok_or_else(|| ErrorNucleo::NoEncontrado {
                detalle: format!("la clave {uuid}"),
            })?;
            Some(fila.id)
        }
        None => None,
    };
    con_almacen(estado, move |almacen| {
        let conexion = almacen.conexion();
        let host_id = movil_bd::id_por_uuid(conexion, Tabla::Hosts, &host_uuid)?
            .ok_or_else(|| anyhow::anyhow!("no existe el host {host_uuid}"))?;
        magi_nucleo::almacen::hosts::fijar_clave_movil(conexion, host_id, clave_id)
    })
    .map_err(|error| ErrorNucleo::General {
        detalle: error.to_string(),
    })?
    .map_err(|error| ErrorNucleo::General {
        detalle: format!("{error:#}"),
    })
}

/// Busca una clave por id numérico o por nombre.
pub fn clave_por_id_o_nombre(
    estado: &EstadoNucleo,
    referencia: &str,
) -> Result<bd::ClaveMovil, ErrorNucleo> {
    let referencia = referencia.trim().to_string();
    let referencia_busqueda = referencia.clone();
    let clave = con_almacen(estado, move |almacen| {
        let conexion = almacen.conexion();
        if let Ok(id) = referencia_busqueda.parse::<i64>() {
            if let Some(clave) = bd::por_id(conexion, id)? {
                return Ok(Some(clave));
            }
        }
        bd::por_nombre(conexion, &referencia_busqueda)
    })
    .map_err(|error| ErrorNucleo::General {
        detalle: error.to_string(),
    })?
    .map_err(|error| ErrorNucleo::General {
        detalle: format!("{error:#}"),
    })?
    .ok_or_else(|| ErrorNucleo::NoEncontrado {
        detalle: format!("la clave {referencia}"),
    })?;
    Ok(clave)
}

/// Clave que usa un host: la suya o la de por defecto, si no está invalidada.
pub fn clave_de_host_efectiva(
    estado: &EstadoNucleo,
    host_uuid: &str,
) -> Result<Option<(bd::ClaveMovil, ClavePublicaMovil)>, ErrorNucleo> {
    let uuid = host_uuid.to_string();
    let clave = con_almacen(estado, move |almacen| {
        let conexion = almacen.conexion();
        let host = movil_bd::host_por_uuid(conexion, &uuid)?;
        let elegida = match host.and_then(|host| host.clave_movil_id) {
            Some(id) => bd::por_id(conexion, id)?,
            None => None,
        };
        let clave = match elegida {
            Some(clave) => Some(clave),
            None => bd::por_defecto(conexion)?,
        };
        Ok::<_, anyhow::Error>(clave)
    })
    .map_err(|error| ErrorNucleo::General {
        detalle: error.to_string(),
    })?
    .map_err(|error| ErrorNucleo::General {
        detalle: format!("{error:#}"),
    })?;
    Ok(clave.filter(|clave| !clave.esta_invalidada()).map(|clave| {
        let publica = ClavePublicaMovil {
            linea_openssh: clave.publica.clone(),
            huella_sha256: clave.huella.clone(),
        };
        (clave, publica)
    }))
}

/// Marca una clave como usada para firmar (último uso).
pub fn marcar_uso(estado: &EstadoNucleo, id: i64) {
    let ahora = chrono::Utc::now().timestamp();
    let _ = con_almacen(estado, move |almacen| {
        bd::marcar_uso(almacen.conexion(), id, ahora)
    });
}

/// Marca una clave como invalidada por Android (por su alias o id).
pub fn marcar_invalidada_por_alias(estado: &EstadoNucleo, alias: &str) {
    let alias = alias.to_string();
    let ahora = chrono::Utc::now().timestamp();
    let _ = con_almacen(estado, move |almacen| {
        let conexion = almacen.conexion();
        if let Some(clave) = bd::por_alias(conexion, &alias)? {
            bd::marcar_invalidada(conexion, clave.id, ahora)?;
        }
        Ok::<_, anyhow::Error>(())
    });
}

/// Firma con una clave del móvil, marcando la invalidación si el Keystore la
/// rechaza por haber sido invalidada.
pub fn firmar_con_clave(
    estado: &EstadoNucleo,
    clave: &bd::ClaveMovil,
    algoritmo: &str,
    datos: &[u8],
) -> Result<Vec<u8>, ErrorNucleo> {
    match estado.firmante.firmar_alias(&clave.alias, algoritmo, datos) {
        Ok(firma) => {
            marcar_uso(estado, clave.id);
            Ok(firma)
        }
        Err(detalle) => {
            let minusculas = detalle.to_lowercase();
            if minusculas.contains("invalidada") || minusculas.contains("invalidated") {
                marcar_invalidada_por_alias(estado, &clave.alias);
            }
            Err(ErrorNucleo::Firmante { detalle })
        }
    }
}

/// Construye una ClaveMovil del núcleo para autenticar con la clave indicada.
pub fn clave_para_autenticar(
    estado: &EstadoNucleo,
    clave: &bd::ClaveMovil,
) -> magi_nucleo::conexion::cliente::ClaveMovil {
    magi_nucleo::conexion::cliente::ClaveMovil {
        linea_publica: clave.publica.clone(),
        tipo: clave.tipo.clone(),
        alias: Some(clave.alias.clone()),
        firmante: estado.firmante.clone(),
    }
}

/// IDs de hosts que usan una clave (para avisos de borrado).
pub fn hosts_de_clave(estado: &EstadoNucleo, id: u64) -> Result<Vec<String>, ErrorNucleo> {
    let id_i64 = i64::try_from(id).unwrap_or(i64::MAX);
    let hosts = con_almacen(estado, move |almacen| {
        bd::hosts_que_usan(almacen.conexion(), id_i64)
    })
    .map_err(|error| ErrorNucleo::General {
        detalle: error.to_string(),
    })?
    .map_err(|error| ErrorNucleo::General {
        detalle: format!("{error:#}"),
    })?;
    Ok(hosts.into_iter().map(|(_, nombre)| nombre).collect())
}
