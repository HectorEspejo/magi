# Atajos

[← Índice del manual](README.md)

## Atajos

Globales: `F1` Flota · `F2` Hosts · `F3` pestaña activa o lista de sesiones ·
`F4` Archivos · `F5` Identidades · `F6` Túneles · `F7` Registro · `F8`
Snippets · `F9` Servicios · `F11` Agentes de IA (en Termux `F11` no llega:
usa `prefijo a` o la paleta) · `Ctrl+P` paleta · `?` ayuda · `Esc` cierra
diálogos y filtros · `q` vuelve o sale.

Flota: `↑` `↓` / `j` `k` mover · `↵` conectar · `r` sondear el host · `R`
sondear todos los visibles · `e` editar la ficha · `/` filtro · `a`
activar/pausar el auto-refresco · `!` snippets del host · `Tab` alterna
lista y detalle en modo estrecho · las teclas de `[flota.atajos]`, que
aparecen en la barra. `↵` abre siempre una sesión nueva.

Hosts: `↑` `↓` / `j` `k` mover · `←` `→` / `h` `l` plegar grupo · `↵`
conectar (siempre sesión nueva) · `e` editar · `n` nuevo · `g` menú de
grupos · `x` borrar · `Tab` alternar usuario·puerto / etiquetas · `/` filtro ·
`I` importar · `E` exportar · `!` snippets del host. `●N` junto al nombre
indica N sesiones vivas.

Identidades: `n` generar · `i` importar · `c` copiar la pública · `e` alias ·
`x` revocar/reactivar · `s` reescanear · `v` ver revocadas · `↵` detalle
(con la vista baja).

Registro: `↵` detalle · `/` filtrar · `t` ciclar el tipo · `p` purgar >90
días · `x` exportar CSV/JSON.

Ficha: `Tab` / `Shift+Tab` campos · `↵` abrir desplegable · `Espacio`
marcar casilla · `Ctrl+S` guardar · `Ctrl+T` probar la conexión · `Esc`
descartar. En un host `ssh`, la casilla «Nunca para agentes» (`Espacio`) pone o
quita la etiqueta `sin-agentes`, y debajo se ven los permisos de agentes que
cubren el host.

Sesión: todas las teclas van al host remoto salvo el prefijo configurado
(`Ctrl+]` por defecto). Con el prefijo: navegación de pestañas (`1-9`, `n`,
`p`), lista (`l`), agentes de IA (`a`), nueva sesión (`c`), archivos (`f`),
cerrar pestaña (`x`), reconectar (`r`), ventana nueva (`w`), volver
(`q`/`Esc`) y el prefijo literal (`prefijo prefijo`). Las sesiones viven en el
servidor: cerrar la ventana no las cierra.

Sesiones (`prefijo l`), bloque Persistentes: `↵` engancharse soltando a los
demás · `c` compartir · `v` vista previa · `n` nueva · `e` editar la ficha · `,`
renombrar · `T` terminar · `x` borrar la ficha · `a` añadir una sin ficha · `C`
borrar las terminadas · `r` refrescar · `/` filtrar · `Tab` pasa a Pestañas y
vuelve. Con pestañas, `prefijo N` abre una sesión persistente nueva. Una
pestaña soltada: `↵` volver · `c` compartir · `x` cerrar.

Archivos: `Tab` panel · `↑` `↓` / `j` `k` mover · `PgUp` `PgDn` página ·
`Home` `End` extremos · `↵` entrar o ver · `⌫` / `-` subir · `Espacio` marcar y
bajar · `a` / `A` marcar todo / desmarcar · `c` copiar · `m` mover · `x`
borrar · `E` editar · `p` permisos · `S` sincronizar · `L` sincronizaciones
guardadas · `r` renombrar · `d` crear directorio · `.` ocultos · `/` filtro ·
`R` refrescar · `g` ir a ruta · `i` detalle · `h` cambiar de host · `t` cola ·
`Esc` limpiar filtro o marcas · `q` volver.

PERMISOS: `↑` `↓` `←` `→` rejilla · `Espacio` marcar · `Tab` / `Shift+Tab`
octal, recursivo y alcance · `Ctrl+S` aplicar · `Esc` cancelar.

SINCRONIZAR: `Tab` / `Shift+Tab` campos · `Espacio` casillas · `↵` planificar ·
`Esc` cancelar. Vista previa: `↑` `↓` `PgUp` `PgDn` recorrer · `f` filtrar por
tipo de cambio · `↵` continuar · `Esc` cancelar. Guardadas (`L`): `↵`
ejecutar · `n` nueva · `e` editar · `x` borrar · `q` volver.

Transferencias: `↑` `↓` mover · `x` cancelar · `C` limpiar terminadas · `↵`
detalle · `q` volver.

Túneles: `↑` `↓` / `j` `k` mover · `Espacio` activar, parar o descartar el
error · `n` nuevo · `e` editar · `x` borrar · `a` automático · `r` relanzar ·
`↵` detalle · `/` filtro · `Esc` limpiar el filtro o volver · `q` volver.

