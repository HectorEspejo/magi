//! Limpiezas remotas pendientes (cierre de la Fase 18, D505).
//!
//! Las guardas que limpian en su `Drop` (el temporal de una escritura de agente,
//! un canal `exec` de la puerta, una conexión tomada sin soltar) no pueden
//! esperar a la red: lanzan su limpieza en una tarea. Antes nadie esperaba esas
//! tareas y el apagado cerraba las conexiones y salía con ellas a medias: una
//! escritura aprobada que estaba subiendo su temporal (con el contenido) podía
//! dejarlo en el host. Ahora se lanzan por este rastreador, y `apagar_limpio`
//! las espera como mucho [`PLAZO_LIMPIEZAS`] **antes** de vaciar el pool y de
//! cerrar los canales SFTP, que son los que necesitan.
//!
//! Además de las tareas, cuenta lo que aún no se ha lanzado pero habrá que
//! limpiar ([`Pendiente`]): un temporal subido al host mientras su escritura
//! sigue viva. Así el apagado no depende de que el trabajo cancelado suelte
//! su guarda antes de mirar.
//!
//! Es del proceso y no de cada servidor: las guardas solo conocen su canal o su
//! sesión SFTP, no el estado del servidor, y en producción hay un servidor por
//! proceso. En las pruebas, que levantan varios en un mismo proceso, un apagado
//! puede esperar también (con el mismo tope) a las limpiezas de otro.

use std::future::Future;
use std::sync::LazyLock;
use std::time::Duration;

use tokio::task::JoinHandle;
use tokio_util::task::task_tracker::TaskTrackerToken;
use tokio_util::task::TaskTracker;

/// Lo más que el apagado espera a las limpiezas pendientes.
pub(super) const PLAZO_LIMPIEZAS: Duration = Duration::from_secs(2);

/// Lo que se deja al trabajo recién cancelado para que suelte sus guardas antes
/// de mirar qué queda pendiente.
const INSTANTE: Duration = Duration::from_millis(100);

static RASTREADOR: LazyLock<TaskTracker> = LazyLock::new(TaskTracker::new);

/// Algo que habrá que limpiar en el host y que el apagado espera mientras
/// exista: se suelta (con `drop`) cuando ya no queda nada que limpiar o cuando
/// la limpieza, que se la lleva, termina.
pub(super) struct Pendiente {
    _ficha: TaskTrackerToken,
}

/// Apunta una limpieza que aún no se ha lanzado.
pub(super) fn apuntar() -> Pendiente {
    Pendiente {
        _ficha: RASTREADOR.token(),
    }
}

/// Lanza una limpieza en el runtime en curso, contada hasta que termine (o
/// hasta que el runtime la suelte). Sin runtime (un `Drop` fuera de tokio) no
/// hace nada y devuelve `false`.
pub(super) fn lanzar<F>(limpieza: F) -> bool
where
    F: Future<Output = ()> + Send + 'static,
{
    lanzar_en(&RASTREADOR, limpieza)
}

fn lanzar_en<F>(rastreador: &TaskTracker, limpieza: F) -> bool
where
    F: Future<Output = ()> + Send + 'static,
{
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return false;
    };
    runtime.spawn(rastreador.track_future(limpieza));
    true
}

/// Lanza en el runtime en curso un trabajo remoto que no debe cortarse a medias
/// (la sustitución de un fichero) y devuelve su `JoinHandle`: el apagado
/// también lo espera.
pub(super) fn lanzar_trabajo<F>(trabajo: F) -> JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    tokio::spawn(RASTREADOR.track_future(trabajo))
}

/// Al apagar: deja un instante para que el trabajo recién cancelado suelte sus
/// guardas y espera a las limpiezas pendientes, como mucho `plazo` en total.
/// Devuelve si terminaron todas. El rastreador queda cerrado (en un proceso con
/// un solo servidor no se vuelve a abrir), pero sigue contando lo que se lance
/// después.
pub(super) async fn esperar(plazo: Duration) -> bool {
    esperar_en(&RASTREADOR, plazo).await
}

async fn esperar_en(rastreador: &TaskTracker, plazo: Duration) -> bool {
    let instante = INSTANTE.min(plazo);
    tokio::time::sleep(instante).await;
    rastreador.close();
    tokio::time::timeout(plazo - instante, rastreador.wait())
        .await
        .is_ok()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Lo apuntado y lo lanzado cuenta hasta que se suelta o termina; lo que no
    /// termina no alarga la espera más allá del plazo. Con un rastreador propio:
    /// el del proceso lo comparten las demás pruebas.
    #[tokio::test]
    async fn la_espera_cuenta_lo_apuntado_y_lo_lanzado_con_tope() {
        let rastreador = TaskTracker::new();
        let ficha = rastreador.token();
        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        assert!(lanzar_en(&rastreador, async move {
            let _ = rx.await;
        }));
        assert_eq!(rastreador.len(), 2);
        drop(ficha);
        assert_eq!(rastreador.len(), 1);
        // Lo lanzado sigue contando: la espera agota su plazo, y no más.
        let inicio = std::time::Instant::now();
        assert!(!esperar_en(&rastreador, Duration::from_millis(300)).await);
        let tardado = inicio.elapsed();
        assert!(tardado >= Duration::from_millis(300), "{tardado:?}");
        assert!(tardado < Duration::from_secs(2), "{tardado:?}");
        // Cuando termina, la espera acaba enseguida.
        tx.send(()).unwrap();
        let inicio = std::time::Instant::now();
        assert!(esperar_en(&rastreador, Duration::from_secs(5)).await);
        assert!(inicio.elapsed() < Duration::from_secs(1));
        assert!(rastreador.is_empty());
    }

    /// Una limpieza lanzada con el rastreador ya cerrado (tras el primer
    /// apagado) también cuenta.
    #[tokio::test]
    async fn lo_lanzado_tras_cerrar_tambien_se_espera() {
        let rastreador = TaskTracker::new();
        rastreador.close();
        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        assert!(lanzar_en(&rastreador, async move {
            let _ = rx.await;
        }));
        assert!(!esperar_en(&rastreador, Duration::from_millis(200)).await);
        tx.send(()).unwrap();
        assert!(esperar_en(&rastreador, Duration::from_secs(5)).await);
    }

    #[test]
    fn sin_runtime_no_se_lanza_nada() {
        assert!(!lanzar_en(&TaskTracker::new(), async {}));
    }

    #[tokio::test]
    async fn el_trabajo_lanzado_devuelve_su_resultado() {
        assert_eq!(lanzar_trabajo(async { 7 }).await.unwrap(), 7);
    }
}
