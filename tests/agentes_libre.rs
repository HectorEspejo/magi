//! Pruebas de la vía libre de los agentes (Fase 18b, Sprint 2).
//!
//! Hoy son las de caja de `agentes.sh` (`preparar_libre`, `foto`, `foto_sudo` y
//! `ejecutar_libre`), en `agentes_libre/script.rs`: sin SSH, con el script por
//! la entrada estándar como lo manda MAGI, con sh, bash, dash y el sh de
//! BusyBox, y con binarios falsos en un temporal. Nunca llegan al `sudo` de
//! verdad: ni `RUTA_SISTEMA` ni el `PATH` de las pruebas llevan las carpetas del
//! sistema, solo un directorio propio con enlaces a las órdenes que hacen falta
//! (sin `sudo`, `su`, `doas` ni `pkexec`).
//!
//! Sin la variable `CI`, un shell que falta (en un equipo de escritorio no suelen
//! estar dash ni el binario de BusyBox en el `PATH`) se omite con un aviso; con
//! `CI` puesta (`ci.yml` instala `busybox`; dash viene en Ubuntu), falla.
//! `MAGI_DASH` y `MAGI_BUSYBOX` apuntan a los binarios si no están en el `PATH`
//! (`MAGI_BUSYBOX=/usr/lib/initcpio/busybox` en Arch).
//!
//! La pista T7 del Sprint 2 añade aquí las de integración, con el servidor SSH de
//! prueba.

#[path = "agentes_libre/script.rs"]
mod script;