Snippets: `↑` `↓` / `j` `k` mover · `↵` ejecutar (diálogo) · `a` en todos los
destinos · `p` en pestañas · `n` nuevo · `e` editar · `x` borrar · `/`
filtro · `t` Resultados · `i` detalle (con la vista baja) · `q` volver. En el
formulario, `Ctrl+S` guarda.

Servicios: `↑` `↓` / `j` `k` mover · `Tab` hosts ⇄ lista (en el detalle,
Estado · Dependencias · Unidad) · `1` `2` `3` sección · `/` filtro · `↵`
detalle · `l` logs · `A` `P` `R` `G` `H` acciones · `S` shell del
contenedor · `c` comprobación propia · `!` contraseña de sudo · `r` refrescar
· `Esc` volver. En el panel de logs: `/` texto · `n` nivel · `Espacio` pausa ·
`Fin` al final · `t` pestaña. En «Toda la flota», `↵` va al host y `r`
sondea todos.

Resultados: `↑` `↓` / `j` `k` mover · `Tab` panel · `↵` ver la salida (`Tab`
alterna stdout/stderr; con menos de 24 filas es la única forma de verla) ·
`s` guardar la salida · `x` cancelar · `r` repetir · `C` limpiar terminadas ·
`q` volver.

Agentes (`F11`; en una sesión, `prefijo a`): `Tab` / `Shift+Tab` cambia de
bloque (peticiones, agentes, permisos, actividad) · `↑` `↓` / `j` `k`, `PgUp`
`PgDn`, `Home` `End` mover · `↵` revisar la petición, pasar a los permisos del
agente elegido o ver lo que vio el agente en la actividad · `n` nuevo agente ·
`p` dar permiso · `r` renovar y `x` retirar el permiso elegido (desde AGENTES o
PERMISOS, sin confirmar) · `R` rehacer la clave y `D` retirar la ficha (los dos
confirman) · `X` cortarlo todo, sin confirmar · `/` filtrar (no en PERMISOS;
`↵` acepta, `Esc` lo quita) · `q` / `Esc` quitar el filtro o volver.

NUEVO AGENTE: `Tab` / `Shift+Tab` nombre y nota · `↵` crear · `Esc` cancelar.
Después se enseña la clave, una sola vez: `c` copia el bloque de Claude Code y
`g` el genérico; solo `Esc` la cierra. DAR PERMISO: `Tab` / `Shift+Tab` nivel,
destinos, duración y sensibles · `←` `→` o `Espacio` cambian el nivel y la
duración · en los destinos, escribir busca, `↑` `↓` `PgUp` `PgDn` mueven y
`Espacio` marca · `Espacio` alterna «sensibles» · `↵` dar · `Esc` cancelar.

Aprobar una petición de agente (`↵` en PETICIONES): `Ctrl+K` aprobar, la única
tecla que aprueba (`↵` no) · `x` rechazar, con un motivo opcional que recibe el
agente (`↵` rechaza, `Esc` vuelve sin rechazar) · `↑` `↓` `PgUp` `PgDn`
desplazar la orden o el diff · si hace falta la contraseña de sudo, `Tab` pasa
al campo y `↵` la comprueba · `Esc` la deja pendiente. Si la petición ya
deliberaba (snippet crítico, acción que deja algo parado, o cualquier petición
o snippet en un host con verificaciones), en lugar de ese diálogo sale la
deliberación MAGI. Si la petición deja de estar pendiente con la contraseña o el
motivo a medias, el diálogo queda abierto como «YA NO PENDIENTE» (no aprueba ni
rechaza y lo escrito se descarta): `Esc`, `↵` o `Ctrl+K` lo cierran. Tras un
cierre automático que no pediste, durante 1,5 s las letras, `↵`, `Esc`, `⌫`,
`Del`, `⇥` y el pegado no llegan a los atajos de la vista (las flechas, las
teclas de función y `Ctrl` pasan). Lo que vio el agente (`↵` en ACTIVIDAD): `↑`
`↓` `PgUp` `PgDn` desplazar · `Esc` cerrar.

Deliberación: `Ctrl+K` ejecutar (solo con consenso o forzada) · `f` forzar con
motivo · `↑` `↓` recorrer hosts · `v` enseñar la orden, el diff o el comando de
una petición de agente (obligatorio: `Ctrl+K` no aprueba, ni forzada, hasta
haberlo abierto) · `Esc` cancelar o salir del motivo.

En `config.toml`:

```toml
[archivos]
avisar = [".env*", "*.pem", "*.key", "id_*"]
mostrar_ocultos = false
pager = ""        # vacío usa $PAGER y, si no hay, less
editor = ""       # vacío usa $VISUAL, $EDITOR, nvim y vi (programa y argumentos, sin shell)
excluir = [".git/", "target/", "node_modules/", "__pycache__/", ".DS_Store", ".magiignore"]
editar_max_mb = 10   # por encima, E pide confirmación antes de bajar el fichero
```
