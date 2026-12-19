//! `ejecutar` libre y con sudo (informe de la Fase 18, §5.1 y §7.8).
//!
//! - **Orden en texto, sin sudo** (en *con aprobación*): se ejecuta con el mismo
//!   script de las órdenes de lectura (`puerta_exec::ejecutar_texto`) pero con
//!   el plazo del agente y tras la aprobación de la persona. Con vía libre
//!   (Fase 18b, §7.5), sin aprobación y con el bloqueo de sudo del host fijado
//!   en el plan (`puerta_exec::ejecutar_libre_texto`): la orden no puede subir
//!   privilegios, y si el bloqueo ya no está no se ejecuta nada.
//! - **`argv` sin sudo**: la lista de argumentos se escapa con `shell-escape` y
//!   se ejecuta como la orden en texto equivalente.
//! - **`argv` con sudo**: MAGI arma `sudo -n -- <orden> <argumentos>`, orden a
//!   orden y **nunca `sudo sh -c`**, con el plazo por fuera (`timeout` o, con
//!   contraseña, el vigilante del script), `LC_ALL=C` y la **entrada estándar de
//!   la orden en `/dev/null`** (todo dentro de `agentes.sh ejecutar_sudo`, que
//!   recibe los argumentos como argumentos y nunca los une en un texto para un
//!   shell). Si hace falta contraseña, la lee un `sudo -S -v` que autentica
//!   antes, en el mismo proceso que luego lanza la orden: la orden nunca ve la
//!   tubería de la contraseña, ni aunque sudo no la lea (una regla NOPASSWD, una
//!   credencial vigente), y esa tubería solo la tiene abierta el propio sudo
//!   (ni la shell, ni un subshell, ni un `timeout`). Si el host no deja
//!   reutilizar esa credencial (`timestamp_timeout=0`), no se ejecuta nada y se
//!   dice. La persona ve la orden entera con `sudo -- ` delante y los
//!   argumentos escapados como se ejecutarán. Con `orden` en texto y sudo,
//!   error de uso.
//!
//! Antes de dejar la petición pendiente, `preparar` prueba `sudo -n true` en el
//! host (con plazo corto) para fijar [`NecesidadSudo`]: `SinClave` si vale,
//! `ConClave` si hace falta contraseña (la da la persona al aprobar, dentro de
//! `ResolverPeticionAgente`). Un host sin sudo falla ahí, con su código.
//!
//! La contraseña llega a `ejecutar` por valor (`Secreto`, en `Zeroizing`), va al
//! host SOLO por la entrada estándar del `exec`, **después** de que el script
//! escriba su marca `MAGI-LISTO` (no viaja con él: ver `puerta_exec`), y se suelta
//! al terminar en todas las ramas (también si la petición se corta). Una
//! contraseña que sudo rechaza se prueba una sola vez y no ejecuta nada.

use std::time::Duration;

use shell_escape::unix::escape;
use tokio_util::sync::CancellationToken;

use crate::agentes::herramientas::{ErrorPuerta, PeticionRemota, RespuestaHerramienta};
use crate::agentes::peticiones::{DetallePeticionAgente, NecesidadSudo};
use crate::agentes::protocolo::CodigoError;
use crate::protocolo::Secreto;

use super::puerta_acciones::{PeticionPreparada, PlanOrden, PlanPeticion, Solicitud};
use super::puerta_exec::{ejecutar_con_sudo, ejecutar_libre_texto, ejecutar_texto, probar_sudo};
use super::puerta_herramientas::Estado;

/// Argumentos de `argv` como mucho (lo mismo que valida la puerta).
const MAX_ARGV: usize = 64;

/// Tope de la orden entera (texto o suma de los argumentos), en bytes.
const MAX_ORDEN_BYTES: usize = 16 * 1024;

/// Lo que se espera de más, sobre el plazo de la orden, antes de dar la
/// herramienta por colgada: la prueba de la contraseña, el arranque y la red.
const MARGEN_TOPE_DURO: Duration = Duration::from_secs(120);

fn peticion_no_valida() -> ErrorPuerta {
    ErrorPuerta::nuevo(CodigoError::PeticionInvalida, "Petición no válida.")
}

fn de_uso(mensaje: &str) -> ErrorPuerta {
    ErrorPuerta::nuevo(CodigoError::PeticionInvalida, mensaje)
}

/// Los argumentos escapados con `shell-escape` y unidos con espacios: así se
/// enseñan a la persona (y así se leería la orden en un shell).
#[must_use]
pub(super) fn escapar_argumentos(argv: &[String]) -> String {
    argv.iter()
        .map(|argumento| escape(argumento.as_str().into()).to_string())
        .collect::<Vec<_>>()
        .join(" ")
}

