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
