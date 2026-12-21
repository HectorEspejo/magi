# MAGI - Checklist Fase 18c: Cierre de la Vía Libre

> La 18c sale como 1.7.1 (la `v1.7.0` se etiquetó el 19 dic con la 18b). Sin migración: protocolo v13, puerta v2 y los mismos 26 códigos de error.

## Servicios durante la vía libre
- [x] Con vía libre en el host (abierta, suspendida o cerrándose) o con la contraseña retenida, las lecturas de Servicios (`listar`, `consumo`, `detalle` y `logs` de `servicios.sh`) corren con el bloqueo con el que se preparó el host, y las cortas, con el turno de lectura de su cerrojo de sudo; sin bloqueo conocido, el host se prepara antes
  - AC: Dado un `docker-compose` falso en `~/.docker/cli-plugins` que ejecuta `sudo -n id -u`, con vía libre en web-01, cuando se abre Servicios en web-01, entonces el plugin corre pero su `sudo` falla y no sale el uid de root
- [x] Lo que manda una contraseña de sudo por Servicios (acciones y lecturas con sudo, y `ComprobarSudo`) toma el cerrojo de sudo del host de escritura, desde la última comprobación de la retención hasta que acaba la suborden
  - AC: Dada una orden libre en marcha en web-01, cuando se lanza desde `F9` una acción con sudo, entonces espera a que acabe (60 s como mucho) o da «ocupado», y nunca corren a la vez
- [x] La foto mira la configuración de Docker del usuario (`config.json`, `cli-plugins/` y `contexts/meta/` de `$DOCKER_CONFIG` o `~/.docker`) en el grupo C, también en la foto rápida
  - AC: Dado un plugin nuevo en `~/.docker/cli-plugins` al acabar la vía libre, cuando llega el resumen, entonces sale en rojo en lo programado y la contraseña queda retenida

## Retención de la contraseña
- [x] Cada host retenido tiene su fichero `agentes/retenida-<host>.tsv` (600, carpeta 700) en la carpeta de estado, con sus retenciones (base, desde cuándo cuentan los procesos, procesos aceptados, ptrace y motivo) y nunca la contraseña; se reescribe con un temporal y `rename`, y se borra al liberar la última
- [x] Al arrancar, el servidor lee las retenciones como entrada no fiable (nombre carácter a carácter, `lstat`, del usuario, 600, `O_NOFOLLOW` y tope) y siguen reteniendo igual que antes del reinicio; un fichero malo con el nombre de un host del inventario deja ese host retenido sin base
  - AC: Dada una vía libre que cerró con un proceso vivo y el servidor reiniciado, cuando se pide en `F9` una acción con sudo en ese host, entonces la contraseña no sale y se ve «sudo retenido»
- [x] Diálogo SUDO RETENIDO (`L` en Servicios, `l` en la vista Agentes y en el panel): el motivo y lo que cambió desde la foto de antes, con una foto rápida con procesos tomada en el momento bajo el cerrojo; `Ctrl+K` libera la retención solo tras verlo entero, y un aviso limpio sin ptrace la libera solo
  - AC: Dado web-01 retenido, cuando se pulsa `Ctrl+K` antes de ver el aviso entero, entonces no se libera; visto entero, se libera, se borra su fichero y REGISTRO anota `sudo_retencion_liberada` con el motivo, los cambios y el porqué
- [x] Si el aviso cambia entre pintarlo y liberar (`aviso_n`), la retención sigue y el diálogo recibe el aviso nuevo; si el host no responde, el diálogo lo dice y se puede liberar igual, y REGISTRO lo anota con `sin_respuesta`
- [x] La vista Agentes (en MODOS), el panel de la pestaña y `magi agentes [--json]` enseñan los hosts con sudo retenido, con el motivo y desde cuándo; Servicios dice «sudo retenido · L para ver y liberar» en lugar de devolver el motivo como error

## ptrace abierto
- [x] `preparar_libre` da `ptrace <valor>` a partir de `/proc/sys/kernel/yama/ptrace_scope`: 0, sin Yama o ilegible es «ptrace abierto»; 1, 2 o 3, cerrado; fuera de Linux, no aplica
- [x] Un host con ptrace abierto sale amarillo y marcado en PREPARADO (un amarillo o un rojo siguen en su clase, con la línea añadida), con «ptrace abierto: con vía libre, el agente puede colarse en otros procesos tuyos de este host» y cómo cerrarlo (`kernel.yama.ptrace_scope=1`)
  - AC: Dado db-03 con `ptrace_scope` 0 y lo demás en verde, cuando se prepara, entonces sale amarillo y marcado, con la línea de ptrace