/// La orden con sudo tal como se enseña: `sudo -- ` y los argumentos escapados.
#[must_use]
pub(super) fn orden_con_sudo(argv: &[String]) -> String {
    format!("sudo -- {}", escapar_argumentos(argv))
}

/// Comprueba los argumentos de una orden con sudo (la puerta ya lo hizo; aquí se
/// repite porque el plan es lo que se ejecuta). El primero es la orden: con un
/// `=` sudo lo leería como una variable de entorno, no como la orden.
fn validar_argv_con_sudo(argv: &[String]) -> Result<(), ErrorPuerta> {
    let total: usize = argv.iter().map(String::len).sum();
    if argv.is_empty()
        || argv.len() > MAX_ARGV
        || total > MAX_ORDEN_BYTES
        || argv.iter().any(|argumento| argumento.contains('\0'))
        || argv.first().is_none_or(String::is_empty)
    {
        return Err(de_uso(
            "«argv» va de 1 a 64 argumentos, de 16 KiB en total, sin NUL y con la orden como primero.",
        ));
    }
    if argv.first().is_some_and(|primero| primero.contains('=')) {
        return Err(de_uso(
            "Con sudo, el primer argumento es la orden y no puede llevar «=» (sudo lo leería como una \
             variable de entorno). Para dar variables usa «env VAR=valor orden…».",
        ));
    }
    Ok(())
}

/// El detalle de una orden libre, sin los datos de la petición (los rellena el
/// ciclo de vida).
fn detalle_de_orden(
    peticion: &PeticionRemota,
    orden: &str,
    plazo: Duration,
    sudo: NecesidadSudo,
) -> DetallePeticionAgente {
    DetallePeticionAgente {
        ruta_real: None,
        peticion: 0,
        agente: String::new(),
        host_id: peticion.host.id,
        host: peticion.host.nombre.clone(),
        herramienta: "ejecutar".to_string(),
        modo: String::new(),
        libre: false,
        sudo_libre: false,
        aviso_arranque: None,
        creada_epoca: 0,
        caduca_epoca: 0,
        sudo,
        orden: Some(orden.to_string()),
        plazo_seg: Some(u32::try_from(plazo.as_secs()).unwrap_or(u32::MAX)),
        ruta: None,
        cabecera: None,
        diff: None,
        bytes_antes: None,
        bytes_despues: None,
        sha256_actual: None,
        objetivo: None,
        accion: None,
        snippet: None,
        comando: None,
        plan: None,
    }
}

/// Prepara una orden libre: fija el plan y enseña la orden entera. Con sudo,
/// prueba antes `sudo -n true` en el host.
pub(super) async fn preparar(
    estado: &Estado,
    peticion: &PeticionRemota,
    solicitud: &Solicitud,
) -> Result<PeticionPreparada, ErrorPuerta> {
    let Solicitud::Ejecutar {
        orden,
        argv,
        sudo,
        plazo,
    } = solicitud
    else {
        return Err(peticion_no_valida());
    };
    let (texto, plan, necesidad) = match (orden, argv, *sudo) {
        // Con sudo, la orden va como lista de argumentos, nunca como texto.
        (_, _, true) if orden.is_some() => {
            return Err(de_uso(
                "Con sudo la orden va como lista de argumentos («argv»), nunca como texto.",
            ));
        }
        (Some(_), Some(_), _) | (None, None, _) => return Err(peticion_no_valida()),
        (Some(texto), None, false) => (
            texto.clone(),
            PlanOrden {
                orden: Some(texto.clone()),
                argv: None,
                sudo: false,
                plazo: *plazo,
                bloqueo: None,
            },
            NecesidadSudo::No,
        ),
        (None, Some(argv), false) => {
            if argv.is_empty() {
                return Err(peticion_no_valida());
            }
            let texto = escapar_argumentos(argv);
            (
                texto.clone(),
                PlanOrden {
                    orden: Some(texto),
                    argv: None,
                    sudo: false,
                    plazo: *plazo,
                    bloqueo: None,
                },
                NecesidadSudo::No,
            )
        }
        (None, Some(argv), true) => {
            validar_argv_con_sudo(argv)?;
            let necesidad = probar_sudo(estado, peticion).await?;
            (
                orden_con_sudo(argv),
                PlanOrden {
                    orden: None,
                    argv: Some(argv.clone()),
                    sudo: true,
                    plazo: *plazo,
                    bloqueo: None,
                },
                necesidad,
            )
        }
        // `orden` con sudo ya salió arriba.
        (Some(_), None, true) => return Err(peticion_no_valida()),
    };
    let detalle = detalle_de_orden(peticion, &texto, *plazo, necesidad);
    Ok(PeticionPreparada {
        plan: PlanPeticion::Orden(plan),
        herramienta: "ejecutar",
        resumen: texto,
        detalle,
        sudo: necesidad,
        deliberacion: None,
    })
}

