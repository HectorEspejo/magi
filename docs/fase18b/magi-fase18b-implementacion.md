# MAGI - Fase 18b: Agentes, Segunda Vuelta - Informe de implementación

> Documento vivo: se actualiza en cada sesión, nunca se regenera desde cero.
> **Estado al 18 de diciembre de 2026: Sprint 0 (el cierre de la F18) hecho; los sprints 1 a 3 de la 18b, sin empezar.** Checklist de la 18b: 0 / 82 (el cierre cuenta en el de la F18, que queda en 105 / 106).

## 1. Resumen de lo implementado

### Paso previo — La entrega (18 dic 2026)

- Rama `fase18b` desde `main` (con la F18 fusionada, PR #24, `c1148bf`).
- `docs/fase18b/`: informe, checklist y prompt de la 18b, el `CLAUDE.md` de la entrega y el maestro. A `docs/fase18/` pasan el informe v1.2 de la F18, su checklist v1.1 (con el bloque «Cierre») y su prompt de reanudación. `docs/magi-maestro.md` es el maestro de la entrega.
- El `CLAUDE.md` de la raíz ya llevaba los cambios de la entrega (es idéntico al de `docs/fase18b/`); `AGENTS.md` queda igual que él (`77bbe28`).

### Sprint 0 — Cierre de la F18 (18 dic 2026)

Las 15 funcionalidades del bloque «Cierre» del checklist de la F18 (D502-D506), con su revisión adversarial corta y sus correcciones. Se marcan en `docs/fase18/magi-fase18-checklist.md` (105 / 106) y el detalle está en la sección «Cierre» de cada apartado de `docs/fase18/magi-fase18-implementacion.md` (D509). Commits: `cbbb0b5` (contrato), `7967c90` (primera oleada), `9b3baa0` (`p521` por RUSTSEC-2026-0662), `3387c42` (contrato), `b3bc838` (segunda oleada), `49158c5` (contrato de las correcciones) y el de las correcciones.

## 2. Desviaciones respecto a la especificación

Del Sprint 0: D-72 a D-83 del informe de implementación de la F18.

## 3. Estructura de archivos creada/modificada

Del Sprint 0: ver el informe de implementación de la F18, §3 («Cierre»).

## 4. Decisiones técnicas tomadas durante el desarrollo

- **Método (ultracode):** cada sprint empieza con un contrato compilable (marcas `CONTRATO-S<n>-*` y `LEGADO-S<n>`), sigue con oleadas de 3 o 4 agentes sobre ficheros disjuntos que no hacen commits, y termina con una revisión adversarial de solo lectura (pruebas temporales `tests/zz_rev_*.rs` que se borran, con un `CARGO_TARGET_DIR` aparte para no bloquear otras compilaciones) y una oleada de correcciones con regresión. Yo verifico (`fmt`, `clippy`, `deny`, `shellcheck`, las suites y la completa al cerrar) y hago los commits, sin firma.
- **CI temprana (decisión de Hector, 18 dic 2026):** la rama se sube y se abre una PR en borrador al cerrar el Sprint 0, y se vuelve a subir al cerrar cada sprint.
- **Decisiones de Hector para los sprints 2 y 3 (18 dic 2026):** un host con bloqueo pero con sudo NOPASSWD sale **amarillo y marcado** en PREPARADO, con el aviso «sudo sin contraseña: el bloqueo frena sudo en las órdenes, no lo que deje en el arranque» (una orden libre puede escribir en `~/.ssh/rc` o `~/.bashrc`, que se ejecutan en cada `exec` antes que `setpriv`), y se documenta en `seguridad.md` junto a R228; y, al caducar o quitarse una vía libre (no con `X`), lo que ya corre termina dentro de su plazo y la foto de después espera.

## 5. Funcionalidades del checklist completadas

Ninguna todavía (el Sprint 0 se marca en el checklist de la F18).

## 6. Pendientes y bloqueos

- Sprints 1 (modos y una clave), 2 (vía libre) y 3 (la pestaña y el cierre), con la revisión adversarial de cierre.
- `dash` no está instalado en el equipo de desarrollo (BusyBox sí, en `/usr/lib/initcpio/busybox`): hace falta para probar `agentes.sh` con `dash` en el Sprint 2.
- Del desarrollador: el guion de validación con Claude Code real (§11 del informe) y publicar la 1.7.0.

## 7. Ejecución y pruebas

```
TZ=UTC cargo test --workspace --locked --no-fail-fast
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo fmt --all --check
cargo deny check
shellcheck crates/magi-nucleo/scripts/*.sh scripts/*.sh tests/fijos/terminal/tmux
shellcheck -s dash crates/magi-nucleo/scripts/agentes.sh crates/magi-nucleo/scripts/terminal_enganche.sh
```

Si `/tmp` se llena, `TMPDIR="$HOME/.cache/tmp"`. Las pruebas del Sprint 0 están en el informe de implementación de la F18, §7.
