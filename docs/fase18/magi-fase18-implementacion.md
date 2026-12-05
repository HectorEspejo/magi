# MAGI - Fase 18: Agentes de IA - Informe de implementación

> Documento vivo: se actualiza en cada sesión, nunca se regenera desde cero.
> **Estado al 5 de diciembre de 2026: Paso 0 hecho (base y entrega aplicadas); S1, S2 y S3 sin empezar.** Checklist: 1 / 91.

## 1. Resumen de lo implementado

### Paso 0 — Base de la rama (5 dic 2026)

- La 9c estaba sin fusionar (PR #23 abierta) y el prompt de la F18 manda parar en ese caso. Se avisó al desarrollador, que pidió fusionarla. Se fusionó con un commit de fusión (`0e065c1`, `gh pr merge 23 --merge`), sin `--admin` ni borrar la rama `fase9c`.
- `fase18` avanzó a `0e065c1` (`--ff-only`: la rama no tenía commits propios).
- `CLAUDE.md` de la raíz con los cambios de la F18, sin perder ninguna regla: el de `main` (con las reglas de la 9c) y el de la entrega solo difieren en ampliaciones de la F18, ninguna regla de `main` desaparece. `AGENTS.md` queda idéntico a `CLAUDE.md`.
- `docs/magi-maestro.md` sustituido por el maestro de la entrega (el vigente); su copia está en `docs/fase18/`.
- `cargo test -p magi-ssh --test repositorio_publico`: 9 de 9 en verde con la entrega copiada.

Todavía no hay código de la F18: ni migración 12, ni puerta, ni `rmcp`.

## 2. Desviaciones respecto a la especificación

| # | Qué | Por qué |
|---|---|---|
| D-1 | **La 9c se fusionó con Pages sin configurar.** `docs/publicar-web.md` §3 pide dejar el dominio y Pages listos *antes* de fusionar. | La F18 exige la 9c en `main` (informe §11, checklist) y el desarrollador pidió expresamente fusionarla, sabiendo que Pages devolvía 404. Consecuencia verificada: en el `web.yml` de la fusión, «Construir la web» pasó y «Desplegar en GitHub Pages» falló en `configure-pages`. No hay web anterior que romper. Queda para el desarrollador: pasos 1–4 de `publicar-web.md` §3 y relanzar `web.yml` a mano. |
| D-3 | **Excepción de `cargo deny` para RUSTSEC-2026-0620** (`curve25519-dalek`, bug del backend AVX-512), con caducidad el 2027-06-05 y su paso en el job `deny` de `ci.yml`. No está en el checklist. | El aviso se publicó después de la 9c y ya afectaba a `main` (dos ramas: la 5.0.0 por picky/IronRDP y la 4.1.3 por age 0.11.5, ambas fijadas por `CLAUDE.md`). El checklist exige `cargo deny check` en verde con `rmcp` y `CLAUDE.md` lo exige antes de cada commit. Ninguna compilación de MAGI activa AVX-512 (sin `target-cpu`, `RUSTFLAGS` ni `cfg`). El desarrollador eligió la excepción documentada frente a subir 5.0.0 a 5.1.0 (que exigiría repetir las pruebas de RDP). `CLAUDE.md` no la menciona: el analista debería añadirla a su lista de excepciones. |
| D-4 | `rmcp` se añade con `default-features = false` y solo `server`, `macros` y `transport-io`, y **no se sube el `rust-version` (1.86)** aunque `rmcp` 3.12.1 declare 1.88. | Sin las features por defecto no entran `chrono` ni `base64` de rmcp y se evita todo HTTP y OAuth (regla: la puerta y `magi mcp` solo van por socket Unix y stdio). El MSRV declarado ya es nominal: `russh`, `sspi` e `ironrdp-error` del `Cargo.lock` piden entre 1.89 y 1.94 y ningún job de CI prueba 1.86, así que subirlo solo por `rmcp` no aportaba nada. |
| D-2 | La casilla «La 9c fusionada en `main` antes de empezar» (de «Pasos del desarrollador») la marcó el agente. | La fusión la ejecutó el agente por orden del desarrollador. Es la única casilla de esa sección marcada; la del guion con Claude Code real sigue pendiente. |

## 3. Estructura de archivos creada/modificada

Paso 0:

- `CLAUDE.md` y `AGENTS.md` (raíz): reglas de la F18 aplicadas (stack con `rmcp`, comandos `agentes`/`agente`/`mcp`, rango de `peticion_id` 2^50, la puerta lee `SNIPPETS`, `PlanDeliberado::Agente`, sin telemetría y el bloque «Agentes de IA»).
- `docs/magi-maestro.md`: el de la entrega.
- `docs/fase18/`: `CLAUDE.md`, `magi-maestro.md`, `magi-fase18-informe.md`, `magi-fase18-checklist.md`, `magi-fase18-prompt.md` (entrega del analista, tal cual) y este informe.

## 4. Decisiones técnicas tomadas durante el desarrollo

- Aplicar el `CLAUDE.md` de la entrega copiándolo entero sobre el de la raíz fue seguro solo porque se comprobó antes línea a línea que todo lo que cambia son ampliaciones y que el `CLAUDE.md` que había sin commitear era idéntico a la entrega. Con una entrega que quitara reglas habría que aplicarla a mano.

## 5. Funcionalidades del checklist completadas

Pasos del desarrollador:

- [x] La 9c fusionada en `main` antes de empezar

(El resto, 0 de 90.)

## 6. Pendientes y bloqueos

- **Del desarrollador:** Pages con origen «GitHub Actions», dominio `magi.erratia.com` y HTTPS, y relanzar `web.yml` (`publicar-web.md` §3 y §4); el keystore de la app y la huella en `web/datos/plataformas.toml`; el guion de validación con Claude Code real al terminar la F18.
- **Conocido y fuera de alcance:** el job `humo` (emulador) falla en `main` por el guion de `android.yml`, desde las fases 14/15.
- **A comprobar al empezar S1:** que `rmcp` (fijado con `=`) compila con el tokio del workspace y pasa `cargo deny check`, como supone el informe. Si no, parar y comentarlo con el desarrollador.
- Entregar al analista el informe de la 9b al día y el de la 9c (el informe de la F18 se especificó sobre esa base sin confirmar).

## 7. Ejecución y pruebas

Paso 0 (solo documentación):

```
TZ=UTC cargo test -p magi-ssh --test repositorio_publico
```

Para el resto de la fase, las órdenes están en `CLAUDE.md` («Pruebas de los agentes») y en el plan de verificación del informe (§11).