/// Ejecuta una orden libre aprobada, con plazo y cancelable. Con sudo, la
/// contraseña (si hace falta) llega por valor, va al host por la entrada
/// estándar y se suelta al terminar.
pub(super) async fn ejecutar(
    estado: &Estado,
    peticion: &PeticionRemota,
    plan: &PlanOrden,
    sudo: Option<Secreto>,
    cancelar: &CancellationToken,
) -> Result<RespuestaHerramienta, ErrorPuerta> {
    let tope_duro = plan.plazo + MARGEN_TOPE_DURO;
    let trabajo = async {
        if plan.sudo {
            let Some(argv) = plan.argv.as_deref() else {
                return Err(peticion_no_valida());
            };
            validar_argv_con_sudo(argv)?;
            ejecutar_con_sudo(estado, peticion, argv, plan.plazo, sudo.as_ref()).await
        } else {
            let Some(orden) = plan.orden.as_deref() else {
                return Err(peticion_no_valida());
            };
            match plan.bloqueo {
                // Con vía libre, con el bloqueo de sudo del host (§7.5).
                Some(bloqueo) => {
                    ejecutar_libre_texto(estado, peticion, orden, plan.plazo, bloqueo).await
                }
                None => ejecutar_texto(estado, peticion, orden, plan.plazo).await,
            }
        }
    };
    let resultado = tokio::select! {
        resultado = trabajo => resultado,
        () = cancelar.cancelled() => Err(ErrorPuerta::nuevo(
            CodigoError::Cortada,
            "La persona cortó la petición.",
        )),
        () = tokio::time::sleep(tope_duro) => Err(ErrorPuerta::nuevo(
            CodigoError::PlazoAgotado,
            "La orden pasó su plazo.",
        )),
    };
    // La contraseña se suelta aquí, en todas las ramas (también al cortar).
    drop(sudo);
    resultado
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn lista(argumentos: &[&str]) -> Vec<String> {
        argumentos.iter().map(|a| (*a).to_string()).collect()
    }

    #[test]
    fn los_argumentos_se_escapan_como_se_ejecutaran() {
        assert_eq!(
            escapar_argumentos(&lista(&["systemctl", "restart", "nginx"])),
            "systemctl restart nginx"
        );
        assert_eq!(
            escapar_argumentos(&lista(&["echo", "hola mundo", "a;b", "$(x)", "it's"])),
            "echo 'hola mundo' 'a;b' '$(x)' 'it'\\''s'"
        );
        assert_eq!(escapar_argumentos(&lista(&["echo", ""])), "echo ''");
    }

    #[test]
    fn la_orden_con_sudo_lleva_sudo_y_los_dos_guiones_delante() {
        assert_eq!(
            orden_con_sudo(&lista(&["systemctl", "restart", "nginx"])),
            "sudo -- systemctl restart nginx"
        );
        // Una orden que parece «sudo sh -c» se ve tal cual: no se disfraza.
        assert_eq!(
            orden_con_sudo(&lista(&["sh", "-c", "rm -rf /tmp/x"])),
            "sudo -- sh -c 'rm -rf /tmp/x'"
        );
    }

    #[test]
    fn los_argumentos_con_sudo_se_validan() {
        assert!(validar_argv_con_sudo(&lista(&["ls", "-l"])).is_ok());
        for malos in [
            lista(&[]),
            lista(&[""]),
            lista(&["ls", "a\0b"]),
            lista(&["FOO=bar", "ls"]),
        ] {
            let error = validar_argv_con_sudo(&malos).unwrap_err();
            assert_eq!(error.codigo, CodigoError::PeticionInvalida, "{malos:?}");
        }
        let muchos: Vec<String> = (0..=MAX_ARGV).map(|i| format!("a{i}")).collect();
        assert!(validar_argv_con_sudo(&muchos).is_err());
        let enorme = vec!["x".repeat(MAX_ORDEN_BYTES + 1)];
        assert!(validar_argv_con_sudo(&enorme).is_err());
        // Un «=» fuera del primero no es una variable.
        assert!(validar_argv_con_sudo(&lista(&["env", "FOO=bar", "ls"])).is_ok());
    }
}