- [x] En un host con ptrace abierto en el que la vía libre hizo algo, la contraseña queda retenida al cerrar aunque el cierre salga limpio, y una foto rápida limpia no la libera: solo la persona, con el aviso a la vista
  - AC: Dada una vía libre que ejecutó una orden en db-03 (ptrace abierto) y cerró limpia, cuando se pide sudo desde `F9`, entonces se ve «sudo retenido» y SUDO RETENIDO trae la línea de ptrace
- [x] Durante la vía libre, la aprobación de sudo en un host con ptrace abierto lleva la línea «ptrace abierto en este host: una orden libre puede leer esta contraseña»

## Shells y conexiones
- [x] Si un script de MAGI falla con la salida de error de csh o tcsh, MAGI mira por SFTP el shell del usuario en `/etc/passwd` y, si es csh o tcsh (o no se puede leer), lo dice claro en PREPARADO, Servicios y Flota, y al agente con `fallo_remoto`
  - AC: Dado un host con tcsh como shell de acceso, cuando se prepara la vía libre, entonces sale sin respuesta y sin marcar, con «el shell de acceso es tcsh: MAGI necesita sh, bash, dash, zsh o fish»
- [x] Al cambiar los datos de conexión de un host, el pool aparta las conexiones hechas con los datos viejos: lo que ya las usa sigue con ellas, pero ninguna operación nueva las toma

## Foto, modos y vigilante
- [x] «y N más» de los procesos lleva una huella de los que no se enseñan (SHA-256 o, sin él, `cksum`): si cambia, cuenta como cambio aunque el total no crezca
- [x] En macOS, el hogar de la foto sale de `dscl` y no del entorno
- [x] Una fila de MODOS_AGENTES con `creado_en` más de 1 min en el futuro no concede nada, y la vista y `magi agentes` la marcan «no vale: empieza en el futuro»
- [x] El vigilante de `agentes.sh` duerme a tramos de 1 s en primer plano: un `TERM` nunca deja un `sleep` vivo todo el plazo

## API: protocolo cliente ⇄ servidor (v13)
- [x] `VERSION_PROTOCOLO` 13: `RetencionesSudo{lista}`, del servidor a las ventanas, con host, motivo, desde y ptrace
- [x] `PedirAvisoRetencion{host}` → `AvisoRetencion{host, aviso_n, motivo, lineas, sin_respuesta}` y `LiberarRetencion{host, aviso_n}` → `RetencionLiberada{host}`
- [x] `LibrePreparado` con `ptrace` por host (abierto, cerrado o no aplica) y `shell_no_soportado` en `error`, y `ResumenLibre` con `retenida` y `ptrace` por host

## Calidad, pruebas y publicación
- [x] Pruebas de integración (`agentes_retencion` y `servicios_e2e`): Servicios con vía libre y con retención (plugin falso y cerrojo), retención tras reiniciar, liberar con el aviso cambiado y sin respuesta, ptrace con el gancho de depuración, csh y tcsh, el pool tras editar un host y una conexión con la clave vieja que no recibe `PideLlavero`
- [x] Pruebas de punta a punta de sudo parcial (D-88) y de una carpeta del sistema escribible (D-93), y de caja de las líneas del `exec` con fish y zsh en la CI
- [x] Pruebas de interfaz e instantáneas (40×12, 80×24 y 200×60) del diálogo SUDO RETENIDO, la línea de ptrace en PREPARADO y «sudo retenido» en Servicios, en la vista y en el panel
- [x] Manual (`seguridad.md` con ptrace, la retención, Servicios y lo que no cubre; `agentes.md`; `servicios.md`; `atajos.md`; `estado.md`) y CHANGELOG `[1.7.1]` con su resumen en inglés
- [x] Revisión adversarial de cierre de la 18c con su informe (`docs/fase18c/magi-fase18c-revision-adversarial.md`), centrada en la retención, Servicios y ptrace

## Pasos del desarrollador
- [ ] Guion de validación de la 18c con Claude Code real en Linux (los 7 pasos del informe, §11) y, si no se pasó, el de la 18b
- [ ] Publicar la 1.7.1 (etiqueta y release; antes, la fecha del CHANGELOG, `FECHA_DE_VERSION`, la DA2 `10701` y `assets/`)

---

**Progreso Fase 18c:** 26 / 28 funcionalidades

**Total MAGI (Fases 1-18, 9b, 9c, 18b y 18c):** 1643 / 1736 funcionalidades
