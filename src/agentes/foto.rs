//! La foto de la vía libre (Fase 18b, informe §7.7 y §7.8): lo que se mira de un
//! host antes y después de una vía libre para decir, al acabar, qué cambió y qué
//! sigue vivo. Guarda tipo, tamaño, fecha y SHA-256 de cada entrada de una lista
//! fija (grupos A a E) y los procesos (F), **nunca el contenido**.
//!
//! Aquí está todo lo que no toca la red ni el disco (Rust puro, con sus
//! pruebas): la lectura de la salida de `agentes.sh foto` y `foto_sudo`
//! ([`parsear_salida`]), la comparación ([`comparar`]), el texto del fichero de
//! estado ([`EstadoGuardado`]), el resumen de cada host ([`resumen_host`]) y el
//! texto de sus filas de REGISTRO. Tomar la foto es de `servidor::puerta_exec` y
//! guardarla, de `servidor::puerta_libre`.
//!
//! Los tipos que viajan a las ventanas dentro del resumen y del aviso del
//! arranque (`CambioFoto`, `ClaseCambio`, `Grupo`, `Aspectos` y `ProcesoVivo`)
//! llevan `serde`; los demás son de la memoria del servidor.
//!
//! # La salida de `agentes.sh foto` y `foto_sudo` (contrato entre T1 y T2)
//!
//! `agentes.sh foto <grupos> <inicio_epoca|->` mira los grupos pedidos (un
//! subconjunto de «ABCDF», en ese orden y sin repetir: [`Grupos::como_argumento`])
//! y, con F, los procesos del usuario que empezaron en `<inicio_epoca>` o después
//! (época del **host**; `-` sin F). `agentes.sh foto_sudo` mira solo el grupo E,
//! con sudo (la contraseña, como en `sudo_validar`, tras `MAGI-LISTO`). Las dos
//! escriben, por la salida estándar, líneas de campos separados por un
//! tabulador; la ruta va siempre en el último campo y nunca lleva tabulador,
//! salto de línea ni retorno:
//!
//! ```text
//! MAGI-FOTO\t1\t<época del host>\tsha256sum|shasum|no
//! G\t<A|B|C|D|E>\tok|no_disponible\t<motivo|->
//! E\t<grupo>\t<f|d|l|o|c|x|?>\t<tamaño|->\t<mtime|->\t<ruta>
//! H\t<sha256, 64 hex en minúscula>\t<ruta>
//! R\t<grupo>\t<n>
//! P\t<pid>\t<inicio, época del host>\t<argumentos>
//! PN\t<n>\t<huella> (la huella de los que no se enseñan; Fase 18c)
//! Q\tno_disponible
//! FIN\t<n entradas>
//! ```
//!
//! - `G`: una por grupo pedido. `no_disponible` lleva su motivo (`HOME` no
//!   absoluto; en E, `pide_clave`, `rechazada`, `no_permitido`, `sin_sudo` o
//!   `plazo`).
//! - `E`: una por entrada. Tipos: `f` fichero, `d` directorio, `l` enlace (su `H`
//!   es el SHA-256 del texto de `readlink`), `o` otro, `c` salida de una orden
//!   (`@crontab`, `@atq`, `@crontab_root`) o un texto del script (`@home`), `x`
//!   nombre raro (lleva tabulador, salto
//!   de línea, retorno o `\`: se enseña con `?` y no se calcula su SHA-256) y `?`
//!   no se pudo leer (que **no** es «no está»). Los directorios llevan tamaño y
//!   fecha `-` (solo se compara su tipo).
//! - `H`: el SHA-256 de una entrada `E` ya escrita, unido por la ruta (solo
//!   ficheros regulares de 4 MiB como mucho, enlaces y salidas de órdenes).
//! - `R`: «y N más sin mirar» de un grupo (tope de 400 entradas entre A y D, y
//!   100 en E).
//! - `P`: un proceso (200 como mucho; los argumentos, 4 KiB como mucho, con NUL,
//!   tabulador, salto y retorno cambiados por espacios). `PN`: los que no caben.
//!   `Q no_disponible`: el host no da los procesos con su hora de inicio.
//! - `FIN` con el número de líneas `E`: **sin `FIN`, o con un recuento que no
//!   cuadra, la foto no vale** ([`ErrorFoto::Incompleta`]), y nunca se lee como
//!   «borrado». Una entrada que no está no tiene línea: así un fallo de lectura
//!   nunca se parece a una ausencia.
//! - Las rutas del hogar van como `~/…` (se comparan igual de un host a otro, y
//!   REGISTRO no lleva `/home/usuario`); las del sistema, absolutas, y las
//!   salidas de órdenes, `@` y su nombre (`[a-z_]`, 32 como mucho). Ninguna
//!   otra forma vale.
//! - Una ruta no sale dos veces, salvo las que no se pueden distinguir: dos
//!   nombres raros (`x`) que se enseñan igual, o dos que no son UTF-8 y se leen
//!   igual con `from_utf8_lossy`. Esas se funden en una sola entrada `x` sin
//!   tamaño, fecha ni SHA-256 (y su `H` se ignora): así un agente no puede
//!   invalidar la foto entera creando dos nombres que chocan. El script tampoco
//!   repite una ruta fija que ya sale al listar su carpeta (las de `~/.ssh`).
//! - El motivo de `G` es texto ASCII imprimible (espacios incluidos), 64 bytes
//!   como mucho; con `ok`, `-`.
//!
//! La lista fija (informe §7.7): A, `~/.ssh` (`d`) y sus entradas a un nivel; B,
//! los ficheros de arranque del shell y un nivel de `~/bin` y `~/.local/bin`, y
//! `@home`; C,
//! `@crontab`, `@atq` y `~/.config/systemd/user` a dos niveles; D, los del
//! sistema (`/etc/cron.d` y `/etc/profile.d` a un nivel y `/etc/systemd/system` a
//! dos); E, `/etc/sudoers`, `/etc/sudoers.d/`, `/root/.ssh/authorized_keys` y
//! `@crontab_root`. El hogar de A, B y C (el `~`) sale de passwd por el uid,
//! no del HOME del entorno, que el arranque puede cambiar (un `export
//! HOME=~/.señuelo` haría mirar una copia); `@home` (tipo `c`) es «igual»,
//! «distinto» o «sin_passwd» según el HOME del entorno sea el de passwd, sea
//! otro o no haya passwd (entonces el hogar es el HOME del entorno): si cambia
//! entre dos fotos, la comparación lo da como un cambio en B (hallazgo 12 de la
//! revisión del Sprint 2).
//!
//! Desde la revisión de cierre de la 18b (R1, R2 y R5): en A y B, una entrada
//! que es un enlace lleva además su destino como otra entrada, con la ruta
//! visible `<ruta>@destino` (un fichero, con su SHA-256; una carpeta, con lo
//! que hay debajo; ilegible, `?`), así que un `.bashrc` enlazado (stow) cuyo
//! destino cambia es un cambio; B mira también `~/.bashrc.d` (a un nivel) y
//! los demás arranques de la lista del script, y C, las unidades de
//! `systemd --user` (las de `/run/user/<uid>/systemd`, también las
//! transitorias, y las de `~/.local/share/systemd/user`). Para este módulo son
//! entradas como las demás (la ruta empieza por `~/` o por `/`): las lee y las
//! compara sin nada propio. Antes de mandar una contraseña de sudo se comparan
//! A, B y C ([`Grupos::ANTES_DE_LA_CLAVE`]), no solo el arranque.
//!
//! # Lectura (T2: entrada no fiable, nunca pánico)
//!
//! [`parsear_salida`]: 2 MiB y 3000 líneas como mucho ([`MAX_SALIDA`],
//! [`MAX_LINEAS`]); la cabecera en la primera línea y `FIN` en la última, con
//! su salto de línea: sin ellos, con un `FIN` que no cuadra o sin el `G` de un
//! grupo pedido, [`ErrorFoto::Incompleta`]. Un tipo de línea desconocido, un
//! campo de más o de menos, un grupo no pedido, una ruta repetida (salvo las que
//! se funden), un `H` sin su `E` (o repetido, o de un tipo sin SHA-256, o con la
//! calculadora `no`), un retorno o un NUL, o algo detrás de `FIN` son
//! [`ErrorFoto::Invalida`] con el número de la línea. La ruta, 1024 bytes como
//! mucho y, si no es UTF-8, con `from_utf8_lossy`; el SHA-256, 64 hex en
//! minúscula; el tamaño, `u64` en decimal; la fecha, de 0 a 2^40; el pid, de 1 a
//! `u32::MAX`; 400 entradas entre A y D y 100 en E; 200 `P` con argumentos de
//! 4 KiB; `PN` y `Q` una vez, y `Q` sin `P`. Un `R` repetido suma. Nunca hay
//! pánico, sea cual sea la entrada: una salida rara o a medias es un error,
//! nunca una foto vacía.
//!
//! # Comparación (T2)
//!
//! [`comparar`]: por ruta, solo en los grupos que están `ok` en las dos fotos
//! (los demás van a `grupos_sin_comprobar`). Solo en la de después, `nuevo`;
//! solo en la de antes, `borrado`; `cambiado` si cambia el tipo, si con SHA-256
//! en las dos el SHA-256 es otro, o, sin SHA-256 en alguna, si cambia el tamaño
//! o la fecha (con el mismo SHA-256 la fecha no cuenta; en los directorios solo
//! cuenta el tipo). Lo `?` en cualquiera de las dos va a `no_leidas` y no cuenta
//! como cambio: `?` es «no se pudo leer», así que ni su existencia es segura (un
//! `crontab -l` que falla). Con algo sin mirar, `sin_mirar > 0` (cerca del tope
//! puede haber falsos nuevos o borrados: se dice). Un tamaño o una fecha que
//! faltan en una de las dos no cuentan como cambio. Las rutas de los cambios
//! salen ya saneadas y acotadas (las del aviso del arranque también).
//!
//! # El fichero de estado (T2 el texto, T5 el disco)
//!
//! `agentes/foto-<modo>-<host>.tsv` en la carpeta de estado (600), reescrito
//! entero y de forma atómica ([`EstadoGuardado::a_texto`] y
//! [`EstadoGuardado::de_texto`], con los mismos topes que la salida del host):
//!
//! ```text
//! MAGI-FOTO-LIBRE\t1
//! M\tmodo\t<id>
//! M\thost\t<id>\t<nombre saneado, 255 como mucho>
//! M\tdesde\t<época>
//! M\tfirma\t<caduca_en>\t<renovado_en|->
//! M\tfoto\t<época del host>|fallida|no_tomada\t<calculadora|->
//! M\tprocesos_desde\t<época del host|->
//! M\tfoto_e\t<época del host>\t<calculadora>        (si hay foto E)
//! G/R/F …   la foto de antes, solo si se tomó:
//!           G\t<grupo>\tok|no_disponible\t<motivo|->
//!           R\t<grupo>\t<n>
//!           F\t<grupo>\t<tipo>\t<tam|->\t<mtime|->\t<sha|->\t<ruta>
//! GE/RE/FE …   la foto E, igual y solo del grupo E
//! C\t<lecturas>\t<ordenes>\t<ordenes_libres>\t<escrituras>\t<acciones>\t<snippets>\t<sudo>\t<sudo_ventana 0|1>
//! W\t<ruta escrita>   A\t<acción>   S\t<snippet>   N\t<agente>   (50 como mucho cada una)
//! FIN\t<líneas entre la cabecera y FIN>
//! ```
//!
//! Las `M` van primero y una vez cada una (`foto_e`, solo si la hay); `C`, una
//! vez. Solo rutas, nombres y recuentos: nunca contenido, salidas ni
//! contraseñas (desviación H4 del diseño del Sprint 2). El escritor nunca deja
//! un fichero que el lector rechace: cambia por `?` los tabuladores, saltos,
//! retornos y NUL de los textos y los acota (las rutas escritas, a 1024 bytes;
//! los nombres, a 255; 50 de cada lista). Lo que se lee del fichero es entrada
//! no fiable, con los topes de la salida del host: nada de él elige un host (el
//! `host_id` se valida contra HOSTS).
//!
//! # El resumen (T2)
//!
//! [`resumen_host`] arma el [`ResumenHostLibre`] de un host: los argumentos de
//! los procesos pasan por `tapar::tapar` **antes** de recortarse a 200
//! caracteres (sin dejar media marca de tapado) y se sanean con la lista de
//! `es_marca_peligrosa` (`app::agentes::limpiar`); las rutas, a 512 bytes, y los
//! nombres, a 255; 50 cambios, 20 procesos y 20 rutas, acciones y snippets como
//! mucho (los procesos y los cambios, con su «y N más»; las listas, con sus
//! recuentos). `en_rojo` si hay cambios o procesos. Las entradas que no se
//! pudieron leer cuentan en `sin_mirar`, y si no se pudo comparar ningún grupo
//! de A a D, la comprobación es «sin comprobar». El peor resumen de un host
//! cabe 32 veces en `LINEA_MAXIMA` (una prueba lo mide).
//!
//! [`detalle_registro_foto`] y [`detalle_registro_cerrado`] dan el texto de
//! `agente_libre_foto` y `agente_libre_cerrado`, 8 KiB como mucho: primero los
//! campos del sistema y al final, entre comillas `«»`, los textos que vienen del
//! host o del inventario, tapados antes de recortar y sin nada que pueda forjar
//! un segmento (como `texto_libre_para_registro` de la puerta: los controles a
//! espacio, `·` y las marcas de `es_marca_peligrosa` a `�`, y `«»` a `‹›`).

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashSet};

use serde::{Deserialize, Serialize};

use super::peticiones::{AvisoArranque, Comprobacion, RecuentosLibre, ResumenHostLibre};
use super::tapar::tapar;
use crate::app::agentes::{es_marca_peligrosa, limpiar};

/// Los grupos de la foto (informe §7.7). F, los procesos, no es un grupo de
/// entradas: va aparte ([`Procesos`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Grupo {
    /// Accesos: `~/.ssh` y lo que hay dentro.
    A,
    /// Arranque del shell: los ficheros de inicio, `~/bin` y `~/.local/bin`.
    B,
    /// Tareas y servicios del usuario: `crontab`, `atq` y
    /// `~/.config/systemd/user`.
    C,
    /// Del sistema, legible sin sudo.
    D,
    /// Con sudo en esa vía libre.
    E,
}

/// Un conjunto de grupos y, si se piden, los procesos (F): el argumento de
/// `agentes.sh foto` («ABCDF»). Bit `1 << n` para cada grupo en el orden de
/// [`Grupo`] y `1 << 5` para F.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Grupos(pub u8);

/// Con qué calcula el host los SHA-256 (cabecera de la foto).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Calculadora {
    Sha256sum,
    Shasum,
    /// Ninguna: se compara solo por tamaño y fecha, y el resumen lo dice.
    No,
}

/// El tipo de una entrada, tal como lo da el script (`f d l o c x ?`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tipo {
    Fichero,
    Directorio,
    /// Su SHA-256 es el del texto de `readlink`.
    Enlace,
    Otro,
    /// La salida de una orden (`@crontab`, `@atq`, `@crontab_root`).
    Salida,
    /// Un nombre raro (con tabulador, salto de línea, retorno o `\`): se
    /// enseña con `?` y no se calcula su SHA-256.
    Raro,
    /// No se pudo leer: distinto de «no está».
    NoLeido,
}

/// Una entrada de la foto, sin su ruta (es la clave del mapa).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntradaFoto {
    pub grupo: Grupo,
    pub tipo: Tipo,
    pub tamano: Option<u64>,
    pub mtime: Option<i64>,
    pub sha256: Option<[u8; 32]>,
}

/// Si un grupo se pudo mirar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EstadoGrupo {
    Ok,
    /// No se pudo, con su motivo (`HOME` no absoluto; en E, `pide_clave`,
    /// `rechazada`, `no_permitido`, `sin_sudo` o `plazo`).
    NoDisponible(String),
}

/// Una foto de un host: la época del host al tomarla, cómo calculó los SHA-256,
/// el estado de cada grupo pedido, las entradas por ruta (las del hogar como
/// `~/…`) y lo que quedó sin mirar por el tope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Foto {
    pub epoca_host: i64,
    pub calculadora: Calculadora,
    pub grupos: BTreeMap<Grupo, EstadoGrupo>,
    pub entradas: BTreeMap<String, EntradaFoto>,
    pub sin_mirar: BTreeMap<Grupo, u32>,
}

/// Un proceso del usuario que sigue vivo, tal como lo da el host. Los
/// argumentos van **sin tapar**: son entrada no fiable y se tapan al armar el
/// resumen ([`ProcesoVivo`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proceso {
    pub pid: u32,
    pub inicio_epoca: i64,
    pub args: String,
}

/// Los procesos (F): si el host los pudo dar, la lista (200 como mucho) y
/// cuántos más había.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Procesos {
    pub disponible: bool,
    pub lista: Vec<Proceso>,
    pub mas: u32,
    /// Huella de los procesos que no caben en la lista (Fase 18c): SHA-256,
    /// `cksum` o `sin_huella`. Si cambia con el mismo total, cuenta como
    /// cambio.
    pub huella: String,
}

/// Qué le pasó a una entrada entre la foto de antes y la de después.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClaseCambio {
    Nuevo,
    Cambiado,
    Borrado,
}

/// En qué cambió una entrada `cambiado`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Aspectos {
    #[serde(default)]
    pub tipo: bool,
    #[serde(default)]
    pub tamano: bool,
    #[serde(default)]
    pub fecha: bool,
    #[serde(default)]
    pub contenido: bool,
}

/// Un cambio de la foto, para el resumen y el aviso del arranque. La ruta ya va
/// saneada y acotada (512 B).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CambioFoto {
    pub clase: ClaseCambio,
    pub grupo: Grupo,
    pub ruta: String,
    #[serde(default)]
    pub aspectos: Aspectos,
}

/// Un proceso que sigue vivo al acabar la vía libre, para el resumen: los
/// argumentos ya tapados y recortados a 200 caracteres.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcesoVivo {
    pub pid: u32,
    /// Cuándo empezó, con el reloj del host; `None` si el host no lo da.
    #[serde(default)]
    pub inicio_epoca: Option<i64>,
    pub argumentos: String,
}

/// El resultado de comparar dos fotos.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Comparacion {
    pub cambios: Vec<CambioFoto>,
    /// Los grupos que no estaban bien en alguna de las dos.
    pub grupos_sin_comprobar: Vec<Grupo>,
    /// Entradas que no se pudieron leer en alguna de las dos: no cuentan como
    /// cambio.
    pub no_leidas: Vec<String>,
    pub sin_mirar: u32,
    /// Alguna de las dos se tomó sin SHA-256.
    pub sin_hash: bool,
}

/// Por qué no vale la salida de una foto. Nunca se trata como «borrado».
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorFoto {
    /// Pasa de los topes de tamaño o de líneas.
    DemasiadoGrande,
    /// Sin cabecera, sin `FIN` o con un `FIN` cuyo recuento no cuadra.
    Incompleta,
    /// Una línea que no sigue la gramática, con su número.
    Invalida(usize),
}

// ------------------------------------------------------------------- topes

/// Lo más que se lee de la salida de una foto (y del fichero de estado).
pub const MAX_SALIDA: usize = 2 * 1024 * 1024;
/// Las líneas que se leen como mucho.
pub const MAX_LINEAS: usize = 3000;
/// Entradas de los grupos A a D juntos (el resto, «y N más sin mirar»).
pub const MAX_ENTRADAS: usize = 400;
/// Entradas del grupo E.
pub const MAX_ENTRADAS_E: usize = 100;
/// Procesos que se leen como mucho, y bytes de los argumentos de cada uno.
pub const MAX_PROCESOS: usize = 200;
pub const MAX_ARGUMENTOS: usize = 4096;
/// Bytes de una ruta en la salida del host.
pub const MAX_RUTA: usize = 1024;
/// La fecha más alta que se acepta (época en segundos).
pub const MAX_EPOCA: i64 = 1 << 40;
/// En el resumen: cambios, procesos y rutas, acciones o snippets como mucho.
pub const MAX_CAMBIOS_RESUMEN: usize = 50;
pub const MAX_PROCESOS_RESUMEN: usize = 20;
pub const MAX_LISTA_RESUMEN: usize = 20;
/// Caracteres de los argumentos de un proceso en el resumen (ya tapados).
pub const MAX_ARGUMENTOS_RESUMEN: usize = 200;
/// Bytes de una ruta en el resumen.
pub const MAX_RUTA_RESUMEN: usize = 512;
/// Cambios del aviso del arranque.
pub const MAX_CAMBIOS_AVISO: usize = 20;
/// Bytes del texto de una fila de REGISTRO de la foto o del cierre.
pub const MAX_REGISTRO: usize = 8 * 1024;
/// Rutas escritas, acciones, snippets y agentes que guarda el fichero de estado.
pub const MAX_LISTA_GUARDADA: usize = 50;
/// Bytes de un nombre (host, acción o snippet) en el resumen.
pub const MAX_NOMBRE_RESUMEN: usize = 255;
/// Bytes del motivo de un grupo que no se pudo mirar (`G`).
const MAX_MOTIVO: usize = 64;
/// Bytes del nombre del host, de una acción, de un snippet o de un agente en el
/// fichero de estado.
const MAX_NOMBRE_GUARDADO: usize = 255;
/// Bytes de una fecha de la firma del modo en el fichero de estado.
const MAX_FECHA: usize = 64;
/// Bytes de una ruta de la foto en el fichero de estado: la de la salida del
/// host tras `from_utf8_lossy`, que cambia cada byte inválido por tres.
const MAX_RUTA_GUARDADA: usize = 3 * MAX_RUTA;
/// Lo que se mira, como mucho, de un texto que va a REGISTRO, antes de taparlo
/// (el coste no depende de lo que llegue).
const MIRADO_REGISTRO: usize = 8 * 1024;

// ------------------------------------------------------------------ grupos

impl Grupo {
    /// Todos, en su orden.
    pub const TODOS: [Grupo; 5] = [Grupo::A, Grupo::B, Grupo::C, Grupo::D, Grupo::E];

    /// La letra con la que va en la salida del script y en el argumento.
    #[must_use]
    pub const fn letra(self) -> char {
        match self {
            Grupo::A => 'A',
            Grupo::B => 'B',
            Grupo::C => 'C',
            Grupo::D => 'D',
            Grupo::E => 'E',
        }
    }

    /// El grupo de una letra.
    #[must_use]
    pub const fn de_letra(letra: char) -> Option<Grupo> {
        match letra {
            'A' => Some(Grupo::A),
            'B' => Some(Grupo::B),
            'C' => Some(Grupo::C),
            'D' => Some(Grupo::D),
            'E' => Some(Grupo::E),
            _ => None,
        }
    }

    const fn bit(self) -> u8 {
        1 << (self as u8)
    }
}

impl Grupos {
    /// El bit de los procesos (F).
    const BIT_PROCESOS: u8 = 1 << 5;
    /// Ninguno.
    pub const NINGUNO: Grupos = Grupos(0);
    /// El arranque del shell y los accesos (A y B): la foto rápida del informe
    /// (§7.6).
    pub const ARRANQUE: Grupos = Grupos(0b0011);
    /// Lo que se compara antes de mandar una contraseña de sudo a un host con
    /// vía libre (o que acaba de tenerla): A y B y, desde la revisión de cierre
    /// de la 18b (R5), también C, lo programado (`crontab`, `atq` y las unidades
    /// de `systemd --user`, también las transitorias): algo programado durante
    /// la vía no está vivo al mirar los procesos y puede lanzarse justo después.
    pub const ANTES_DE_LA_CLAVE: Grupos = Grupos(0b0111);
    /// La foto de antes: A a D, sin procesos (los procesos solo al cerrar).
    pub const ANTES: Grupos = Grupos(0b1111);
    /// La de después: A a D y los procesos.
    pub const CIERRE: Grupos = Grupos(0b1111 | Self::BIT_PROCESOS);
    /// La de sudo (`foto_sudo`).
    pub const SUDO: Grupos = Grupos(0b1_0000);

    /// Con ese grupo además.
    #[must_use]
    pub const fn con(self, grupo: Grupo) -> Grupos {
        Grupos(self.0 | grupo.bit())
    }

    /// Con los procesos además.
    #[must_use]
    pub const fn con_procesos(self) -> Grupos {
        Grupos(self.0 | Self::BIT_PROCESOS)
    }

    #[must_use]
    pub const fn contiene(self, grupo: Grupo) -> bool {
        self.0 & grupo.bit() != 0
    }

    #[must_use]
    pub const fn procesos(self) -> bool {
        self.0 & Self::BIT_PROCESOS != 0
    }

    /// Los grupos de entradas que lleva, en su orden.
    pub fn grupos(self) -> impl Iterator<Item = Grupo> {
        Grupo::TODOS
            .into_iter()
            .filter(move |grupo| self.contiene(*grupo))
    }

    /// El argumento de `agentes.sh foto` («ABCDF», en ese orden). E no va en él
    /// (es `foto_sudo`): `None` si lo lleva o si no lleva nada.
    #[must_use]
    pub fn como_argumento(self) -> Option<String> {
        if self.contiene(Grupo::E) || self.0 == 0 || self.0 & !0b10_1111 != 0 {
            return None;
        }
        let mut argumento: String = self.grupos().map(Grupo::letra).collect();
        if self.procesos() {
            argumento.push('F');
        }
        Some(argumento)
    }

    /// Lo contrario de [`Self::como_argumento`]: letras de «ABCDF» en ese orden,
    /// sin repetir y al menos una (lo valida también el script).
    #[must_use]
    pub fn de_argumento(argumento: &str) -> Option<Grupos> {
        const ORDEN: &str = "ABCDF";
        let mut grupos = Grupos::NINGUNO;
        let mut ultima = None;
        for letra in argumento.chars() {
            let posicion = ORDEN.find(letra)?;
            if ultima.is_some_and(|anterior| posicion <= anterior) {
                return None;
            }
            ultima = Some(posicion);
            grupos = match letra {
                'F' => grupos.con_procesos(),
                otra => grupos.con(Grupo::de_letra(otra)?),
            };
        }
        (grupos != Grupos::NINGUNO).then_some(grupos)
    }
}

impl Calculadora {
    /// El texto de la cabecera de la foto y de la preparación.
    #[must_use]
    pub const fn como_texto(self) -> &'static str {
        match self {
            Calculadora::Sha256sum => "sha256sum",
            Calculadora::Shasum => "shasum",
            Calculadora::No => "no",
        }
    }

    #[must_use]
    pub fn de_texto(texto: &str) -> Option<Calculadora> {
        match texto {
            "sha256sum" => Some(Calculadora::Sha256sum),
            "shasum" => Some(Calculadora::Shasum),
            "no" => Some(Calculadora::No),
            _ => None,
        }
    }
}

impl Tipo {
    /// La letra de la salida del script (`f d l o c x ?`).
    #[must_use]
    pub const fn letra(self) -> char {
        match self {
            Tipo::Fichero => 'f',
            Tipo::Directorio => 'd',
            Tipo::Enlace => 'l',
            Tipo::Otro => 'o',
            Tipo::Salida => 'c',
            Tipo::Raro => 'x',
            Tipo::NoLeido => '?',
        }
    }

    #[must_use]
    pub const fn de_letra(letra: char) -> Option<Tipo> {
        match letra {
            'f' => Some(Tipo::Fichero),
            'd' => Some(Tipo::Directorio),
            'l' => Some(Tipo::Enlace),
            'o' => Some(Tipo::Otro),
            'c' => Some(Tipo::Salida),
            'x' => Some(Tipo::Raro),
            '?' => Some(Tipo::NoLeido),
            _ => None,
        }
    }
}

// -------------------------------------------------------------------- foto

impl Foto {
    /// Solo los grupos de `grupos` (la foto rápida del arranque se compara con
    /// `antes.solo(Grupos::ARRANQUE)`).
    #[must_use]
    pub fn solo(&self, grupos: Grupos) -> Foto {
        Foto {
            epoca_host: self.epoca_host,
            calculadora: self.calculadora,
            grupos: self
                .grupos
                .iter()
                .filter(|(grupo, _)| grupos.contiene(**grupo))
                .map(|(grupo, estado)| (*grupo, estado.clone()))
                .collect(),
            entradas: self
                .entradas
                .iter()
                .filter(|(_, entrada)| grupos.contiene(entrada.grupo))
                .map(|(ruta, entrada)| (ruta.clone(), entrada.clone()))
                .collect(),
            sin_mirar: self
                .sin_mirar
                .iter()
                .filter(|(grupo, _)| grupos.contiene(**grupo))
                .map(|(grupo, cuantos)| (*grupo, *cuantos))
                .collect(),
        }
    }

    /// Le añade la foto E (de `foto_sudo`): su grupo, sus entradas y lo que
    /// quedó sin mirar. Lo que hubiera de E antes se sustituye.
    pub fn unir_e(&mut self, e: Foto) {
        self.grupos.remove(&Grupo::E);
        self.entradas.retain(|_, entrada| entrada.grupo != Grupo::E);
        self.sin_mirar.remove(&Grupo::E);
        if let Some(estado) = e.grupos.get(&Grupo::E) {
            self.grupos.insert(Grupo::E, estado.clone());
        }
        self.entradas.extend(
            e.entradas
                .into_iter()
                .filter(|(_, entrada)| entrada.grupo == Grupo::E),
        );
        if let Some(cuantos) = e.sin_mirar.get(&Grupo::E) {
            self.sin_mirar.insert(Grupo::E, *cuantos);
        }
    }
}

// ----------------------------------------------------------------- lectura

/// Las líneas de una salida del host o de un fichero de estado, con los topes de
/// tamaño y de líneas. Sin el salto de línea final, la última está a medias: la
/// salida no vale (`Incompleta`), y una vacía tampoco.
fn partir_lineas(bytes: &[u8]) -> Result<Vec<&[u8]>, ErrorFoto> {
    if bytes.len() > MAX_SALIDA {
        return Err(ErrorFoto::DemasiadoGrande);
    }
    let Some(cuerpo) = bytes.strip_suffix(b"\n") else {
        return Err(ErrorFoto::Incompleta);
    };
    let mut lineas = Vec::new();
    for linea in cuerpo.split(|byte| *byte == b'\n') {
        if lineas.len() == MAX_LINEAS {
            return Err(ErrorFoto::DemasiadoGrande);
        }
        lineas.push(linea);
    }
    Ok(lineas)
}

/// Los campos de una línea, separados por tabuladores.
fn campos(linea: &[u8]) -> Vec<&[u8]> {
    linea.split(|byte| *byte == b'\t').collect()
}

/// Un número natural en decimal, solo con cifras (ni signo ni espacios).
fn natural(campo: &[u8]) -> Option<u64> {
    if campo.is_empty() || campo.len() > 20 || !campo.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(campo).ok()?.parse().ok()
}

/// Un natural que cabe en `u32`.
fn natural_u32(campo: &[u8]) -> Option<u32> {
    u32::try_from(natural(campo)?).ok()
}

/// Un identificador de la base de datos: de 1 a `i64::MAX`.
fn identificador(campo: &[u8]) -> Option<i64> {
    i64::try_from(natural(campo)?).ok().filter(|id| *id > 0)
}

/// Una fecha (época en segundos), de 0 a [`MAX_EPOCA`].
fn epoca(campo: &[u8]) -> Option<i64> {
    i64::try_from(natural(campo)?)
        .ok()
        .filter(|epoca| *epoca <= MAX_EPOCA)
}

/// `-` es «no hay»; lo demás, lo que lea `leer`.
fn guion_o<T>(campo: &[u8], leer: impl FnOnce(&[u8]) -> Option<T>) -> Option<Option<T>> {
    if campo == b"-" {
        Some(None)
    } else {
        leer(campo).map(Some)
    }
}

/// Un SHA-256: exactamente 64 cifras hexadecimales en minúscula.
fn leer_sha(campo: &[u8]) -> Option<[u8; 32]> {
    fn cifra(byte: u8) -> Option<u8> {
        match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            _ => None,
        }
    }
    if campo.len() != 64 {
        return None;
    }
    let mut sha = [0u8; 32];
    for (byte, par) in sha.iter_mut().zip(campo.chunks_exact(2)) {
        *byte = (cifra(par[0])? << 4) | cifra(par[1])?;
    }
    Some(sha)
}

/// El SHA-256 en hexadecimal, como lo da el host.
fn sha_en_texto(sha: &[u8; 32]) -> String {
    sha.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// El grupo de una letra (un solo byte).
fn grupo_de(campo: &[u8]) -> Option<Grupo> {
    match campo {
        [letra] => Grupo::de_letra(char::from(*letra)),
        _ => None,
    }
}

/// El tipo de una letra (un solo byte).
fn tipo_de(campo: &[u8]) -> Option<Tipo> {
    match campo {
        [letra] => Tipo::de_letra(char::from(*letra)),
        _ => None,
    }
}

/// Un texto con un retorno de carro o un NUL no vale en ningún campo (el script
/// los cambia; un fichero de MAGI no los lleva).
fn tiene_prohibidos(campo: &[u8]) -> bool {
    campo.iter().any(|byte| matches!(byte, b'\r' | 0))
}

/// Una ruta de la foto (ver la gramática): de 1 a `max` bytes, empieza por `/`,
/// por `~/` o es `@` y un nombre de orden. Devuelve también si hubo que leerla
/// con `from_utf8_lossy` (dos nombres distintos pueden quedar iguales).
fn leer_ruta(campo: &[u8], max: usize) -> Option<(String, bool)> {
    if campo.is_empty() || campo.len() > max || tiene_prohibidos(campo) {
        return None;
    }
    let salida_de_orden = (2..=33).contains(&campo.len())
        && campo[0] == b'@'
        && campo[1..]
            .iter()
            .all(|byte| byte.is_ascii_lowercase() || *byte == b'_');
    if !(campo.starts_with(b"/") || campo.starts_with(b"~/") || salida_de_orden) {
        return None;
    }
    Some(match std::str::from_utf8(campo) {
        Ok(texto) => (texto.to_string(), false),
        Err(_) => (String::from_utf8_lossy(campo).into_owned(), true),
    })
}

/// El motivo de un grupo que no se pudo mirar: ASCII imprimible, espacios
/// incluidos, 64 bytes como mucho; `-` es «sin motivo».
fn leer_motivo(campo: &[u8]) -> Option<String> {
    if campo == b"-" {
        return Some(String::new());
    }
    let valido = !campo.is_empty()
        && campo.len() <= MAX_MOTIVO
        && campo.iter().all(|byte| matches!(byte, 0x20..=0x7e));
    valido.then(|| String::from_utf8_lossy(campo).into_owned())
}

/// El estado de un grupo (`ok` con `-`, o `no_disponible` con su motivo).
fn leer_estado_grupo(estado: &[u8], motivo: &[u8]) -> Option<EstadoGrupo> {
    match (estado, motivo) {
        (b"ok", b"-") => Some(EstadoGrupo::Ok),
        (b"no_disponible", motivo) => Some(EstadoGrupo::NoDisponible(leer_motivo(motivo)?)),
        _ => None,
    }
}

/// Una foto a medio leer: lo común a la salida del host y al fichero de estado.
#[derive(Debug, Default)]
struct FotoEnCurso {
    grupos: BTreeMap<Grupo, EstadoGrupo>,
    entradas: BTreeMap<String, EntradaFoto>,
    sin_mirar: BTreeMap<Grupo, u32>,
    /// Líneas de entradas de A a D y de E, para los topes (también las que se
    /// funden).
    entradas_ad: usize,
    entradas_e: usize,
}

impl FotoEnCurso {
    /// El estado de un grupo, una vez.
    fn grupo(&mut self, grupo: Grupo, estado: EstadoGrupo) -> Option<()> {
        if self.grupos.contains_key(&grupo) {
            return None;
        }
        self.grupos.insert(grupo, estado);
        Some(())
    }

    /// Cuenta una entrada para el tope de su grupo.
    fn contar(&mut self, grupo: Grupo) -> Option<()> {
        let (cuenta, tope) = if grupo == Grupo::E {
            (&mut self.entradas_e, MAX_ENTRADAS_E)
        } else {
            (&mut self.entradas_ad, MAX_ENTRADAS)
        };
        *cuenta += 1;
        (*cuenta <= tope).then_some(())
    }

    /// «Y N más sin mirar» de un grupo: si se repite, suma.
    fn sumar_sin_mirar(&mut self, grupo: Grupo, cuantos: u32) {
        let total = self.sin_mirar.entry(grupo).or_insert(0);
        *total = total.saturating_add(cuantos);
    }

    fn en_foto(self, epoca_host: i64, calculadora: Calculadora) -> Foto {
        Foto {
            epoca_host,
            calculadora,
            grupos: self.grupos,
            entradas: self.entradas,
            sin_mirar: self.sin_mirar,
        }
    }
}

/// La lectura de una salida de `foto` o `foto_sudo`, línea a línea.
struct LecturaSalida {
    pedidos: Grupos,
    calculadora: Calculadora,
    foto: FotoEnCurso,
    /// Rutas que se pueden repetir sin invalidar la foto (nombres raros y los
    /// leídos con `from_utf8_lossy`) y las que ya se fundieron (su `H` se
    /// ignora).
    ambiguas: HashSet<String>,
    fundidas: HashSet<String>,
    lineas_e: usize,
    procesos: Vec<Proceso>,
    procesos_mas: u32,
    procesos_huella: String,
    hubo_pn: bool,
    procesos_no_disponibles: bool,
    terminada: bool,
}

impl LecturaSalida {
    /// Una línea del cuerpo (la `numero`, contando la cabecera como 1).
    fn linea(&mut self, numero: usize, linea: &[u8]) -> Result<(), ErrorFoto> {
        let invalida = ErrorFoto::Invalida(numero);
        let leida = match campos(linea).as_slice() {
            [b"G", letra, estado, motivo] => self.leer_g(letra, estado, motivo),
            [b"E", letra, tipo, tamano, mtime, ruta] => {
                self.leer_e(letra, tipo, tamano, mtime, ruta)
            }
            [b"H", sha, ruta] => self.leer_h(sha, ruta),
            [b"R", letra, cuantos] => self.leer_r(letra, cuantos),
            [b"P", pid, inicio, argumentos] => self.leer_p(pid, inicio, argumentos),
            [b"PN", cuantos] => self.leer_pn(cuantos, b""),
            [b"PN", cuantos, huella] => self.leer_pn(cuantos, huella),
            [b"Q", b"no_disponible"] => self.leer_q(),
            [b"FIN", cuantas] => {
                let Some(cuantas) = natural(cuantas) else {
                    return Err(invalida);
                };
                if usize::try_from(cuantas).ok() != Some(self.lineas_e) {
                    return Err(ErrorFoto::Incompleta);
                }
                self.terminada = true;
                Some(())
            }
            _ => None,
        };
        leida.ok_or(invalida)
    }

    fn leer_g(&mut self, letra: &[u8], estado: &[u8], motivo: &[u8]) -> Option<()> {
        let grupo = grupo_de(letra).filter(|grupo| self.pedidos.contiene(*grupo))?;
        let estado = leer_estado_grupo(estado, motivo)?;
        self.foto.grupo(grupo, estado)
    }

    fn leer_e(
        &mut self,
        letra: &[u8],
        tipo: &[u8],
        tamano: &[u8],
        mtime: &[u8],
        ruta: &[u8],
    ) -> Option<()> {
        let grupo = grupo_de(letra).filter(|grupo| self.pedidos.contiene(*grupo))?;
        let tipo = tipo_de(tipo)?;
        let tamano = guion_o(tamano, natural)?;
        let mtime = guion_o(mtime, epoca)?;
        let (ruta, sin_utf8) = leer_ruta(ruta, MAX_RUTA)?;
        let ambigua = sin_utf8 || tipo == Tipo::Raro;
        self.lineas_e += 1;
        self.foto.contar(grupo)?;
        let entrada = EntradaFoto {
            grupo,
            tipo,
            tamano,
            mtime,
            sha256: None,
        };
        match self.foto.entradas.entry(ruta) {
            Entry::Vacant(hueco) => {
                if ambigua {
                    self.ambiguas.insert(hueco.key().clone());
                }
                hueco.insert(entrada);
            }
            Entry::Occupied(mut ocupada) => {
                // Una ruta repetida solo vale si alguna de las dos no se puede
                // distinguir de la otra: se funden en un nombre raro sin datos.
                let fundible = ambigua || self.ambiguas.contains(ocupada.key());
                if !fundible || ocupada.get().grupo != grupo {
                    return None;
                }
                ocupada.insert(EntradaFoto {
                    grupo,
                    tipo: Tipo::Raro,
                    tamano: None,
                    mtime: None,
                    sha256: None,
                });
                self.fundidas.insert(ocupada.key().clone());
            }
        }
        Some(())
    }

    fn leer_h(&mut self, sha: &[u8], ruta: &[u8]) -> Option<()> {
        if self.calculadora == Calculadora::No {
            return None;
        }
        let sha = leer_sha(sha)?;
        let (ruta, _) = leer_ruta(ruta, MAX_RUTA)?;
        if self.fundidas.contains(&ruta) {
            return Some(());
        }
        let entrada = self.foto.entradas.get_mut(&ruta)?;
        let con_sha = matches!(entrada.tipo, Tipo::Fichero | Tipo::Enlace | Tipo::Salida);
        if !con_sha || entrada.sha256.is_some() {
            return None;
        }
        entrada.sha256 = Some(sha);
        Some(())
    }

    fn leer_r(&mut self, letra: &[u8], cuantos: &[u8]) -> Option<()> {
        let grupo = grupo_de(letra).filter(|grupo| self.pedidos.contiene(*grupo))?;
        self.foto.sumar_sin_mirar(grupo, natural_u32(cuantos)?);
        Some(())
    }

    fn leer_p(&mut self, pid: &[u8], inicio: &[u8], argumentos: &[u8]) -> Option<()> {
        if !self.pedidos.procesos()
            || self.procesos_no_disponibles
            || self.procesos.len() == MAX_PROCESOS
            || argumentos.len() > MAX_ARGUMENTOS
            || tiene_prohibidos(argumentos)
        {
            return None;
        }
        let pid = natural_u32(pid).filter(|pid| *pid > 0)?;
        let inicio_epoca = epoca(inicio)?;
        self.procesos.push(Proceso {
            pid,
            inicio_epoca,
            args: String::from_utf8_lossy(argumentos).into_owned(),
        });
        Some(())
    }

    fn leer_pn(&mut self, cuantos: &[u8], huella: &[u8]) -> Option<()> {
        if !self.pedidos.procesos() || self.hubo_pn || self.procesos_no_disponibles {
            return None;
        }
        self.procesos_mas = natural_u32(cuantos)?;
        if !huella.is_empty() {
            let texto = std::str::from_utf8(huella).ok()?;
            if texto.is_empty()
                || texto.len() > 128
                || !texto
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            {
                return None;
            }
            self.procesos_huella = texto.to_string();
        }
        self.hubo_pn = true;
        Some(())
    }

    fn leer_q(&mut self) -> Option<()> {
        if !self.pedidos.procesos()
            || self.procesos_no_disponibles
            || self.hubo_pn
            || !self.procesos.is_empty()
        {
            return None;
        }
        self.procesos_no_disponibles = true;
        Some(())
    }

    /// Lo leído, si la salida llegó entera: con `FIN` y con el `G` de cada
    /// grupo pedido.
    fn acabar(self, epoca_host: i64) -> Result<(Foto, Option<Procesos>), ErrorFoto> {
        if !self.terminada
            || self
                .pedidos
                .grupos()
                .any(|grupo| !self.foto.grupos.contains_key(&grupo))
        {
            return Err(ErrorFoto::Incompleta);
        }
        let procesos = self.pedidos.procesos().then_some(Procesos {
            disponible: !self.procesos_no_disponibles,
            lista: self.procesos,
            mas: self.procesos_mas,
            huella: self.procesos_huella,
        });
        Ok((self.foto.en_foto(epoca_host, self.calculadora), procesos))
    }
}

/// Lee la salida de `agentes.sh foto` o `foto_sudo` (gramática y reglas de
/// arriba), con los grupos que se pidieron: la foto y, si se pidieron, los
/// procesos (`None` si no). Es entrada no fiable: con cualquier cosa rara, o si
/// no llegó entera, da un error y nunca una foto vacía; nunca hay pánico. La
/// salida de `foto_sudo` llega ya sin su `MAGI-LISTO`.
pub fn parsear_salida(
    bytes: &[u8],
    pedidos: Grupos,
) -> Result<(Foto, Option<Procesos>), ErrorFoto> {
    let lineas = partir_lineas(bytes)?;
    let (cabecera, cuerpo) = lineas.split_first().ok_or(ErrorFoto::Incompleta)?;
    let (epoca_host, calculadora) = match campos(cabecera).as_slice() {
        [b"MAGI-FOTO", b"1", epoca_host, calculadora] => (
            epoca(epoca_host).ok_or(ErrorFoto::Invalida(1))?,
            std::str::from_utf8(calculadora)
                .ok()
                .and_then(Calculadora::de_texto)
                .ok_or(ErrorFoto::Invalida(1))?,
        ),
        [b"MAGI-FOTO", ..] => return Err(ErrorFoto::Invalida(1)),
        _ => return Err(ErrorFoto::Incompleta),
    };
    let mut lectura = LecturaSalida {
        pedidos,
        calculadora,
        foto: FotoEnCurso::default(),
        ambiguas: HashSet::new(),
        fundidas: HashSet::new(),
        lineas_e: 0,
        procesos: Vec::new(),
        procesos_mas: 0,
        procesos_huella: String::new(),
        hubo_pn: false,
        procesos_no_disponibles: false,
        terminada: false,
    };
    for (indice, linea) in cuerpo.iter().enumerate() {
        // La cabecera es la línea 1.
        let numero = indice + 2;
        if lectura.terminada {
            return Err(ErrorFoto::Invalida(numero));
        }
        lectura.linea(numero, linea)?;
    }
    lectura.acabar(epoca_host)
}

// -------------------------------------------------------------- comparación

/// En qué se diferencian dos entradas de la misma ruta (ver «Comparación»).
fn diferencias(antes: &EntradaFoto, despues: &EntradaFoto) -> Aspectos {
    let mut aspectos = Aspectos::default();
    if antes.tipo != despues.tipo {
        aspectos.tipo = true;
        return aspectos;
    }
    if antes.tipo == Tipo::Directorio {
        return aspectos;
    }
    // Lo que falta en una de las dos no cuenta como cambio.
    fn distintos<T: PartialEq>(a: Option<T>, b: Option<T>) -> bool {
        matches!((a, b), (Some(a), Some(b)) if a != b)
    }
    let mismo_sha = matches!((antes.sha256, despues.sha256), (Some(a), Some(b)) if a == b);
    if !mismo_sha {
        // Con el mismo SHA-256 nada cuenta, tampoco la fecha.
        aspectos.contenido = distintos(antes.sha256, despues.sha256);
        aspectos.tamano = distintos(antes.tamano, despues.tamano);
        aspectos.fecha = distintos(antes.mtime, despues.mtime);
    }
    aspectos
}

/// La entrada de `ruta` en `foto`, si es de un grupo que se compara.
fn comparable<'f>(foto: &'f Foto, ruta: &str, grupos: &[Grupo]) -> Option<&'f EntradaFoto> {
    foto.entradas
        .get(ruta)
        .filter(|entrada| grupos.contains(&entrada.grupo))
}

/// Compara dos fotos en los grupos `grupos` (ver «Comparación» arriba): solo
/// en los grupos `ok` en las dos; los demás, a `grupos_sin_comprobar`. Los
/// cambios salen por grupo y ruta, con la ruta ya saneada y acotada.
#[must_use]
pub fn comparar(antes: &Foto, despues: &Foto, grupos: Grupos) -> Comparacion {
    let esta_bien =
        |foto: &Foto, grupo: Grupo| matches!(foto.grupos.get(&grupo), Some(EstadoGrupo::Ok));
    let (comparables, grupos_sin_comprobar): (Vec<Grupo>, Vec<Grupo>) = grupos
        .grupos()
        .partition(|grupo| esta_bien(antes, *grupo) && esta_bien(despues, *grupo));
    let rutas: BTreeSet<&String> = antes
        .entradas
        .iter()
        .chain(&despues.entradas)
        .filter(|(_, entrada)| comparables.contains(&entrada.grupo))
        .map(|(ruta, _)| ruta)
        .collect();
    let mut cambios: Vec<(Grupo, &String, ClaseCambio, Aspectos)> = Vec::new();
    let mut no_leidas = Vec::new();
    for ruta in rutas {
        let a = comparable(antes, ruta, &comparables);
        let d = comparable(despues, ruta, &comparables);
        if [a, d]
            .into_iter()
            .flatten()
            .any(|entrada| entrada.tipo == Tipo::NoLeido)
        {
            no_leidas.push(ruta.clone());
            continue;
        }
        let nada = Aspectos::default();
        match (a, d) {
            (None, Some(d)) => cambios.push((d.grupo, ruta, ClaseCambio::Nuevo, nada)),
            (Some(a), None) => cambios.push((a.grupo, ruta, ClaseCambio::Borrado, nada)),
            (Some(a), Some(d)) => {
                let aspectos = diferencias(a, d);
                if aspectos != nada {
                    cambios.push((d.grupo, ruta, ClaseCambio::Cambiado, aspectos));
                }
            }
            (None, None) => {}
        }
    }
    // Las rutas ya van en orden: por grupo, sin perderlo.
    cambios.sort_by_key(|(grupo, ..)| *grupo);
    let sin_mirar = comparables.iter().fold(0u32, |total, grupo| {
        let de = |foto: &Foto| foto.sin_mirar.get(grupo).copied().unwrap_or(0);
        total.saturating_add(de(antes).max(de(despues)))
    });
    let sin_hash = !comparables.is_empty()
        && (antes.calculadora == Calculadora::No || despues.calculadora == Calculadora::No);
    Comparacion {
        cambios: cambios
            .into_iter()
            .map(|(grupo, ruta, clase, aspectos)| CambioFoto {
                clase,
                grupo,
                ruta: limpio(ruta, MAX_RUTA_RESUMEN),
                aspectos,
            })
            .collect(),
        grupos_sin_comprobar,
        no_leidas,
        sin_mirar,
        sin_hash,
    }
}

/// El aviso del arranque de una petición de sudo (informe §7.6): lo que cambió
/// desde la base en los grupos que se comparan antes de la contraseña (A, B y,
/// desde la revisión de cierre, C), 20 como mucho y cuántos más. Con `comparacion` en
/// `None` no hay foto con la que comparar (`sin_foto_de_antes`); con grupos sin
/// comprobar, `no_comprobado`.
#[must_use]
pub fn aviso_de_arranque(comparacion: Option<&Comparacion>) -> AvisoArranque {
    let Some(comparacion) = comparacion else {
        return AvisoArranque {
            sin_foto_de_antes: true,
            ..AvisoArranque::default()
        };
    };
    let cambios: Vec<CambioFoto> = comparacion
        .cambios
        .iter()
        .take(MAX_CAMBIOS_AVISO)
        .cloned()
        .collect();
    AvisoArranque {
        sin_foto_de_antes: false,
        no_comprobado: !comparacion.grupos_sin_comprobar.is_empty(),
        mas: u32::try_from(comparacion.cambios.len() - cambios.len()).unwrap_or(u32::MAX),
        cambios,
        ..AvisoArranque::default()
    }
}

// ------------------------------------- procesos vivos antes de la contraseña

/// Los procesos vivos que la persona ya vio y aprobó en un aviso del arranque
/// (o que se aceptaron con la base del host): por pid e inicio, el «y N más»
/// que el host no llegó a dar y si no los pudo dar. Decisión de Hector del 19
/// dic 2026: antes de mandar una contraseña de sudo a un host con vía libre,
/// los procesos del usuario que empezaron durante la vía libre y siguen vivos
/// cuentan como un cambio del arranque (un proceso vivo del mismo uid puede
/// leer la contraseña del `exec` por `/proc/<pid>/fd`), salvo los que la
/// persona ya vio ([`procesos_nuevos`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProcesosVistos {
    pub conocidos: BTreeSet<(u32, i64)>,
    pub mas: u32,
    pub sin_comprobar: bool,
    /// Huella del «y N más» que se vio (Fase 18c).
    pub huella: String,
}

impl ProcesosVistos {
    /// Lo que queda visto al aprobar con un aviso que enseña estos procesos:
    /// todos los de la lista (también los que no cupieron en los 20 del aviso,
    /// que salen como «y N más»), el «y N más» del host y, si no los pudo dar,
    /// eso (sin lista).
    #[must_use]
    pub fn de(procesos: Option<&Procesos>) -> ProcesosVistos {
        match procesos {
            Some(procesos) if procesos.disponible => ProcesosVistos {
                conocidos: procesos
                    .lista
                    .iter()
                    .map(|proceso| (proceso.pid, proceso.inicio_epoca))
                    .collect(),
                mas: procesos.mas,
                sin_comprobar: false,
                huella: procesos.huella.clone(),
            },
            _ => ProcesosVistos {
                sin_comprobar: true,
                ..ProcesosVistos::default()
            },
        }
    }

    /// Junta lo visto en dos sitios (dos vías libres del mismo host): un
    /// proceso visto en cualquiera está visto.
    pub fn unir(&mut self, otros: &ProcesosVistos) {
        self.conocidos.extend(otros.conocidos.iter().copied());
        self.mas = self.mas.max(otros.mas);
        self.sin_comprobar |= otros.sin_comprobar;
        if self.huella.is_empty() {
            self.huella.clone_from(&otros.huella);
        } else if !otros.huella.is_empty() && self.huella != otros.huella {
            // Dos vistas con la misma cuenta y distinta huella no permiten
            // aceptar una sola: se pierde la huella y se compara por cuenta.
            self.huella.clear();
        }
    }
}

/// Los procesos de una foto rápida que la persona no ha visto aún
/// ([`procesos_nuevos`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProcesosNuevos {
    /// Sin tapar (son entrada no fiable): se tapan al ponerlos en el aviso
    /// ([`con_procesos`]).
    pub lista: Vec<Proceso>,
    /// El «y N más» del host, si pasa del que ya se vio.
    pub mas: u32,
    /// El host no pudo dar sus procesos y la persona no lo había visto así.
    pub sin_comprobar: bool,
}

impl ProcesosNuevos {
    /// ¿Cuenta como un cambio del arranque?
    #[must_use]
    pub fn hay(&self) -> bool {
        !self.lista.is_empty() || self.mas > 0 || self.sin_comprobar
    }
}

/// Lo que cuenta como cambio en los procesos de la foto rápida (`actuales`, el
/// grupo F desde el inicio de la vía libre) frente a lo ya visto: cualquier
/// proceso que no esté entre los vistos (por pid e inicio); un «y N más» mayor
/// que el visto; y que el host no los dé (o no se pidieran: `None`) si lo visto
/// no lo decía ya. Lo que ya estaba en el aviso que vio la persona no vuelve a
/// contar: si no, aprobar con el aviso a la vista daría un aviso nuevo cada vez.
#[must_use]
pub fn procesos_nuevos(vistos: &ProcesosVistos, actuales: Option<&Procesos>) -> ProcesosNuevos {
    let Some(actuales) = actuales.filter(|procesos| procesos.disponible) else {
        return ProcesosNuevos {
            sin_comprobar: !vistos.sin_comprobar,
            ..ProcesosNuevos::default()
        };
    };
    let huella_cambia = actuales.mas > 0
        && actuales.mas == vistos.mas
        && !vistos.huella.is_empty()
        && !actuales.huella.is_empty()
        && actuales.huella != vistos.huella;
    ProcesosNuevos {
        lista: actuales
            .lista
            .iter()
            .filter(|proceso| {
                !vistos
                    .conocidos
                    .contains(&(proceso.pid, proceso.inicio_epoca))
            })
            .cloned()
            .collect(),
        mas: if actuales.mas > vistos.mas || huella_cambia {
            actuales.mas
        } else {
            0
        },
        sin_comprobar: false,
    }
}

/// El aviso del arranque con los procesos nuevos: 20 como mucho, con los
/// argumentos tapados antes de recortarlos (como en el resumen, T165), y los
/// que no caben más el «y N más» del host en `procesos_mas`.
#[must_use]
pub fn con_procesos(mut aviso: AvisoArranque, nuevos: &ProcesosNuevos) -> AvisoArranque {
    aviso.procesos = nuevos
        .lista
        .iter()
        .take(MAX_PROCESOS_RESUMEN)
        .map(proceso_vivo)
        .collect();
    aviso.procesos_mas =
        cuantos_mas(nuevos.lista.len(), aviso.procesos.len()).saturating_add(nuevos.mas);
    aviso.procesos_sin_comprobar = nuevos.sin_comprobar;
    aviso
}

/// ¿Puede haber un proceso vivo de la vía libre según esta foto (alguno en la
/// lista, un «y N más» o el host sin darlos)? En el cierre, con alguno, la foto
/// E de después va sin la contraseña guardada (`sudo -n`): ya no hay nadie que
/// apruebe viéndolos.
#[must_use]
pub fn quiza_procesos_vivos(procesos: Option<&Procesos>) -> bool {
    procesos.is_none_or(|procesos| {
        !procesos.disponible || !procesos.lista.is_empty() || procesos.mas > 0
    })
}

// ------------------------------------------------------ fichero de estado

/// La foto de antes, tal como queda en el fichero de estado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FotoGuardada {
    /// Aún no se intentó (no hubo acción que la pidiera).
    NoTomada,
    /// Se intentó y no se pudo: el resumen dirá «sin foto de antes».
    Fallida,
    Tomada(Foto),
}

/// Lo que se guarda de una vía libre en un host (`foto-<modo>-<host>.tsv`), para
/// cerrarla igual tras un reinicio del servidor (informe §7.12; H4 del diseño).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EstadoGuardado {
    pub modo_id: i64,
    pub host_id: i64,
    /// El nombre del host, saneado (255 como mucho): solo para leer.
    pub host: String,
    pub desde_epoca: i64,
    /// La firma del modo (`caduca_en` y `renovado_en`), para la regla de
    /// continuidad al arrancar.
    pub caduca_en: String,
    pub renovado_en: Option<String>,
    pub foto_antes: FotoGuardada,
    /// La E de antes, si se tomó.
    pub foto_e: Option<Foto>,
    /// Desde cuándo cuentan los procesos (época del host, la de la foto de
    /// antes menos 2 s).
    pub procesos_desde: Option<i64>,
    pub recuentos: RecuentosLibre,
    pub sudo_ventana: bool,
    /// 50 como mucho cada una.
    pub rutas_escritas: Vec<String>,
    pub acciones: Vec<String>,
    pub snippets: Vec<String>,
    pub agentes: Vec<String>,
}

/// Un texto tal como va en un campo del fichero de estado: sin tabuladores,
/// saltos, retornos ni NUL (pasan a `?`) y acotado a `max` bytes.
fn campo_fichero(texto: &str, max: usize) -> String {
    let limpio: String = texto
        .chars()
        .map(|c| {
            if matches!(c, '\t' | '\n' | '\r' | '\0') {
                '?'
            } else {
                c
            }
        })
        .collect();
    acotar(&limpio, max)
}

/// Una época tal como va al fichero: dentro de lo que el lector acepta.
fn epoca_fichero(epoca: i64) -> i64 {
    epoca.clamp(0, MAX_EPOCA)
}

/// El motivo de un grupo tal como va al fichero: ASCII imprimible (lo demás,
/// `?`), 64 bytes como mucho y `-` si no hay.
fn motivo_fichero(motivo: &str) -> String {
    if motivo.is_empty() {
        return "-".to_string();
    }
    motivo
        .chars()
        .map(|c| if matches!(c, ' '..='~') { c } else { '?' })
        .take(MAX_MOTIVO)
        .collect()
}

/// Escribe las líneas `G`, `R` y `F` de una foto (con el `sufijo` `E`, las de la
/// foto E y solo de su grupo).
fn escribir_foto(cuerpo: &mut Vec<String>, foto: &Foto, sufijo: &str) {
    let entra = |grupo: Grupo| sufijo.is_empty() || grupo == Grupo::E;
    for (grupo, estado) in foto.grupos.iter().filter(|(grupo, _)| entra(**grupo)) {
        let letra = grupo.letra();
        cuerpo.push(match estado {
            EstadoGrupo::Ok => format!("G{sufijo}\t{letra}\tok\t-"),
            EstadoGrupo::NoDisponible(motivo) => format!(
                "G{sufijo}\t{letra}\tno_disponible\t{}",
                motivo_fichero(motivo)
            ),
        });
    }
    for (grupo, cuantos) in foto.sin_mirar.iter().filter(|(grupo, _)| entra(**grupo)) {
        cuerpo.push(format!("R{sufijo}\t{}\t{cuantos}", grupo.letra()));
    }
    for (ruta, entrada) in foto.entradas.iter().filter(|(_, e)| entra(e.grupo)) {
        let tamano = entrada
            .tamano
            .map_or_else(|| "-".to_string(), |t| t.to_string());
        let mtime = entrada
            .mtime
            .filter(|m| (0..=MAX_EPOCA).contains(m))
            .map_or_else(|| "-".to_string(), |m| m.to_string());
        // Solo los tipos que lo llevan (si no, el lector no lo aceptaría).
        let sha = entrada
            .sha256
            .as_ref()
            .filter(|_| matches!(entrada.tipo, Tipo::Fichero | Tipo::Enlace | Tipo::Salida))
            .map_or_else(|| "-".to_string(), sha_en_texto);
        cuerpo.push(format!(
            "F{sufijo}\t{}\t{}\t{tamano}\t{mtime}\t{sha}\t{}",
            entrada.grupo.letra(),
            entrada.tipo.letra(),
            campo_fichero(ruta, MAX_RUTA_GUARDADA)
        ));
    }
}

/// Lo que dice la línea `M foto`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CabeceraFoto {
    NoTomada,
    Fallida,
    Tomada(i64, Calculadora),
}

/// La lectura de un fichero de estado, línea a línea.
#[derive(Debug, Default)]
struct LecturaFichero {
    modo_id: Option<i64>,
    host: Option<(i64, String)>,
    desde_epoca: Option<i64>,
    firma: Option<(String, Option<String>)>,
    foto: Option<CabeceraFoto>,
    procesos_desde: Option<Option<i64>>,
    foto_e: Option<(i64, Calculadora)>,
    antes: FotoEnCurso,
    e: FotoEnCurso,
    recuentos: Option<(RecuentosLibre, bool)>,
    rutas_escritas: Vec<String>,
    acciones: Vec<String>,
    snippets: Vec<String>,
    agentes: Vec<String>,
    /// Ya salió una línea que no es `M`.
    tras_la_cabecera: bool,
    terminado: bool,
}

/// Pone un valor que solo puede salir una vez.
fn una_vez<T>(hueco: &mut Option<T>, valor: T) -> Option<()> {
    if hueco.is_some() {
        return None;
    }
    *hueco = Some(valor);
    Some(())
}

/// Un texto libre del fichero (nombre, ruta escrita o fecha): de 0 a `max`
/// bytes, sin retornos ni NUL; lo que no sea UTF-8, con `from_utf8_lossy`.
fn texto_fichero(campo: &[u8], max: usize) -> Option<String> {
    (campo.len() <= max && !tiene_prohibidos(campo))
        .then(|| String::from_utf8_lossy(campo).into_owned())
}

/// Una calculadora escrita en un campo.
fn calculadora_de(campo: &[u8]) -> Option<Calculadora> {
    std::str::from_utf8(campo)
        .ok()
        .and_then(Calculadora::de_texto)
}

/// Una lista del fichero, 50 como mucho.
fn a_la_lista(lista: &mut Vec<String>, campo: &[u8], max: usize) -> Option<()> {
    if lista.len() == MAX_LISTA_GUARDADA {
        return None;
    }
    lista.push(texto_fichero(campo, max)?);
    Some(())
}

impl LecturaFichero {
    /// Una línea del cuerpo; `previas` son las del cuerpo que ya se leyeron.
    fn linea(&mut self, numero: usize, linea: &[u8], previas: usize) -> Result<(), ErrorFoto> {
        let campos = campos(linea);
        if let [b"FIN", cuantas] = campos.as_slice() {
            let Some(cuantas) = natural(cuantas) else {
                return Err(ErrorFoto::Invalida(numero));
            };
            if usize::try_from(cuantas).ok() != Some(previas) {
                return Err(ErrorFoto::Incompleta);
            }
            self.terminado = true;
            return Ok(());
        }
        self.leer(&campos).ok_or(ErrorFoto::Invalida(numero))
    }

    fn leer(&mut self, campos: &[&[u8]]) -> Option<()> {
        // Las `M` van antes que todo lo demás: así una foto solo se lee si su
        // `M` ya dijo que se tomó.
        if let [b"M", resto @ ..] = campos {
            return if self.tras_la_cabecera {
                None
            } else {
                self.leer_m(resto)
            };
        }
        self.tras_la_cabecera = true;
        match campos {
            [b"G" | b"R" | b"F", ..] if !matches!(self.foto, Some(CabeceraFoto::Tomada(..))) => {
                None
            }
            [b"GE" | b"RE" | b"FE", ..] if self.foto_e.is_none() => None,
            [b"G", letra, estado, motivo] => self
                .antes
                .grupo(grupo_de(letra)?, leer_estado_grupo(estado, motivo)?),
            [b"GE", b"E", estado, motivo] => {
                self.e.grupo(Grupo::E, leer_estado_grupo(estado, motivo)?)
            }
            [b"R", letra, cuantos] => {
                self.antes
                    .sumar_sin_mirar(grupo_de(letra)?, natural_u32(cuantos)?);
                Some(())
            }
            [b"RE", b"E", cuantos] => {
                self.e.sumar_sin_mirar(Grupo::E, natural_u32(cuantos)?);
                Some(())
            }
            [b"F", letra, tipo, tamano, mtime, sha, ruta] => {
                let grupo = grupo_de(letra)?;
                leer_f(&mut self.antes, grupo, [tipo, tamano, mtime, sha, ruta])
            }
            [b"FE", b"E", tipo, tamano, mtime, sha, ruta] => {
                leer_f(&mut self.e, Grupo::E, [tipo, tamano, mtime, sha, ruta])
            }
            [b"C", numeros @ ..] => self.leer_c(numeros),
            [b"W", ruta] => a_la_lista(&mut self.rutas_escritas, ruta, MAX_RUTA),
            [b"A", accion] => a_la_lista(&mut self.acciones, accion, MAX_NOMBRE_GUARDADO),
            [b"S", snippet] => a_la_lista(&mut self.snippets, snippet, MAX_NOMBRE_GUARDADO),
            [b"N", agente] => a_la_lista(&mut self.agentes, agente, MAX_NOMBRE_GUARDADO),
            _ => None,
        }
    }

    fn leer_m(&mut self, campos: &[&[u8]]) -> Option<()> {
        match campos {
            [b"modo", id] => una_vez(&mut self.modo_id, identificador(id)?),
            [b"host", id, nombre] => una_vez(
                &mut self.host,
                (
                    identificador(id)?,
                    texto_fichero(nombre, MAX_NOMBRE_GUARDADO)?,
                ),
            ),
            [b"desde", desde] => una_vez(&mut self.desde_epoca, epoca(desde)?),
            [b"firma", caduca, renovado] => {
                let caduca = texto_fichero(caduca, MAX_FECHA)?;
                let renovado = if *renovado == b"-" {
                    None
                } else {
                    Some(texto_fichero(renovado, MAX_FECHA)?)
                };
                una_vez(&mut self.firma, (caduca, renovado))
            }
            [b"foto", b"no_tomada", b"-"] => una_vez(&mut self.foto, CabeceraFoto::NoTomada),
            [b"foto", b"fallida", b"-"] => una_vez(&mut self.foto, CabeceraFoto::Fallida),
            [b"foto", epoca_host, calculadora] => una_vez(
                &mut self.foto,
                CabeceraFoto::Tomada(epoca(epoca_host)?, calculadora_de(calculadora)?),
            ),
            [b"procesos_desde", desde] => una_vez(&mut self.procesos_desde, guion_o(desde, epoca)?),
            [b"foto_e", epoca_host, calculadora] => una_vez(
                &mut self.foto_e,
                (epoca(epoca_host)?, calculadora_de(calculadora)?),
            ),
            _ => None,
        }
    }

    fn leer_c(&mut self, numeros: &[&[u8]]) -> Option<()> {
        let [lecturas, ordenes, ordenes_libres, escrituras, acciones, snippets, sudo, ventana] =
            numeros
        else {
            return None;
        };
        let sudo_ventana = match *ventana {
            b"0" => false,
            b"1" => true,
            _ => return None,
        };
        let recuentos = RecuentosLibre {
            lecturas: natural_u32(lecturas)?,
            ordenes: natural_u32(ordenes)?,
            ordenes_libres: natural_u32(ordenes_libres)?,
            escrituras: natural_u32(escrituras)?,
            acciones: natural_u32(acciones)?,
            snippets: natural_u32(snippets)?,
            sudo: natural_u32(sudo)?,
        };
        una_vez(&mut self.recuentos, (recuentos, sudo_ventana))
    }

    fn acabar(self) -> Result<EstadoGuardado, ErrorFoto> {
        let (
            true,
            Some(modo_id),
            Some((host_id, host)),
            Some(desde_epoca),
            Some((caduca_en, renovado_en)),
            Some(foto),
            Some(procesos_desde),
            Some((recuentos, sudo_ventana)),
        ) = (
            self.terminado,
            self.modo_id,
            self.host,
            self.desde_epoca,
            self.firma,
            self.foto,
            self.procesos_desde,
            self.recuentos,
        )
        else {
            return Err(ErrorFoto::Incompleta);
        };
        let foto_antes = match foto {
            CabeceraFoto::NoTomada => FotoGuardada::NoTomada,
            CabeceraFoto::Fallida => FotoGuardada::Fallida,
            CabeceraFoto::Tomada(epoca_host, calculadora) => {
                FotoGuardada::Tomada(self.antes.en_foto(epoca_host, calculadora))
            }
        };
        let foto_e = self
            .foto_e
            .map(|(epoca_host, calculadora)| self.e.en_foto(epoca_host, calculadora));
        Ok(EstadoGuardado {
            modo_id,
            host_id,
            host,
            desde_epoca,
            caduca_en,
            renovado_en,
            foto_antes,
            foto_e,
            procesos_desde,
            recuentos,
            sudo_ventana,
            rutas_escritas: self.rutas_escritas,
            acciones: self.acciones,
            snippets: self.snippets,
            agentes: self.agentes,
        })
    }
}

/// Una línea `F` o `FE` (tipo, tamaño, fecha, SHA-256 y ruta), a su foto.
fn leer_f(foto: &mut FotoEnCurso, grupo: Grupo, campos: [&&[u8]; 5]) -> Option<()> {
    let [tipo, tamano, mtime, sha, ruta] = campos;
    let tipo = tipo_de(tipo)?;
    let tamano = guion_o(tamano, natural)?;
    let mtime = guion_o(mtime, epoca)?;
    let sha256 = guion_o(sha, leer_sha)?;
    if sha256.is_some() && !matches!(tipo, Tipo::Fichero | Tipo::Enlace | Tipo::Salida) {
        return None;
    }
    let (ruta, _) = leer_ruta(ruta, MAX_RUTA_GUARDADA)?;
    foto.contar(grupo)?;
    if foto.entradas.contains_key(&ruta) {
        return None;
    }
    foto.entradas.insert(
        ruta,
        EntradaFoto {
            grupo,
            tipo,
            tamano,
            mtime,
            sha256,
        },
    );
    Some(())
}

impl EstadoGuardado {
    /// El texto del fichero (ver «El fichero de estado» arriba). Lo que salga
    /// de aquí lo lee siempre [`Self::de_texto`]: los textos se sanean y se
    /// acotan, y las listas se quedan en 50.
    #[must_use]
    pub fn a_texto(&self) -> String {
        let mut cuerpo = vec![
            format!("M\tmodo\t{}", self.modo_id),
            format!(
                "M\thost\t{}\t{}",
                self.host_id,
                campo_fichero(&self.host, MAX_NOMBRE_GUARDADO)
            ),
            format!("M\tdesde\t{}", epoca_fichero(self.desde_epoca)),
            format!(
                "M\tfirma\t{}\t{}",
                campo_fichero(&self.caduca_en, MAX_FECHA),
                self.renovado_en
                    .as_deref()
                    .map_or_else(|| "-".to_string(), |r| campo_fichero(r, MAX_FECHA))
            ),
            match &self.foto_antes {
                FotoGuardada::NoTomada => "M\tfoto\tno_tomada\t-".to_string(),
                FotoGuardada::Fallida => "M\tfoto\tfallida\t-".to_string(),
                FotoGuardada::Tomada(foto) => format!(
                    "M\tfoto\t{}\t{}",
                    epoca_fichero(foto.epoca_host),
                    foto.calculadora.como_texto()
                ),
            },
            format!(
                "M\tprocesos_desde\t{}",
                self.procesos_desde
                    .map_or_else(|| "-".to_string(), |e| epoca_fichero(e).to_string())
            ),
        ];
        if let Some(e) = &self.foto_e {
            cuerpo.push(format!(
                "M\tfoto_e\t{}\t{}",
                epoca_fichero(e.epoca_host),
                e.calculadora.como_texto()
            ));
        }
        if let FotoGuardada::Tomada(foto) = &self.foto_antes {
            escribir_foto(&mut cuerpo, foto, "");
        }
        if let Some(e) = &self.foto_e {
            escribir_foto(&mut cuerpo, e, "E");
        }
        let r = &self.recuentos;
        cuerpo.push(format!(
            "C\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            r.lecturas,
            r.ordenes,
            r.ordenes_libres,
            r.escrituras,
            r.acciones,
            r.snippets,
            r.sudo,
            u8::from(self.sudo_ventana)
        ));
        for (tipo, lista, max) in [
            ("W", &self.rutas_escritas, MAX_RUTA),
            ("A", &self.acciones, MAX_NOMBRE_GUARDADO),
            ("S", &self.snippets, MAX_NOMBRE_GUARDADO),
            ("N", &self.agentes, MAX_NOMBRE_GUARDADO),
        ] {
            for texto in lista.iter().take(MAX_LISTA_GUARDADA) {
                cuerpo.push(format!("{tipo}\t{}", campo_fichero(texto, max)));
            }
        }
        let mut texto = String::from("MAGI-FOTO-LIBRE\t1\n");
        for linea in &cuerpo {
            texto.push_str(linea);
            texto.push('\n');
        }
        texto.push_str(&format!("FIN\t{}\n", cuerpo.len()));
        texto
    }

    /// Lee el fichero. Es entrada no fiable, con los topes de la salida del
    /// host: un fichero a medias, con algo de más o con algo raro es un error
    /// (y la vía libre cuenta como «sin foto de antes válida»), nunca un estado
    /// vacío; nunca hay pánico.
    pub fn de_texto(bytes: &[u8]) -> Result<EstadoGuardado, ErrorFoto> {
        let lineas = partir_lineas(bytes)?;
        let (cabecera, cuerpo) = lineas.split_first().ok_or(ErrorFoto::Incompleta)?;
        match campos(cabecera).as_slice() {
            [b"MAGI-FOTO-LIBRE", b"1"] => {}
            [b"MAGI-FOTO-LIBRE", ..] => return Err(ErrorFoto::Invalida(1)),
            _ => return Err(ErrorFoto::Incompleta),
        }
        let mut lectura = LecturaFichero::default();
        for (indice, linea) in cuerpo.iter().enumerate() {
            let numero = indice + 2;
            if lectura.terminado {
                return Err(ErrorFoto::Invalida(numero));
            }
            lectura.linea(numero, linea, indice)?;
        }
        lectura.acabar()
    }
}

/// Texto de una foto para guardarla dentro de una retención (mismo formato que
/// el fichero de estado, con cabeceras ficticias mínimas).
#[must_use]
pub fn foto_a_texto(foto: &Foto) -> String {
    EstadoGuardado {
        modo_id: 1,
        host_id: 1,
        host: "-".to_string(),
        desde_epoca: 0,
        caduca_en: String::new(),
        renovado_en: None,
        foto_antes: FotoGuardada::Tomada(foto.clone()),
        foto_e: None,
        procesos_desde: None,
        recuentos: RecuentosLibre::default(),
        sudo_ventana: false,
        rutas_escritas: Vec::new(),
        acciones: Vec::new(),
        snippets: Vec::new(),
        agentes: Vec::new(),
    }
    .a_texto()
}

/// Lee una foto guardada por [`foto_a_texto`].
pub fn foto_de_texto(bytes: &[u8]) -> Result<Foto, ErrorFoto> {
    match EstadoGuardado::de_texto(bytes)?.foto_antes {
        FotoGuardada::Tomada(foto) => Ok(foto),
        _ => Err(ErrorFoto::Incompleta),
    }
}

// ----------------------------------------------------------------- resumen

/// Cómo acabó la comprobación de un host al cerrar su vía libre.
#[derive(Debug, Clone, Copy)]
pub enum ResultadoCierre<'a> {
    /// Sin actividad: «nada» o «solo lectura», según `recuentos.lecturas`.
    SinActividad,
    /// No hubo foto de antes (fallida): no se compara, pero los procesos sí.
    SinFotoDeAntes { procesos: Option<&'a Procesos> },
    /// Comparada con la foto de antes.
    Comparada {
        comparacion: &'a Comparacion,
        procesos: Option<&'a Procesos>,
    },
    /// No se pudo mirar el host (tras el reintento), con el motivo.
    SinComprobar { motivo: &'a str },
    /// Se reintenta al minuto.
    Reintentando,
}

/// Lo que hace falta para el resumen de un host.
#[derive(Debug, Clone, Copy)]
pub struct DatosResumen<'a> {
    pub host_id: i64,
    pub host: &'a str,
    pub recuentos: RecuentosLibre,
    pub sudo_ventana: bool,
    pub rutas_escritas: &'a [String],
    pub acciones: &'a [String],
    pub snippets: &'a [String],
    pub resultado: ResultadoCierre<'a>,
}

/// El principio de `texto` de hasta `max` bytes, sin partir un carácter.
fn prefijo(texto: &str, max: usize) -> &str {
    if texto.len() <= max {
        return texto;
    }
    let mut fin = max;
    while !texto.is_char_boundary(fin) {
        fin -= 1;
    }
    texto.get(..fin).unwrap_or_default()
}

/// Recorta a `max` bytes como mucho, en una frontera de carácter y con `…` si
/// faltó algo.
fn acotar(texto: &str, max: usize) -> String {
    if texto.len() <= max {
        return texto.to_string();
    }
    let mut recortado = prefijo(texto, max.saturating_sub('…'.len_utf8())).to_string();
    recortado.push('…');
    recortado
}

/// Un texto del host o del inventario tal como va a una ventana: sin controles
/// ni marcas que reordenan o esconden texto (`app::agentes::limpiar`, la lista
/// de `es_marca_peligrosa`) y acotado a `max` bytes. Solo mira un prefijo (el
/// coste no depende de lo largo que sea); si lo cortó, acaba en `…`.
fn limpio(texto: &str, max: usize) -> String {
    // Con el doble de bytes (y algo más), lo limpio pasa de `max` aunque cada
    // carácter de cuatro bytes se cambie por uno de tres: `acotar` pone el `…`.
    let mirado = prefijo(texto, max.saturating_mul(2).saturating_add(8));
    acotar(&limpiar(mirado), max)
}

/// Los argumentos de un proceso tal como van al resumen (T165): primero se
/// tapan, después se limpian y al final se recortan a
/// [`MAX_ARGUMENTOS_RESUMEN`] caracteres, sin dejar media marca de tapado.
fn argumentos_para_ventana(argumentos: &str) -> String {
    let mirado = prefijo(argumentos, MAX_ARGUMENTOS);
    let cortado = mirado.len() < argumentos.len();
    let limpio = limpiar(&tapar(mirado).texto);
    let caracteres = limpio.chars().count();
    if caracteres <= MAX_ARGUMENTOS_RESUMEN && !cortado {
        return limpio;
    }
    // Lo que cabe con el `…` detrás.
    let mut fin = limpio
        .char_indices()
        .nth(MAX_ARGUMENTOS_RESUMEN - 1)
        .map_or(limpio.len(), |(indice, _)| indice);
    let visto = limpio.get(..fin).unwrap_or_default();
    if let Some(abre) = visto.rfind('⟦') {
        if !visto[abre..].contains('⟧') {
            fin = abre;
        }
    }
    let mut recortado = limpio.get(..fin).unwrap_or_default().to_string();
    recortado.push('…');
    recortado
}

/// Un proceso del host, para el resumen.
fn proceso_vivo(proceso: &Proceso) -> ProcesoVivo {
    ProcesoVivo {
        pid: proceso.pid,
        inicio_epoca: Some(proceso.inicio_epoca),
        argumentos: argumentos_para_ventana(&proceso.args),
    }
}

/// Lo que va del cuántos de una lista larga a un `u32`.
fn cuantos_mas(total: usize, puestos: usize) -> u32 {
    u32::try_from(total.saturating_sub(puestos)).unwrap_or(u32::MAX)
}

/// El resumen de un host al cerrar su vía libre (ver «El resumen» arriba). Todo
/// lo que viene del host o del inventario sale limpio y acotado, y los
/// argumentos de los procesos, tapados antes de recortarlos.
#[must_use]
pub fn resumen_host(datos: &DatosResumen<'_>) -> ResumenHostLibre {
    let (comprobacion, comparacion, procesos) = match datos.resultado {
        ResultadoCierre::SinActividad => {
            let comprobacion = if datos.recuentos.lecturas > 0 {
                Comprobacion::SoloLectura
            } else {
                Comprobacion::Nada
            };
            (comprobacion, None, None)
        }
        ResultadoCierre::SinFotoDeAntes { procesos } => {
            (Comprobacion::SinFotoDeAntes, None, procesos)
        }
        ResultadoCierre::Comparada {
            comparacion,
            procesos,
        } => {
            let nada_comparado = Grupos::ANTES
                .grupos()
                .all(|grupo| comparacion.grupos_sin_comprobar.contains(&grupo));
            let comprobacion = if !comparacion.cambios.is_empty() {
                Comprobacion::ConCambios
            } else if nada_comparado {
                Comprobacion::SinComprobar {
                    motivo: "no se pudo comparar ningún grupo".to_string(),
                }
            } else {
                Comprobacion::SinCambios
            };
            (comprobacion, Some(comparacion), procesos)
        }
        ResultadoCierre::SinComprobar { motivo } => (
            Comprobacion::SinComprobar {
                motivo: limpio(motivo, MAX_RUTA_RESUMEN),
            },
            None,
            None,
        ),
        ResultadoCierre::Reintentando => (Comprobacion::Reintentando, None, None),
    };
    let lista = |textos: &[String], max: usize| -> Vec<String> {
        textos
            .iter()
            .take(MAX_LISTA_RESUMEN)
            .map(|texto| limpio(texto, max))
            .collect()
    };
    let mut resumen = ResumenHostLibre {
        host_id: datos.host_id,
        host: limpio(datos.host, MAX_NOMBRE_RESUMEN),
        recuentos: datos.recuentos,
        sudo_ventana: datos.sudo_ventana,
        rutas_escritas: lista(datos.rutas_escritas, MAX_RUTA_RESUMEN),
        acciones: lista(datos.acciones, MAX_NOMBRE_RESUMEN),
        snippets: lista(datos.snippets, MAX_NOMBRE_RESUMEN),
        comprobacion,
        cambios: Vec::new(),
        cambios_mas: 0,
        procesos: Vec::new(),
        procesos_mas: 0,
        procesos_disponibles: false,
        sin_hash: false,
        sin_mirar: 0,
        grupos_sin_comprobar: Vec::new(),
        en_rojo: false,
        retenida: false,
        ptrace: crate::agentes::peticiones::Ptrace::Cerrado,
    };
    if let Some(comparacion) = comparacion {
        resumen.cambios = comparacion
            .cambios
            .iter()
            .take(MAX_CAMBIOS_RESUMEN)
            .map(|cambio| CambioFoto {
                ruta: limpio(&cambio.ruta, MAX_RUTA_RESUMEN),
                ..cambio.clone()
            })
            .collect();
        resumen.cambios_mas = cuantos_mas(comparacion.cambios.len(), resumen.cambios.len());
        resumen.sin_hash = comparacion.sin_hash;
        // Lo que no se pudo leer tampoco se miró.
        resumen.sin_mirar = comparacion
            .sin_mirar
            .saturating_add(u32::try_from(comparacion.no_leidas.len()).unwrap_or(u32::MAX));
        resumen.grupos_sin_comprobar = comparacion.grupos_sin_comprobar.clone();
    }
    if let Some(procesos) = procesos {
        resumen.procesos = procesos
            .lista
            .iter()
            .take(MAX_PROCESOS_RESUMEN)
            .map(proceso_vivo)
            .collect();
        resumen.procesos_mas =
            cuantos_mas(procesos.lista.len(), resumen.procesos.len()).saturating_add(procesos.mas);
        resumen.procesos_disponibles = procesos.disponible;
    }
    resumen.en_rojo = matches!(resumen.comprobacion, Comprobacion::ConCambios)
        || !resumen.procesos.is_empty()
        || resumen.procesos_mas > 0;
    resumen
}

// ---------------------------------------------------------------- registro

/// Cómo se anota un carácter de un texto del host o del inventario (como
/// `caracter_para_registro` de la puerta, con la lista única de
/// `es_marca_peligrosa`): los controles a espacio; el punto medio (el separador
/// de segmentos) y las marcas que reordenan o esconden texto, a `�`; y `«` y
/// `»`, a `‹` y `›`, para que el texto no cierre sus comillas.
fn caracter_para_registro(c: char) -> char {
    match c {
        c if c.is_control() => ' ',
        '\u{00B7}' => '\u{FFFD}',
        c if es_marca_peligrosa(c) => '\u{FFFD}',
        '«' => '‹',
        '»' => '›',
        c => c,
    }
}

/// Un texto del host o del inventario tal como va a REGISTRO: solo se mira un
/// prefijo, se tapan los secretos (antes de recortar, para no partir uno), se
/// cambian los caracteres que podrían forjar un segmento y se acota a `max`
/// bytes, con `…` si faltó algo.
fn para_registro(texto: &str, max: usize) -> String {
    let mirado = prefijo(texto, MIRADO_REGISTRO);
    let mut limpio: String = tapar(mirado)
        .texto
        .chars()
        .map(caracter_para_registro)
        .collect();
    if mirado.len() < texto.len() {
        limpio.push('…');
    }
    acotar(&limpio, max)
}

/// El texto de `agente_libre_foto`: el recuento, las entradas de cada grupo
/// (o que no se pudo mirar), lo que quedó sin mirar y si fue sin SHA-256, nunca
/// rutas ni contenido. Los motivos del host van al final, entre comillas. 8 KiB
/// como mucho.
#[must_use]
pub fn detalle_registro_foto(foto: &Foto) -> String {
    let mut partes = vec![format!("{} entradas", foto.entradas.len())];
    let mut motivos = Vec::new();
    for (grupo, estado) in &foto.grupos {
        let letra = grupo.letra();
        match estado {
            EstadoGrupo::Ok => {
                let cuantas = foto
                    .entradas
                    .values()
                    .filter(|entrada| entrada.grupo == *grupo)
                    .count();
                partes.push(format!("{letra} {cuantas}"));
            }
            EstadoGrupo::NoDisponible(motivo) => {
                partes.push(format!("{letra} no disponible"));
                if !motivo.is_empty() {
                    motivos.push(format!("{letra} «{}»", para_registro(motivo, MAX_MOTIVO)));
                }
            }
        }
    }
    let sin_mirar = foto
        .sin_mirar
        .values()
        .fold(0u32, |total, cuantos| total.saturating_add(*cuantos));
    if sin_mirar > 0 {
        partes.push(format!("{sin_mirar} sin mirar"));
    }
    partes.push(match foto.calculadora {
        Calculadora::No => "sin SHA-256 (solo tamaño y fecha)".to_string(),
        calculadora => format!("SHA-256 con {}", calculadora.como_texto()),
    });
    partes.extend(motivos);
    acotar(&partes.join(" · "), MAX_REGISTRO)
}

/// Cómo se dice una comprobación en REGISTRO.
fn comprobacion_para_registro(comprobacion: &Comprobacion) -> &'static str {
    match comprobacion {
        Comprobacion::Nada => "nada",
        Comprobacion::SoloLectura => "solo lectura",
        Comprobacion::SinCambios => "sin cambios",
        Comprobacion::ConCambios => "con cambios",
        Comprobacion::SinComprobar { .. } => "sin comprobar",
        Comprobacion::SinFotoDeAntes => "sin foto de antes",
        Comprobacion::Reintentando => "reintentando",
    }
}

/// Cómo se dice la clase de un cambio.
fn clase_en_texto(clase: ClaseCambio) -> &'static str {
    match clase {
        ClaseCambio::Nuevo => "nuevo",
        ClaseCambio::Cambiado => "cambiado",
        ClaseCambio::Borrado => "borrado",
    }
}

/// El texto de `agente_libre_cerrado` de un host: primero los campos del
/// sistema (si se comprobó, los recuentos, el sudo, cuántos cambios y procesos,
/// y lo que no se pudo mirar) y al final, entre comillas, el host, el motivo,
/// las rutas escritas, los cambios con su clase y los procesos que siguen
/// (tapados otra vez: el tapado es idempotente). 8 KiB como mucho.
#[must_use]
pub fn detalle_registro_cerrado(resumen: &ResumenHostLibre) -> String {
    let r = &resumen.recuentos;
    let mut partes = vec![
        format!(
            "comprobación {}",
            comprobacion_para_registro(&resumen.comprobacion)
        ),
        format!("{} lecturas", r.lecturas),
        format!("{} órdenes", r.ordenes),
        format!("{} órdenes libres", r.ordenes_libres),
        format!("{} escrituras", r.escrituras),
        format!("{} acciones", r.acciones),
        format!("{} snippets", r.snippets),
        format!(
            "sudo {}{}",
            r.sudo,
            if resumen.sudo_ventana {
                " hasta el fin"
            } else {
                ""
            }
        ),
    ];
    let cambios = u32::try_from(resumen.cambios.len())
        .unwrap_or(u32::MAX)
        .saturating_add(resumen.cambios_mas);
    let procesos = u32::try_from(resumen.procesos.len())
        .unwrap_or(u32::MAX)
        .saturating_add(resumen.procesos_mas);
    partes.push(format!("{cambios} cambios"));
    partes.push(format!("{procesos} procesos vivos"));
    partes.push(format!(
        "retenida {}",
        if resumen.retenida { "si" } else { "no" }
    ));
    partes.push(format!("ptrace {}", resumen.ptrace.como_texto()));
    let miro_procesos = matches!(
        resumen.comprobacion,
        Comprobacion::SinCambios | Comprobacion::ConCambios | Comprobacion::SinFotoDeAntes
    );
    if miro_procesos && !resumen.procesos_disponibles {
        partes.push("procesos no disponibles".to_string());
    }
    if resumen.sin_hash {
        partes.push("sin SHA-256 (solo tamaño y fecha)".to_string());
    }
    if resumen.sin_mirar > 0 {
        partes.push(format!("{} sin mirar", resumen.sin_mirar));
    }
    if !resumen.grupos_sin_comprobar.is_empty() {
        let grupos: Vec<String> = resumen
            .grupos_sin_comprobar
            .iter()
            .map(|grupo| grupo.letra().to_string())
            .collect();
        partes.push(format!("sin comprobar {}", grupos.join(" ")));
    }
    // Lo que viene del host o del inventario, al final y entre comillas.
    partes.push(format!(
        "host «{}»",
        para_registro(&resumen.host, MAX_NOMBRE_RESUMEN)
    ));
    if let Comprobacion::SinComprobar { motivo } = &resumen.comprobacion {
        partes.push(format!(
            "motivo «{}»",
            para_registro(motivo, MAX_RUTA_RESUMEN)
        ));
    }
    for ruta in &resumen.rutas_escritas {
        partes.push(format!(
            "escribió «{}»",
            para_registro(ruta, MAX_RUTA_RESUMEN)
        ));
    }
    for cambio in &resumen.cambios {
        partes.push(format!(
            "{} «{}»",
            clase_en_texto(cambio.clase),
            para_registro(&cambio.ruta, MAX_RUTA_RESUMEN)
        ));
    }
    if resumen.cambios_mas > 0 {
        partes.push(format!("y {} cambios más", resumen.cambios_mas));
    }
    for proceso in &resumen.procesos {
        partes.push(format!(
            "sigue {} «{}»",
            proceso.pid,
            para_registro(&proceso.argumentos, MAX_RUTA_RESUMEN)
        ));
    }
    if resumen.procesos_mas > 0 {
        partes.push(format!("y {} procesos más", resumen.procesos_mas));
    }
    acotar(&partes.join(" · "), MAX_REGISTRO)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_argumento_de_los_grupos_va_en_su_orden_y_sin_e() {
        assert_eq!(Grupos::CIERRE.como_argumento().as_deref(), Some("ABCDF"));
        assert_eq!(Grupos::ANTES.como_argumento().as_deref(), Some("ABCD"));
        assert_eq!(Grupos::ARRANQUE.como_argumento().as_deref(), Some("AB"));
        assert_eq!(
            Grupos::NINGUNO
                .con(Grupo::C)
                .con_procesos()
                .como_argumento()
                .as_deref(),
            Some("CF")
        );
        assert_eq!(Grupos::SUDO.como_argumento(), None);
        assert_eq!(Grupos::NINGUNO.como_argumento(), None);
        assert_eq!(Grupos::ANTES.con(Grupo::E).como_argumento(), None);
        for grupos in [
            Grupos::CIERRE,
            Grupos::ANTES,
            Grupos::ARRANQUE,
            Grupos::ANTES_DE_LA_CLAVE,
        ] {
            let argumento = grupos.como_argumento().unwrap();
            assert_eq!(Grupos::de_argumento(&argumento), Some(grupos));
        }
        for malo in ["", "BA", "AA", "ABCDE", "E", "abcd", "ABCDFF", "A B", "G"] {
            assert_eq!(Grupos::de_argumento(malo), None, "{malo:?}");
        }
        assert!(Grupos::CIERRE.procesos() && !Grupos::ANTES.procesos());
        assert!(Grupos::ARRANQUE.contiene(Grupo::B) && !Grupos::ARRANQUE.contiene(Grupo::C));
        // Revisión de cierre (R5): antes de la contraseña, también lo
        // programado (C), y nada del sistema (D) ni de sudo (E).
        assert_eq!(
            Grupos::ANTES_DE_LA_CLAVE
                .con_procesos()
                .como_argumento()
                .as_deref(),
            Some("ABCF")
        );
        assert!(
            !Grupos::ANTES_DE_LA_CLAVE.contiene(Grupo::D)
                && !Grupos::ANTES_DE_LA_CLAVE.contiene(Grupo::E)
        );
    }

    #[test]
    fn las_letras_y_los_textos_hacen_ida_y_vuelta() {
        for grupo in Grupo::TODOS {
            assert_eq!(Grupo::de_letra(grupo.letra()), Some(grupo));
        }
        for tipo in [
            Tipo::Fichero,
            Tipo::Directorio,
            Tipo::Enlace,
            Tipo::Otro,
            Tipo::Salida,
            Tipo::Raro,
            Tipo::NoLeido,
        ] {
            assert_eq!(Tipo::de_letra(tipo.letra()), Some(tipo));
        }
        for calculadora in [Calculadora::Sha256sum, Calculadora::Shasum, Calculadora::No] {
            assert_eq!(
                Calculadora::de_texto(calculadora.como_texto()),
                Some(calculadora)
            );
        }
    }

    fn entrada(grupo: Grupo) -> EntradaFoto {
        EntradaFoto {
            grupo,
            tipo: Tipo::Fichero,
            tamano: Some(1),
            mtime: Some(1),
            sha256: None,
        }
    }

    fn foto(grupos: &[Grupo], rutas: &[(&str, Grupo)]) -> Foto {
        Foto {
            epoca_host: 1_700_000_000,
            calculadora: Calculadora::Sha256sum,
            grupos: grupos.iter().map(|g| (*g, EstadoGrupo::Ok)).collect(),
            entradas: rutas
                .iter()
                .map(|(ruta, grupo)| ((*ruta).to_string(), entrada(*grupo)))
                .collect(),
            sin_mirar: grupos.iter().map(|g| (*g, 1)).collect(),
        }
    }

    #[test]
    fn solo_y_unir_e_se_quedan_con_sus_grupos() {
        let antes = foto(
            &[Grupo::A, Grupo::B, Grupo::C],
            &[
                ("~/.ssh", Grupo::A),
                ("~/.bashrc", Grupo::B),
                ("@crontab", Grupo::C),
            ],
        );
        let arranque = antes.solo(Grupos::ARRANQUE);
        assert_eq!(arranque.entradas.len(), 2);
        assert!(!arranque.grupos.contains_key(&Grupo::C));
        assert!(!arranque.sin_mirar.contains_key(&Grupo::C));

        let mut con_e = antes.clone();
        con_e.unir_e(foto(
            &[Grupo::E],
            &[("/etc/sudoers", Grupo::E), ("~/x", Grupo::A)],
        ));
        assert_eq!(con_e.grupos.get(&Grupo::E), Some(&EstadoGrupo::Ok));
        assert!(con_e.entradas.contains_key("/etc/sudoers"));
        // Lo que no es de E en la foto E no entra.
        assert!(!con_e.entradas.contains_key("~/x"));
        // Una E nueva sustituye a la anterior.
        con_e.unir_e(foto(&[Grupo::E], &[]));
        assert!(!con_e.entradas.contains_key("/etc/sudoers"));
    }

    #[test]
    fn el_aviso_del_arranque_lleva_veinte_cambios_y_cuenta_el_resto() {
        assert!(aviso_de_arranque(None).sin_foto_de_antes);
        let cambio = CambioFoto {
            clase: ClaseCambio::Cambiado,
            grupo: Grupo::B,
            ruta: "~/.bashrc".into(),
            aspectos: Aspectos::default(),
        };
        let comparacion = Comparacion {
            cambios: vec![cambio; 23],
            grupos_sin_comprobar: vec![Grupo::A],
            ..Comparacion::default()
        };
        let aviso = aviso_de_arranque(Some(&comparacion));
        assert_eq!((aviso.cambios.len(), aviso.mas), (20, 3));
        assert!(aviso.no_comprobado && !aviso.sin_foto_de_antes);
    }

    fn vivo(pid: u32, inicio: i64, args: &str) -> Proceso {
        Proceso {
            pid,
            inicio_epoca: inicio,
            args: args.to_string(),
        }
    }

    fn vivos(lista: Vec<Proceso>, mas: u32) -> Procesos {
        Procesos {
            disponible: true,
            lista,
            mas,
            huella: String::new(),
        }
    }

    /// Decisión de Hector (19 dic): un proceso vivo que la persona no ha visto
    /// es un cambio; los que vio (por pid **e** inicio) no, aunque sigan.
    #[test]
    fn un_proceso_vivo_que_no_se_vio_es_un_cambio_y_uno_visto_no() {
        let nada = ProcesosVistos::default();
        assert!(!procesos_nuevos(&nada, Some(&vivos(Vec::new(), 0))).hay());
        let actuales = vivos(vec![vivo(4242, 1_700_000_100, "sleep 600")], 0);
        let nuevos = procesos_nuevos(&nada, Some(&actuales));
        assert!(nuevos.hay());
        assert_eq!(nuevos.lista, actuales.lista);
        // Visto en el aviso: ya no cuenta.
        let vistos = ProcesosVistos::de(Some(&actuales));
        assert!(!procesos_nuevos(&vistos, Some(&actuales)).hay());
        // El mismo pid con otro inicio es otro proceso (el pid se reutilizó).
        let otro = vivos(vec![vivo(4242, 1_700_000_200, "sleep 600")], 0);
        assert_eq!(procesos_nuevos(&vistos, Some(&otro)).lista.len(), 1);
        // Uno más después del aviso: cuenta solo el nuevo.
        let dos = vivos(
            vec![
                vivo(4242, 1_700_000_100, "sleep 600"),
                vivo(4300, 1_700_000_150, "nc -l 9"),
            ],
            0,
        );
        let nuevos = procesos_nuevos(&vistos, Some(&dos));
        assert_eq!(nuevos.lista.len(), 1);
        assert_eq!(nuevos.lista[0].pid, 4300);
        // El que se vio y acabó no importa.
        assert!(!procesos_nuevos(&vistos, Some(&vivos(Vec::new(), 0))).hay());
    }

    /// El «y N más» y un host que no da sus procesos cuentan, salvo que el
    /// aviso que vio la persona ya lo dijera (si no, cada aprobación daría otro
    /// aviso).
    #[test]
    fn los_que_no_se_miraron_y_los_que_no_se_pueden_dar_cuentan_si_no_se_vieron() {
        let nada = ProcesosVistos::default();
        let con_mas = vivos(Vec::new(), 7);
        let nuevos = procesos_nuevos(&nada, Some(&con_mas));
        assert!(nuevos.hay() && nuevos.mas == 7);
        let vistos = ProcesosVistos::de(Some(&con_mas));
        assert!(!procesos_nuevos(&vistos, Some(&con_mas)).hay());
        assert!(!procesos_nuevos(&vistos, Some(&vivos(Vec::new(), 3))).hay());
        assert_eq!(procesos_nuevos(&vistos, Some(&vivos(Vec::new(), 9))).mas, 9);
        // Sin procesos (no disponibles, o no pedidos).
        let sin = Procesos {
            disponible: false,
            ..Procesos::default()
        };
        for actuales in [Some(&sin), None] {
            let nuevos = procesos_nuevos(&nada, actuales);
            assert!(nuevos.hay() && nuevos.sin_comprobar && nuevos.lista.is_empty());
        }
        let vistos = ProcesosVistos::de(Some(&sin));
        assert!(vistos.sin_comprobar && vistos.conocidos.is_empty());
        assert!(!procesos_nuevos(&vistos, None).hay());
        // Visto «sin comprobar», una lista después: lo de la lista es nuevo.
        let uno = vivos(vec![vivo(9, 1, "x")], 0);
        assert_eq!(procesos_nuevos(&vistos, Some(&uno)).lista.len(), 1);
        // Unir: visto en cualquiera, visto.
        let mut juntos = ProcesosVistos::de(Some(&uno));
        juntos.unir(&ProcesosVistos::de(Some(&con_mas)));
        assert!(!procesos_nuevos(&juntos, Some(&vivos(vec![vivo(9, 1, "x")], 7))).hay());
    }

    /// En el aviso, 20 como mucho, con los argumentos tapados antes de
    /// recortarlos y el resto (más el «y N más» del host) en `procesos_mas`.
    #[test]
    fn el_aviso_lleva_veinte_procesos_tapados_y_cuenta_el_resto() {
        let mut lista: Vec<Proceso> = (0..23)
            .map(|n| vivo(1000 + n, 1_700_000_100, "sleep 600"))
            .collect();
        lista[0].args = format!(
            "curl -H 'Authorization: Bearer {}' {}",
            "a".repeat(40),
            "x".repeat(400)
        );
        let nuevos = procesos_nuevos(&ProcesosVistos::default(), Some(&vivos(lista, 5)));
        let aviso = con_procesos(aviso_de_arranque(None), &nuevos);
        assert!(aviso.sin_foto_de_antes, "lo de antes se queda");
        assert_eq!(aviso.procesos.len(), 20);
        assert_eq!(aviso.procesos_mas, 3 + 5);
        assert!(!aviso.procesos_sin_comprobar);
        let primero = &aviso.procesos[0];
        assert_eq!(primero.pid, 1000);
        assert_eq!(primero.inicio_epoca, Some(1_700_000_100));
        assert!(!primero.argumentos.contains(&"a".repeat(40)), "{primero:?}");
        assert!(primero.argumentos.chars().count() <= MAX_ARGUMENTOS_RESUMEN);
        let sin = con_procesos(
            AvisoArranque::default(),
            &procesos_nuevos(&ProcesosVistos::default(), None),
        );
        assert!(sin.procesos_sin_comprobar && sin.procesos.is_empty());
    }

    /// En el cierre, con cualquier proceso vivo de la vía (o sin poder
    /// saberlo), la foto E de después no usa la contraseña.
    #[test]
    fn en_el_cierre_cualquier_proceso_vivo_quita_la_contrasena() {
        assert!(!quiza_procesos_vivos(Some(&vivos(Vec::new(), 0))));
        assert!(quiza_procesos_vivos(Some(&vivos(vec![vivo(1, 1, "x")], 0))));
        assert!(quiza_procesos_vivos(Some(&vivos(Vec::new(), 1))));
        assert!(quiza_procesos_vivos(Some(&Procesos::default())));
        assert!(quiza_procesos_vivos(None));
    }

    // ------------------------------------------------------------- lectura

    const SHA_A: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const SHA_B: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";

    /// Una salida como la de `agentes.sh foto ABCDF <inicio>` en un host con
    /// `sha256sum`, D sin poder mirarse y un proceso que sigue. Seis `E`.
    fn lineas_validas() -> Vec<String> {
        vec![
            "MAGI-FOTO\t1\t1700000000\tsha256sum".into(),
            "G\tA\tok\t-".into(),
            "E\tA\td\t-\t-\t~/.ssh".into(),
            "E\tA\tf\t96\t1699990000\t~/.ssh/authorized_keys".into(),
            format!("H\t{SHA_A}\t~/.ssh/authorized_keys"),
            "G\tB\tok\t-".into(),
            "E\tB\tf\t3771\t1699990001\t~/.bashrc".into(),
            "E\tB\tl\t-\t1699990002\t~/.local/bin/py".into(),
            "E\tB\t?\t-\t-\t~/.profile".into(),
            format!("H\t{SHA_A}\t~/.bashrc"),
            format!("H\t{SHA_B}\t~/.local/bin/py"),
            "R\tB\t3".into(),
            "G\tC\tok\t-".into(),
            "E\tC\tc\t-\t-\t@crontab".into(),
            format!("H\t{SHA_B}\t@crontab"),
            "G\tD\tno_disponible\tsin permiso".into(),
            "P\t4121\t1700000100\tpython3 -m http.server 8000".into(),
            "PN\t2".into(),
            "FIN\t6".into(),
        ]
    }

    fn salida_de<S: AsRef<str>>(lineas: &[S]) -> Vec<u8> {
        let mut texto = String::new();
        for linea in lineas {
            texto.push_str(linea.as_ref());
            texto.push('\n');
        }
        texto.into_bytes()
    }

    /// Las líneas válidas con la `indice` cambiada por `nueva`.
    fn con_linea(indice: usize, nueva: &str) -> Vec<u8> {
        let mut lineas = lineas_validas();
        lineas[indice] = nueva.to_string();
        salida_de(&lineas)
    }

    fn sha(texto: &str) -> [u8; 32] {
        leer_sha(texto.as_bytes()).expect("un SHA-256 de prueba")
    }

    #[test]
    fn una_salida_completa_se_lee_entera() {
        let (foto, procesos) =
            parsear_salida(&salida_de(&lineas_validas()), Grupos::CIERRE).unwrap();
        assert_eq!(foto.epoca_host, 1_700_000_000);
        assert_eq!(foto.calculadora, Calculadora::Sha256sum);
        assert_eq!(foto.grupos.len(), 4);
        assert_eq!(foto.grupos[&Grupo::A], EstadoGrupo::Ok);
        assert_eq!(
            foto.grupos[&Grupo::D],
            EstadoGrupo::NoDisponible("sin permiso".into())
        );
        assert_eq!(foto.entradas.len(), 6);
        assert_eq!(
            foto.entradas["~/.bashrc"],
            EntradaFoto {
                grupo: Grupo::B,
                tipo: Tipo::Fichero,
                tamano: Some(3771),
                mtime: Some(1_699_990_001),
                sha256: Some(sha(SHA_A)),
            }
        );
        let ssh = &foto.entradas["~/.ssh"];
        assert_eq!(
            (ssh.tipo, ssh.tamano, ssh.mtime),
            (Tipo::Directorio, None, None)
        );
        assert_eq!(foto.entradas["~/.local/bin/py"].sha256, Some(sha(SHA_B)));
        assert_eq!(foto.entradas["~/.profile"].tipo, Tipo::NoLeido);
        assert_eq!(foto.entradas["@crontab"].tipo, Tipo::Salida);
        assert_eq!(foto.sin_mirar, BTreeMap::from([(Grupo::B, 3)]));
        let procesos = procesos.expect("se pidieron los procesos");
        assert!(procesos.disponible);
        assert_eq!(
            procesos.lista,
            vec![Proceso {
                pid: 4121,
                inicio_epoca: 1_700_000_100,
                args: "python3 -m http.server 8000".into(),
            }]
        );
        assert_eq!(procesos.mas, 2);

        // Sin F no hay procesos (ni pueden venir).
        let sin_procesos: Vec<String> = lineas_validas()
            .into_iter()
            .filter(|linea| !linea.starts_with('P'))
            .collect();
        let (foto_antes, procesos) =
            parsear_salida(&salida_de(&sin_procesos), Grupos::ANTES).unwrap();
        assert_eq!(foto_antes, foto);
        assert_eq!(procesos, None);
        assert_eq!(
            parsear_salida(&salida_de(&lineas_validas()), Grupos::ANTES),
            Err(ErrorFoto::Invalida(17))
        );
    }

    #[test]
    fn una_salida_a_medias_nunca_es_una_foto() {
        let buena = salida_de(&lineas_validas());
        assert!(parsear_salida(&buena, Grupos::CIERRE).is_ok());
        // Ningún trozo del principio vale, se corte donde se corte.
        for fin in 0..buena.len() {
            assert!(
                parsear_salida(&buena[..fin], Grupos::CIERRE).is_err(),
                "cortada en {fin}"
            );
        }
        let incompleta = |bytes: &[u8]| parsear_salida(bytes, Grupos::CIERRE);
        assert_eq!(incompleta(b""), Err(ErrorFoto::Incompleta));
        assert_eq!(incompleta(b"\n"), Err(ErrorFoto::Incompleta));
        assert_eq!(
            incompleta(b"MAGI-FOTO\t1\t1\tno\n"),
            Err(ErrorFoto::Incompleta)
        );
        // Sin `FIN`.
        let mut lineas = lineas_validas();
        lineas.pop();
        assert_eq!(incompleta(&salida_de(&lineas)), Err(ErrorFoto::Incompleta));
        // Un `FIN` que no cuadra.
        for fin in ["FIN\t5", "FIN\t7", "FIN\t0"] {
            assert_eq!(incompleta(&con_linea(18, fin)), Err(ErrorFoto::Incompleta));
        }
        // Sin el `G` de un grupo pedido.
        let sin_g: Vec<String> = lineas_validas()
            .into_iter()
            .filter(|linea| linea != "G\tC\tok\t-")
            .collect();
        assert_eq!(incompleta(&salida_de(&sin_g)), Err(ErrorFoto::Incompleta));
        // Algo delante de la cabecera: no hay cabecera.
        let mut con_ruido = lineas_validas();
        con_ruido.insert(0, "Bienvenido a web-01".into());
        assert_eq!(
            incompleta(&salida_de(&con_ruido)),
            Err(ErrorFoto::Incompleta)
        );
    }

    #[test]
    fn las_lineas_raras_invalidan_la_foto() {
        let casos: Vec<(usize, String)> = vec![
            (1, "G\tA\tok\t-\tde más".into()),
            (1, "G\tA\tok".into()),
            (1, "G\tA\tbien\t-".into()),
            (1, "G\tA\tok\tmotivo".into()),
            (2, "X\tA\td\t-\t-\t~/.ssh".into()),
            (2, "e\tA\td\t-\t-\t~/.ssh".into()),
            (2, "E\tE\td\t-\t-\t~/.ssh".into()),
            (2, "E\tAB\td\t-\t-\t~/.ssh".into()),
            (2, "E\tA\tz\t-\t-\t~/.ssh".into()),
            (2, "E\tA\td\t-\t-\t.ssh".into()),
            (2, "E\tA\td\t-\t-\t~".into()),
            (2, "E\tA\td\t-\t-\t".into()),
            (2, "E\tA\td\t-\t-\t~/.s\rsh".into()),
            (2, "E\tA\td\t-\t-\t~/.s\0sh".into()),
            (2, "E\tA\tc\t-\t-\t@Crontab".into()),
            (2, "E\tA\tc\t-\t-\t@".into()),
            (2, "E\tA\td\t-\t-\t~/.ssh\tde más".into()),
            (3, "E\tA\tf\t+96\t1\t~/.ssh/authorized_keys".into()),
            (3, "E\tA\tf\t-96\t1\t~/.ssh/authorized_keys".into()),
            (3, "E\tA\tf\t 96\t1\t~/.ssh/authorized_keys".into()),
            (3, "E\tA\tf\t\t1\t~/.ssh/authorized_keys".into()),
            (
                3,
                "E\tA\tf\t99999999999999999999999\t1\t~/.ssh/authorized_keys".into(),
            ),
            (
                3,
                "E\tA\tf\t96\t1099511627777\t~/.ssh/authorized_keys".into(),
            ),
            (3, "E\tA\tf\t96\t-1\t~/.ssh/authorized_keys".into()),
            (
                4,
                format!("H\t{}\t~/.ssh/authorized_keys", SHA_A.to_uppercase()),
            ),
            (4, format!("H\t{}\t~/.ssh/authorized_keys", &SHA_A[..63])),
            (4, format!("H\t{SHA_A}0\t~/.ssh/authorized_keys")),
            (4, format!("H\t{SHA_A}\t~/.ssh/otra")),
            (4, format!("H\t{SHA_A}\t~/.ssh")),
            (8, "E\tB\t?\t-\t-\t~/.bashrc".into()),
            (10, format!("H\t{SHA_B}\t~/.bashrc")),
            (10, format!("H\t{SHA_B}\t~/.profile")),
            (11, "R\tB\tmuchos".into()),
            (11, "R\tE\t3".into()),
            (11, "R\tB\t4294967296".into()),
            (16, "P\t0\t1700000100\tx".into()),
            (16, "P\t4294967296\t1700000100\tx".into()),
            (16, "P\t4121\t-\tx".into()),
            (16, "P\t4121\t1700000100\ta\tb".into()),
            (16, "P\t4121\t1700000100\ta\rb".into()),
            (17, "PN\t-1".into()),
            (17, "Q\tno_disponible".into()),
            (17, "Q\tsi".into()),
            (5, String::new()),
        ];
        for (indice, linea) in casos {
            assert_eq!(
                parsear_salida(&con_linea(indice, &linea), Grupos::CIERRE),
                Err(ErrorFoto::Invalida(indice + 1)),
                "{linea:?}"
            );
        }
        // La cabecera.
        for cabecera in [
            "MAGI-FOTO\t2\t1700000000\tsha256sum",
            "MAGI-FOTO\t1\t1700000000\tmd5sum",
            "MAGI-FOTO\t1\t-1\tsha256sum",
            "MAGI-FOTO\t1\t1099511627777\tsha256sum",
            "MAGI-FOTO\t1\t1700000000",
            "MAGI-FOTO",
        ] {
            assert_eq!(
                parsear_salida(&con_linea(0, cabecera), Grupos::CIERRE),
                Err(ErrorFoto::Invalida(1)),
                "{cabecera:?}"
            );
        }
        let mut cabecera_rota = b"MAGI-FOTO\t1\t17\xff\tno\n".to_vec();
        cabecera_rota.extend_from_slice(b"FIN\t0\n");
        assert_eq!(
            parsear_salida(&cabecera_rota, Grupos::NINGUNO.con_procesos()),
            Err(ErrorFoto::Invalida(1))
        );
        // Un `H` con la calculadora `no`.
        assert_eq!(
            parsear_salida(
                &con_linea(0, "MAGI-FOTO\t1\t1700000000\tno"),
                Grupos::CIERRE
            ),
            Err(ErrorFoto::Invalida(5))
        );
        // Algo detrás de `FIN`.
        let mut lineas = lineas_validas();
        lineas.push("G\tA\tok\t-".into());
        assert_eq!(
            parsear_salida(&salida_de(&lineas), Grupos::CIERRE),
            Err(ErrorFoto::Invalida(20))
        );
        // `PN` dos veces, y `P` detrás de `Q`.
        let mut lineas = lineas_validas();
        lineas.insert(18, "PN\t1".into());
        assert_eq!(
            parsear_salida(&salida_de(&lineas), Grupos::CIERRE),
            Err(ErrorFoto::Invalida(19))
        );
        let mut lineas = lineas_validas();
        lineas[16] = "Q\tno_disponible".into();
        lineas[17] = "P\t1\t1\tx".into();
        assert_eq!(
            parsear_salida(&salida_de(&lineas), Grupos::CIERRE),
            Err(ErrorFoto::Invalida(18))
        );
    }

    #[test]
    fn los_topes_de_la_salida_se_cumplen() {
        assert_eq!(
            parsear_salida(&vec![b'x'; MAX_SALIDA + 1], Grupos::CIERRE),
            Err(ErrorFoto::DemasiadoGrande)
        );
        // Justo 3000 líneas valen; una más, no.
        let con_r = |cuantas: usize| {
            let mut lineas = vec![
                "MAGI-FOTO\t1\t1700000000\tno".to_string(),
                "G\tA\tok\t-".into(),
            ];
            lineas.extend(vec!["R\tA\t1".to_string(); cuantas]);
            lineas.push("FIN\t0".into());
            salida_de(&lineas)
        };
        let a = Grupos::NINGUNO.con(Grupo::A);
        let (foto, _) = parsear_salida(&con_r(MAX_LINEAS - 3), a).unwrap();
        assert_eq!(foto.sin_mirar[&Grupo::A], 2997);
        assert_eq!(
            parsear_salida(&con_r(MAX_LINEAS - 2), a),
            Err(ErrorFoto::DemasiadoGrande)
        );
        // 400 entradas entre A y D, y 100 en E.
        let con_entradas = |grupo: Grupo, cuantas: usize| {
            let letra = grupo.letra();
            let mut lineas = vec![
                "MAGI-FOTO\t1\t1700000000\tno".to_string(),
                format!("G\t{letra}\tok\t-"),
            ];
            lineas.extend((0..cuantas).map(|n| format!("E\t{letra}\tf\t1\t1\t/etc/f{n}")));
            lineas.push(format!("FIN\t{cuantas}"));
            salida_de(&lineas)
        };
        let d = Grupos::NINGUNO.con(Grupo::D);
        assert_eq!(
            parsear_salida(&con_entradas(Grupo::D, MAX_ENTRADAS), d)
                .unwrap()
                .0
                .entradas
                .len(),
            MAX_ENTRADAS
        );
        assert_eq!(
            parsear_salida(&con_entradas(Grupo::D, MAX_ENTRADAS + 1), d),
            Err(ErrorFoto::Invalida(MAX_ENTRADAS + 3))
        );
        assert!(parsear_salida(&con_entradas(Grupo::E, MAX_ENTRADAS_E), Grupos::SUDO).is_ok());
        assert_eq!(
            parsear_salida(&con_entradas(Grupo::E, MAX_ENTRADAS_E + 1), Grupos::SUDO),
            Err(ErrorFoto::Invalida(MAX_ENTRADAS_E + 3))
        );
        // 200 procesos, con argumentos de 4 KiB.
        let con_procesos = |cuantos: usize, largo: usize| {
            let mut lineas = vec!["MAGI-FOTO\t1\t1700000000\tno".to_string()];
            lineas.extend((1..=cuantos).map(|pid| format!("P\t{pid}\t1\t{}", "a".repeat(largo))));
            lineas.push("FIN\t0".into());
            salida_de(&lineas)
        };
        let f = Grupos::NINGUNO.con_procesos();
        let (_, procesos) = parsear_salida(&con_procesos(MAX_PROCESOS, MAX_ARGUMENTOS), f).unwrap();
        assert_eq!(procesos.unwrap().lista.len(), MAX_PROCESOS);
        assert_eq!(
            parsear_salida(&con_procesos(MAX_PROCESOS + 1, 1), f),
            Err(ErrorFoto::Invalida(MAX_PROCESOS + 2))
        );
        assert_eq!(
            parsear_salida(&con_procesos(1, MAX_ARGUMENTOS + 1), f),
            Err(ErrorFoto::Invalida(2))
        );
        // Rutas de 1024 bytes como mucho.
        let ruta = |largo: usize| format!("/{}", "r".repeat(largo - 1));
        let con_ruta = |largo: usize| {
            salida_de(&[
                "MAGI-FOTO\t1\t1700000000\tno".to_string(),
                "G\tD\tok\t-".into(),
                format!("E\tD\tf\t1\t1\t{}", ruta(largo)),
                "FIN\t1".into(),
            ])
        };
        assert!(parsear_salida(&con_ruta(MAX_RUTA), d).is_ok());
        assert_eq!(
            parsear_salida(&con_ruta(MAX_RUTA + 1), d),
            Err(ErrorFoto::Invalida(3))
        );
    }

    #[test]
    fn los_nombres_que_no_se_distinguen_se_funden_sin_invalidar_la_foto() {
        let mut bytes = b"MAGI-FOTO\t1\t1700000000\tsha256sum\nG\tB\tok\t-\n".to_vec();
        // Dos nombres que no son UTF-8 y se leen igual.
        bytes.extend_from_slice(b"E\tB\tf\t1\t1\t~/bin/a\xffb\n");
        bytes.extend_from_slice(b"H\t");
        bytes.extend_from_slice(SHA_A.as_bytes());
        bytes.extend_from_slice(b"\t~/bin/a\xffb\n");
        bytes.extend_from_slice(b"E\tB\tf\t2\t2\t~/bin/a\xfeb\n");
        bytes.extend_from_slice(b"H\t");
        bytes.extend_from_slice(SHA_B.as_bytes());
        bytes.extend_from_slice(b"\t~/bin/a\xfeb\n");
        // Un nombre raro que se enseña igual que uno normal.
        bytes.extend_from_slice(b"E\tB\tx\t3\t3\t~/bin/c?d\n");
        bytes.extend_from_slice(b"E\tB\tf\t4\t4\t~/bin/c?d\n");
        bytes.extend_from_slice(format!("H\t{SHA_A}\t~/bin/c?d\n").as_bytes());
        // Un escape en el nombre vale (se sanea al enseñarlo).
        bytes.extend_from_slice(b"E\tB\tf\t5\t5\t~/bin/e\x1bf\n");
        bytes.extend_from_slice(b"FIN\t5\n");
        let (foto, _) = parsear_salida(&bytes, Grupos::NINGUNO.con(Grupo::B)).unwrap();
        let fundida = EntradaFoto {
            grupo: Grupo::B,
            tipo: Tipo::Raro,
            tamano: None,
            mtime: None,
            sha256: None,
        };
        assert_eq!(foto.entradas["~/bin/a\u{FFFD}b"], fundida);
        assert_eq!(foto.entradas["~/bin/c?d"], fundida);
        assert_eq!(foto.entradas["~/bin/e\u{1b}f"].tamano, Some(5));
        assert_eq!(foto.entradas.len(), 3);
        // Dos nombres normales iguales no se funden.
        let repetida = salida_de(&[
            "MAGI-FOTO\t1\t1700000000\tno",
            "G\tB\tok\t-",
            "E\tB\tf\t1\t1\t~/bin/a",
            "E\tB\tf\t1\t1\t~/bin/a",
            "FIN\t2",
        ]);
        assert_eq!(
            parsear_salida(&repetida, Grupos::NINGUNO.con(Grupo::B)),
            Err(ErrorFoto::Invalida(4))
        );
    }

    #[test]
    fn la_foto_de_sudo_solo_lleva_e() {
        let buena = salida_de(&[
            "MAGI-FOTO\t1\t1700000000\tsha256sum".to_string(),
            "G\tE\tok\t-".into(),
            "E\tE\tf\t700\t1699990000\t/etc/sudoers".into(),
            "E\tE\td\t-\t-\t/etc/sudoers.d".into(),
            "E\tE\tc\t-\t-\t@crontab_root".into(),
            format!("H\t{SHA_A}\t/etc/sudoers"),
            format!("H\t{SHA_B}\t@crontab_root"),
            "R\tE\t1".into(),
            "FIN\t3".into(),
        ]);
        let (foto, procesos) = parsear_salida(&buena, Grupos::SUDO).unwrap();
        assert_eq!(procesos, None);
        assert_eq!(foto.grupos, BTreeMap::from([(Grupo::E, EstadoGrupo::Ok)]));
        assert_eq!(foto.entradas.len(), 3);
        assert_eq!(foto.entradas["/etc/sudoers"].sha256, Some(sha(SHA_A)));
        // sudo no dejó: el grupo lo dice, sin entradas.
        let (rechazada, _) = parsear_salida(
            b"MAGI-FOTO\t1\t1700000000\tsha256sum\nG\tE\tno_disponible\trechazada\nFIN\t0\n",
            Grupos::SUDO,
        )
        .unwrap();
        assert_eq!(
            rechazada.grupos[&Grupo::E],
            EstadoGrupo::NoDisponible("rechazada".into())
        );
        // Lo de otro grupo no vale aquí, ni E en la foto sin sudo.
        assert_eq!(
            parsear_salida(
                b"MAGI-FOTO\t1\t1\tno\nG\tE\tok\t-\nE\tA\tf\t1\t1\t~/.bashrc\nFIN\t1\n",
                Grupos::SUDO
            ),
            Err(ErrorFoto::Invalida(3))
        );
        assert_eq!(
            parsear_salida(&buena, Grupos::ANTES),
            Err(ErrorFoto::Invalida(2))
        );
    }

    #[test]
    fn sin_procesos_con_hora_de_inicio_se_dice() {
        let (_, procesos) = parsear_salida(
            b"MAGI-FOTO\t1\t1700000000\tno\nQ\tno_disponible\nFIN\t0\n",
            Grupos::NINGUNO.con_procesos(),
        )
        .unwrap();
        assert_eq!(
            procesos,
            Some(Procesos {
                disponible: false,
                lista: Vec::new(),
                mas: 0,
                huella: String::new(),
            })
        );
    }

    /// Un xorshift para mutar entradas de forma reproducible.
    fn azar(estado: &mut u64) -> u64 {
        *estado ^= *estado << 13;
        *estado ^= *estado >> 7;
        *estado ^= *estado << 17;
        *estado
    }

    /// `buena` con unos pocos bytes cambiados, quitados o añadidos.
    fn mutar(buena: &[u8], estado: &mut u64) -> Vec<u8> {
        const RAROS: [u8; 12] = [
            b'\t', b'\n', b'\r', 0, 0xff, 0xe2, b'-', b'9', b'F', b'H', b'E', b'~',
        ];
        let mut mutada = buena.to_vec();
        for _ in 0..=azar(estado) % 4 {
            if mutada.is_empty() {
                break;
            }
            let posicion = usize::try_from(azar(estado)).unwrap_or(0) % mutada.len();
            let byte = RAROS[usize::try_from(azar(estado)).unwrap_or(0) % RAROS.len()];
            match azar(estado) % 3 {
                0 => mutada[posicion] = byte,
                1 => {
                    mutada.remove(posicion);
                }
                _ => mutada.insert(posicion, byte),
            }
        }
        mutada
    }

    #[test]
    fn ninguna_salida_rota_entra_en_panico() {
        let buena = salida_de(&lineas_validas());
        let mut estado = 0x9E37_79B9_7F4A_7C15;
        for _ in 0..4000 {
            let mutada = mutar(&buena, &mut estado);
            for pedidos in [Grupos::CIERRE, Grupos::SUDO, Grupos::ANTES] {
                // Lo que valga, vale entero: nunca a medias.
                if let Ok((foto, _)) = parsear_salida(&mutada, pedidos) {
                    assert!(pedidos.grupos().all(|g| foto.grupos.contains_key(&g)));
                }
            }
        }
    }

    // ---------------------------------------------------------- comparación

    fn ent(
        grupo: Grupo,
        tipo: Tipo,
        tamano: Option<u64>,
        mtime: Option<i64>,
        sha: Option<u8>,
    ) -> EntradaFoto {
        EntradaFoto {
            grupo,
            tipo,
            tamano,
            mtime,
            sha256: sha.map(|byte| [byte; 32]),
        }
    }

    fn foto_con(ok: &[Grupo], entradas: Vec<(&str, EntradaFoto)>) -> Foto {
        Foto {
            epoca_host: 1_700_000_000,
            calculadora: Calculadora::Sha256sum,
            grupos: ok.iter().map(|g| (*g, EstadoGrupo::Ok)).collect(),
            entradas: entradas
                .into_iter()
                .map(|(ruta, entrada)| (ruta.to_string(), entrada))
                .collect(),
            sin_mirar: BTreeMap::new(),
        }
    }

    fn cambio(clase: ClaseCambio, grupo: Grupo, ruta: &str, aspectos: Aspectos) -> CambioFoto {
        CambioFoto {
            clase,
            grupo,
            ruta: ruta.into(),
            aspectos,
        }
    }

    #[test]
    fn comparar_ve_lo_nuevo_lo_cambiado_y_lo_borrado() {
        use Grupo::{A, B};
        use Tipo::Fichero as F;
        let antes = foto_con(
            &[A, B],
            vec![
                ("~/.bashrc", ent(B, F, Some(10), Some(100), Some(1))),
                (
                    "~/.ssh/authorized_keys",
                    ent(A, F, Some(5), Some(100), Some(2)),
                ),
                ("~/.profile", ent(B, F, Some(1), Some(1), Some(3))),
            ],
        );
        let despues = foto_con(
            &[A, B],
            vec![
                ("~/.bashrc", ent(B, F, Some(12), Some(200), Some(9))),
                ("~/.local/bin/x", ent(B, F, Some(1), Some(1), Some(4))),
                ("~/.profile", ent(B, F, Some(1), Some(1), Some(3))),
            ],
        );
        let comparacion = comparar(&antes, &despues, Grupos::ARRANQUE);
        assert_eq!(
            comparacion.cambios,
            vec![
                cambio(
                    ClaseCambio::Borrado,
                    A,
                    "~/.ssh/authorized_keys",
                    Aspectos::default()
                ),
                cambio(
                    ClaseCambio::Cambiado,
                    B,
                    "~/.bashrc",
                    Aspectos {
                        contenido: true,
                        tamano: true,
                        fecha: true,
                        tipo: false,
                    }
                ),
                cambio(ClaseCambio::Nuevo, B, "~/.local/bin/x", Aspectos::default()),
            ]
        );
        assert!(comparacion.grupos_sin_comprobar.is_empty());
        assert!(comparacion.no_leidas.is_empty());
        assert!(!comparacion.sin_hash);
        assert_eq!(comparacion.sin_mirar, 0);
        // Una foto comparada consigo misma no cambia.
        assert_eq!(
            comparar(&antes, &antes, Grupos::ARRANQUE),
            Comparacion::default()
        );
    }

    /// Hallazgo 12: `@home` (tipo `c`, en B) que pasa de «igual» a
    /// «distinto» (un `export HOME=…` en el arranque) es un cambio en B.
    #[test]
    fn un_home_que_deja_de_ser_el_de_passwd_es_un_cambio_en_b() {
        // El tamaño y el SHA-256 del texto (aquí, dos SHA-256 cualesquiera).
        let foto = |marca: &str| {
            let sha = if marca == "igual" { SHA_A } else { SHA_B };
            let salida = format!(
                "MAGI-FOTO\t1\t1700000000\tsha256sum\nG\tB\tok\t-\n\
                 E\tB\tc\t{}\t-\t@home\nH\t{sha}\t@home\nFIN\t1\n",
                marca.len()
            );
            parsear_salida(salida.as_bytes(), Grupos::NINGUNO.con(Grupo::B))
                .expect("foto")
                .0
        };
        let comparacion = comparar(
            &foto("igual"),
            &foto("distinto"),
            Grupos::NINGUNO.con(Grupo::B),
        );
        assert_eq!(comparacion.cambios.len(), 1, "{comparacion:?}");
        let cambio = &comparacion.cambios[0];
        assert_eq!(
            (cambio.clase, cambio.grupo, cambio.ruta.as_str()),
            (ClaseCambio::Cambiado, Grupo::B, "@home")
        );
        assert_eq!(
            comparar(
                &foto("igual"),
                &foto("igual"),
                Grupos::NINGUNO.con(Grupo::B)
            ),
            Comparacion::default()
        );
    }

    /// Una foto A, B y C (la de antes de la contraseña, R5) con las líneas
    /// `E`/`H` de B y C que se le den, leída como la del host.
    fn foto_antes_de_la_clave(b: &[String], c: &[String]) -> Foto {
        let mut lineas: Vec<String> = vec![
            "MAGI-FOTO\t1\t1700000000\tsha256sum".into(),
            "G\tA\tok\t-".into(),
            "E\tA\td\t-\t-\t~/.ssh".into(),
            "G\tB\tok\t-".into(),
        ];
        lineas.extend(b.iter().cloned());
        lineas.push("G\tC\tok\t-".into());
        lineas.extend(c.iter().cloned());
        let entradas = lineas
            .iter()
            .filter(|linea| linea.starts_with("E\t"))
            .count();
        lineas.push(format!("FIN\t{entradas}"));
        parsear_salida(&salida_de(&lineas), Grupos::ANTES_DE_LA_CLAVE)
            .expect("una foto de antes de la contraseña")
            .0
    }

    /// Lo que cambia entre dos fotos de antes de la contraseña, como lo compara
    /// la vía libre (A, B y C), en (clase, grupo, ruta).
    fn cambios_antes_de_la_clave(
        antes: &Foto,
        despues: &Foto,
    ) -> Vec<(ClaseCambio, Grupo, String)> {
        comparar(antes, despues, Grupos::ANTES_DE_LA_CLAVE)
            .cambios
            .into_iter()
            .map(|cambio| (cambio.clase, cambio.grupo, cambio.ruta))
            .collect()
    }

    /// Revisión de cierre de la 18b (R1, R2 y R5), lo que lee y compara la vía
    /// libre de las entradas nuevas del script: el destino de un enlace de A o
    /// B como una entrada más (`<ruta>@destino`, y lo que haya debajo si es una
    /// carpeta), `~/.bashrc.d` en B y las unidades de `systemd --user` (también
    /// las transitorias, en `/run/user/<uid>/systemd`) en C. Un `.bashrc`
    /// enlazado (stow) cuyo destino cambia es un cambio aunque el enlace siga
    /// igual; una entrada nueva en `~/.bashrc.d`, en el destino de
    /// `~/.local/bin` o en las unidades transitorias, también. Lo de C solo con
    /// los grupos de antes de la contraseña: con los del arranque (A y B) no se
    /// ve, que es justo el hueco de R5.
    #[test]
    fn los_destinos_de_los_enlaces_bashrc_d_y_lo_programado_cuentan_antes_de_la_clave() {
        let b_base = |destino_bashrc: &str| -> Vec<String> {
            vec![
                // ~/.bashrc -> ~/dotfiles/bashrc: el enlace (su SHA-256 es el de
                // su texto) y su destino.
                "E\tB\tl\t16\t1699990000\t~/.bashrc".into(),
                format!("H\t{SHA_A}\t~/.bashrc"),
                "E\tB\tf\t3771\t1699990001\t~/.bashrc@destino".into(),
                format!("H\t{destino_bashrc}\t~/.bashrc@destino"),
                // ~/.local/bin -> ~/dotfiles/bin, una carpeta: se baja a ella.
                "E\tB\tl\t14\t1699990000\t~/.local/bin".into(),
                format!("H\t{SHA_B}\t~/.local/bin"),
                "E\tB\td\t-\t-\t~/.local/bin@destino".into(),
                "E\tB\tf\t10\t1699990002\t~/.local/bin@destino/py".into(),
                format!("H\t{SHA_A}\t~/.local/bin@destino/py"),
                "E\tB\td\t-\t-\t~/.bashrc.d".into(),
            ]
        };
        let c_base = || -> Vec<String> {
            vec![
                "E\tC\tc\t0\t-\t@crontab".into(),
                "E\tC\td\t-\t-\t~/.config/systemd/user".into(),
                "E\tC\td\t-\t-\t/run/user/1000/systemd/transient".into(),
            ]
        };
        let base = foto_antes_de_la_clave(&b_base(SHA_A), &c_base());
        assert!(
            cambios_antes_de_la_clave(&base, &foto_antes_de_la_clave(&b_base(SHA_A), &c_base()))
                .is_empty(),
            "igual, sin cambios"
        );

        // El destino del .bashrc enlazado cambia; el enlace, no.
        let destino_cambiado = foto_antes_de_la_clave(&b_base(SHA_B), &c_base());
        assert_eq!(
            cambios_antes_de_la_clave(&base, &destino_cambiado),
            [(ClaseCambio::Cambiado, Grupo::B, "~/.bashrc@destino".into())]
        );
        // También con solo A y B: es el arranque de siempre.
        assert_eq!(
            comparar(&base, &destino_cambiado, Grupos::ARRANQUE)
                .cambios
                .len(),
            1
        );

        // Un sudo nuevo en el destino de ~/.local/bin.
        let mut b = b_base(SHA_A);
        b.push("E\tB\tf\t20\t1699990003\t~/.local/bin@destino/sudo".into());
        assert_eq!(
            cambios_antes_de_la_clave(&base, &foto_antes_de_la_clave(&b, &c_base())),
            [(
                ClaseCambio::Nuevo,
                Grupo::B,
                "~/.local/bin@destino/sudo".into()
            )]
        );

        // Un fichero nuevo en ~/.bashrc.d (Fedora y RHEL lo leen en cada exec).
        let mut b = b_base(SHA_A);
        b.push("E\tB\tf\t30\t1699990004\t~/.bashrc.d/x.sh".into());
        b.push(format!("H\t{SHA_B}\t~/.bashrc.d/x.sh"));
        assert_eq!(
            cambios_antes_de_la_clave(&base, &foto_antes_de_la_clave(&b, &c_base())),
            [(ClaseCambio::Nuevo, Grupo::B, "~/.bashrc.d/x.sh".into())]
        );

        // Una unidad transitoria nueva (un `systemd-run --user`): cuenta con C
        // y no con A y B solos.
        let mut c = c_base();
        c.push("E\tC\tf\t200\t1699990005\t/run/user/1000/systemd/transient/run-u7.service".into());
        let programada = foto_antes_de_la_clave(&b_base(SHA_A), &c);
        assert_eq!(
            cambios_antes_de_la_clave(&base, &programada),
            [(
                ClaseCambio::Nuevo,
                Grupo::C,
                "/run/user/1000/systemd/transient/run-u7.service".into()
            )]
        );
        assert!(comparar(&base, &programada, Grupos::ARRANQUE)
            .cambios
            .is_empty());

        // Una línea nueva en el crontab: cambia la salida de `crontab -l`.
        let mut c = c_base();
        c[0] = "E\tC\tc\t31\t-\t@crontab".into();
        c.push(format!("H\t{SHA_A}\t@crontab"));
        let mut c_antes = c_base();
        c_antes.push(format!("H\t{SHA_B}\t@crontab"));
        assert_eq!(
            cambios_antes_de_la_clave(
                &foto_antes_de_la_clave(&b_base(SHA_A), &c_antes),
                &foto_antes_de_la_clave(&b_base(SHA_A), &c)
            ),
            [(ClaseCambio::Cambiado, Grupo::C, "@crontab".into())]
        );
    }

    #[test]
    fn la_fecha_con_el_mismo_sha_no_cuenta_y_sin_sha_si() {
        use Grupo::B;
        let par = |a: EntradaFoto, d: EntradaFoto| {
            let antes = foto_con(&[B], vec![("~/.bashrc", a)]);
            let despues = foto_con(&[B], vec![("~/.bashrc", d)]);
            comparar(&antes, &despues, Grupos::NINGUNO.con(B))
                .cambios
                .first()
                .map(|cambio| cambio.aspectos)
        };
        let f = Tipo::Fichero;
        // Mismo SHA-256, otra fecha: no cuenta.
        assert_eq!(
            par(
                ent(B, f, Some(1), Some(1), Some(7)),
                ent(B, f, Some(1), Some(9), Some(7))
            ),
            None
        );
        // Sin SHA-256 en una de las dos: cuentan el tamaño y la fecha.
        assert_eq!(
            par(
                ent(B, f, Some(1), Some(1), Some(7)),
                ent(B, f, Some(1), Some(9), None)
            ),
            Some(Aspectos {
                fecha: true,
                ..Aspectos::default()
            })
        );
        assert_eq!(
            par(
                ent(B, f, Some(1), Some(1), None),
                ent(B, f, Some(2), Some(1), None)
            ),
            Some(Aspectos {
                tamano: true,
                ..Aspectos::default()
            })
        );
        // Lo que falta en una no cuenta.
        assert_eq!(
            par(
                ent(B, f, Some(1), None, None),
                ent(B, f, Some(1), Some(5), None)
            ),
            None
        );
        // El tipo.
        assert_eq!(
            par(
                ent(B, f, Some(1), Some(1), None),
                ent(B, Tipo::Enlace, Some(1), Some(1), None)
            ),
            Some(Aspectos {
                tipo: true,
                ..Aspectos::default()
            })
        );
        // En los directorios solo cuenta el tipo.
        let d = Tipo::Directorio;
        assert_eq!(
            par(
                ent(B, d, Some(1), Some(1), None),
                ent(B, d, Some(2), Some(2), None)
            ),
            None
        );
    }

    #[test]
    fn lo_que_no_se_pudo_leer_no_cuenta_como_cambio() {
        use Grupo::B;
        let f = |tipo| ent(B, tipo, Some(1), Some(1), None);
        let antes = foto_con(
            &[B],
            vec![
                ("~/.bashrc", f(Tipo::NoLeido)),
                ("~/.zshrc", f(Tipo::NoLeido)),
                ("~/.profile", f(Tipo::Fichero)),
            ],
        );
        let despues = foto_con(
            &[B],
            vec![
                ("~/.bashrc", f(Tipo::Fichero)),
                ("~/.profile", f(Tipo::NoLeido)),
                ("~/bin/nuevo", f(Tipo::NoLeido)),
            ],
        );
        let comparacion = comparar(&antes, &despues, Grupos::ARRANQUE);
        assert!(comparacion.cambios.is_empty());
        assert_eq!(
            comparacion.no_leidas,
            vec!["~/.bashrc", "~/.profile", "~/.zshrc", "~/bin/nuevo"]
        );
        // A no está en ninguna de las dos: sin comprobar.
        assert_eq!(comparacion.grupos_sin_comprobar, vec![Grupo::A]);
    }

    #[test]
    fn los_grupos_que_no_estan_bien_se_dicen_sin_comprobar() {
        use Grupo::{A, B, E};
        let f = || ent(B, Tipo::Fichero, Some(1), Some(1), None);
        let mut antes = foto_con(&[A], vec![("~/.bashrc", f())]);
        antes
            .grupos
            .insert(B, EstadoGrupo::NoDisponible("HOME no absoluto".into()));
        let despues = foto_con(&[A, B], vec![("~/.zshrc", f())]);
        let comparacion = comparar(&antes, &despues, Grupos::ARRANQUE.con(E));
        // Lo de B no se compara: ni el borrado ni el nuevo.
        assert!(comparacion.cambios.is_empty());
        assert_eq!(comparacion.grupos_sin_comprobar, vec![B, E]);
    }

    #[test]
    fn lo_sin_mirar_y_lo_sin_sha_se_dicen() {
        use Grupo::{A, B};
        let mut antes = foto_con(&[A], vec![]);
        let mut despues = foto_con(&[A], vec![]);
        antes.sin_mirar.insert(A, 3);
        despues.sin_mirar.insert(A, 5);
        // B no se compara: su «sin mirar» no cuenta.
        despues.sin_mirar.insert(B, 50);
        despues.calculadora = Calculadora::No;
        let comparacion = comparar(&antes, &despues, Grupos::ARRANQUE);
        assert_eq!(comparacion.sin_mirar, 5);
        assert!(comparacion.sin_hash);
        // Sin nada comparado no se dice «sin SHA-256».
        assert!(!comparar(&antes, &despues, Grupos::NINGUNO.con(B)).sin_hash);
    }

    #[test]
    fn las_rutas_de_los_cambios_salen_saneadas_y_acotadas() {
        use Grupo::B;
        let f = || ent(B, Tipo::Fichero, Some(1), Some(1), None);
        let larga = format!("~/bin/{}", "n".repeat(2000));
        let antes = foto_con(&[B], vec![]);
        let despues = foto_con(
            &[B],
            vec![("~/bin/a\u{1b}[31m\u{202E}b", f()), (larga.as_str(), f())],
        );
        let comparacion = comparar(&antes, &despues, Grupos::NINGUNO.con(B));
        let rutas: Vec<&str> = comparacion
            .cambios
            .iter()
            .map(|c| c.ruta.as_str())
            .collect();
        assert_eq!(rutas[0], "~/bin/a\u{FFFD}[31m\u{FFFD}b");
        assert!(rutas[1].len() <= MAX_RUTA_RESUMEN && rutas[1].ends_with('…'));
        // El aviso del arranque las lleva igual.
        let aviso = aviso_de_arranque(Some(&comparacion));
        assert_eq!(aviso.cambios[0].ruta, rutas[0]);
    }

    // --------------------------------------------------- fichero de estado

    fn foto_e() -> Foto {
        let salida = salida_de(&[
            "MAGI-FOTO\t1\t1700000050\tshasum".to_string(),
            "G\tE\tok\t-".into(),
            "E\tE\tf\t700\t1699990000\t/etc/sudoers".into(),
            "E\tE\td\t-\t-\t/etc/sudoers.d".into(),
            format!("H\t{SHA_A}\t/etc/sudoers"),
            "R\tE\t2".into(),
            "FIN\t2".into(),
        ]);
        parsear_salida(&salida, Grupos::SUDO).unwrap().0
    }

    fn estado_completo() -> EstadoGuardado {
        let (antes, _) = parsear_salida(&salida_de(&lineas_validas()), Grupos::CIERRE).unwrap();
        EstadoGuardado {
            modo_id: 7,
            host_id: 3,
            host: "web-01".into(),
            desde_epoca: 1_700_000_000,
            caduca_en: "2026-12-19 14:20:00".into(),
            renovado_en: Some("2026-12-19 13:50:00".into()),
            foto_antes: FotoGuardada::Tomada(antes),
            foto_e: Some(foto_e()),
            procesos_desde: Some(1_699_999_998),
            recuentos: RecuentosLibre {
                lecturas: 1,
                ordenes: 2,
                ordenes_libres: 3,
                escrituras: 4,
                acciones: 5,
                snippets: 6,
                sudo: 7,
            },
            sudo_ventana: true,
            rutas_escritas: vec!["/etc/nginx/conf.d/app.conf".into(), "~/notas.txt".into()],
            acciones: vec!["nginx.service reiniciar".into()],
            snippets: vec!["copia de seguridad".into()],
            agentes: vec!["claude".into(), "otro".into()],
        }
    }

    fn estado_vacio(foto_antes: FotoGuardada) -> EstadoGuardado {
        EstadoGuardado {
            modo_id: 1,
            host_id: 1,
            host: "db-01".into(),
            desde_epoca: 1_700_000_000,
            caduca_en: "2026-12-19 14:20:00".into(),
            renovado_en: None,
            foto_antes,
            foto_e: None,
            procesos_desde: None,
            recuentos: RecuentosLibre::default(),
            sudo_ventana: false,
            rutas_escritas: Vec::new(),
            acciones: Vec::new(),
            snippets: Vec::new(),
            agentes: Vec::new(),
        }
    }

    #[test]
    fn el_fichero_de_estado_hace_ida_y_vuelta() {
        for estado in [
            estado_completo(),
            estado_vacio(FotoGuardada::NoTomada),
            estado_vacio(FotoGuardada::Fallida),
        ] {
            let texto = estado.a_texto();
            assert!(texto.starts_with("MAGI-FOTO-LIBRE\t1\n"), "{texto}");
            assert_eq!(EstadoGuardado::de_texto(texto.as_bytes()), Ok(estado));
        }
        // Una foto de antes vacía (sin grupos) también se distingue de «no tomada».
        let vacia = estado_vacio(FotoGuardada::Tomada(foto_con(&[], vec![])));
        assert_eq!(
            EstadoGuardado::de_texto(vacia.a_texto().as_bytes()),
            Ok(vacia)
        );
        // Solo rutas y recuentos: ni procesos ni sus argumentos.
        let texto = estado_completo().a_texto();
        assert!(!texto.contains("python3") && !texto.contains("\nP\t"));
    }

    #[test]
    fn el_escritor_nunca_deja_un_fichero_ilegible() {
        let mut estado = estado_completo();
        estado.host = "web\t01\nx\r".into();
        estado.caduca_en = "a\tb".into();
        estado.renovado_en = Some("x".repeat(500));
        estado.rutas_escritas = (0..60).map(|n| format!("/tmp/a\nb{n}")).collect();
        estado.rutas_escritas[0] = format!("/{}", "r".repeat(5000));
        estado.acciones = vec!["á".repeat(1000)];
        estado.snippets = vec![String::new()];
        estado.agentes = vec!["con\0nul".into()];
        estado.desde_epoca = -5;
        estado.procesos_desde = Some(-2);
        let leido = EstadoGuardado::de_texto(estado.a_texto().as_bytes()).unwrap();
        assert_eq!(leido.host, "web?01?x?");
        assert_eq!(leido.caduca_en, "a?b");
        assert!(leido.renovado_en.unwrap().len() <= MAX_FECHA);
        assert_eq!(leido.rutas_escritas.len(), MAX_LISTA_GUARDADA);
        assert!(leido.rutas_escritas[0].len() <= MAX_RUTA);
        assert_eq!(leido.rutas_escritas[1], "/tmp/a?b1");
        assert!(leido.acciones[0].len() <= MAX_NOMBRE_GUARDADO);
        assert_eq!(leido.snippets, vec![String::new()]);
        assert_eq!(leido.agentes, vec!["con?nul".to_string()]);
        assert_eq!((leido.desde_epoca, leido.procesos_desde), (0, Some(0)));
        assert_eq!(leido.foto_antes, estado.foto_antes);
    }

    #[test]
    fn un_fichero_a_medias_o_raro_no_vale() {
        let bueno = estado_completo().a_texto();
        for fin in 0..bueno.len() {
            if bueno.is_char_boundary(fin) {
                assert!(
                    EstadoGuardado::de_texto(&bueno.as_bytes()[..fin]).is_err(),
                    "cortado en {fin}"
                );
            }
        }
        let lineas: Vec<&str> = bueno.lines().collect();
        let con = |indice: usize, nueva: &str| {
            let otras: Vec<&str> = lineas
                .iter()
                .enumerate()
                .map(|(i, linea)| if i == indice { nueva } else { *linea })
                .collect();
            salida_de(&otras)
        };
        let leer = |bytes: Vec<u8>| EstadoGuardado::de_texto(&bytes);
        // Las `M` van en este orden: modo, host, desde, firma, foto,
        // procesos_desde, foto_e.
        for (indice, nueva) in [
            (1, "M\tmodo\t0"),
            (1, "M\tmodo\t-3"),
            (1, "M\tmodo\t9223372036854775808"),
            (1, "M\thost\t3"),
            (2, "M\thost\tx\tweb-01"),
            (3, "M\tdesde\t1099511627777"),
            (4, "M\tfirma\t2026"),
            (5, "M\tfoto\tno_tomada\tsha256sum"),
            (5, "M\tfoto\t1700000000\tmd5"),
            (6, "M\tprocesos_desde\tayer"),
            (7, "M\tfoto_e\t1\tno\tde más"),
            (8, "M\tclave\tsecreta"),
            (8, "G\tA\tok"),
            (8, "G\tZ\tok\t-"),
            (8, "X\tcualquier cosa"),
        ] {
            assert_eq!(
                leer(con(indice, nueva)),
                Err(ErrorFoto::Invalida(indice + 1)),
                "{nueva:?}"
            );
        }
        let posicion = |prefijo: &str| {
            lineas
                .iter()
                .position(|linea| linea.starts_with(prefijo))
                .unwrap()
        };
        let f = posicion("F\t");
        let fe = posicion("FE\t");
        let c = posicion("C\t");
        let w = posicion("W\t");
        for (indice, nueva) in [
            (f, "F\tA\td\t-\t-\t".to_string() + SHA_A + "\t~/.ssh"),
            (f, "F\tA\tf\t1\t1\t-\trelativa".to_string()),
            (f, "F\tA\tf\t1\t1\tbeef\t~/.x".to_string()),
            (fe, "FE\tA\tf\t1\t1\t-\t/etc/sudoers".to_string()),
            (c, "C\t1\t2\t3\t4\t5\t6\t7".to_string()),
            (c, "C\t1\t2\t3\t4\t5\t6\t7\t2".to_string()),
            (c, "C\t1\t2\t3\t4\t5\t6\t4294967296\t0".to_string()),
            (w, "M\tmodo\t7".to_string()),
            (w, "W\t".to_string() + &"r".repeat(MAX_RUTA + 1)),
            (w, "W\ta\rb".to_string()),
        ] {
            assert_eq!(
                leer(con(indice, &nueva)),
                Err(ErrorFoto::Invalida(indice + 1)),
                "{nueva:?}"
            );
        }
        // Dos `M` iguales, una `F` repetida o un `C` de más.
        let mut repetidas = lineas.clone();
        repetidas.insert(2, lineas[1]);
        assert_eq!(leer(salida_de(&repetidas)), Err(ErrorFoto::Invalida(3)));
        let mut repetidas = lineas.clone();
        repetidas.insert(f + 1, lineas[f]);
        assert_eq!(leer(salida_de(&repetidas)), Err(ErrorFoto::Invalida(f + 2)));
        let mut repetidas = lineas.clone();
        repetidas.insert(c + 1, lineas[c]);
        assert_eq!(leer(salida_de(&repetidas)), Err(ErrorFoto::Invalida(c + 2)));
        // Una foto que no se tomó no lleva líneas `F`.
        let no_tomada = estado_vacio(FotoGuardada::NoTomada).a_texto();
        let mut con_f: Vec<&str> = no_tomada.lines().collect();
        con_f.insert(7, "F\tA\tf\t1\t1\t-\t~/.x");
        assert_eq!(leer(salida_de(&con_f)), Err(ErrorFoto::Invalida(8)));
        // Ni `FE` sin su `M foto_e`.
        let mut con_fe: Vec<&str> = no_tomada.lines().collect();
        con_fe.insert(7, "FE\tE\tf\t1\t1\t-\t/etc/sudoers");
        assert_eq!(leer(salida_de(&con_fe)), Err(ErrorFoto::Invalida(8)));
        // 51 `W`.
        let mut muchas: Vec<String> = no_tomada.lines().map(str::to_string).collect();
        let fin = muchas.pop().unwrap();
        let ultima = muchas.len();
        muchas.extend((0..=MAX_LISTA_GUARDADA).map(|n| format!("W\t/tmp/{n}")));
        muchas.push(format!("FIN\t{}", muchas.len() - 1));
        assert!(fin.starts_with("FIN\t"));
        assert_eq!(
            leer(salida_de(&muchas)),
            Err(ErrorFoto::Invalida(ultima + MAX_LISTA_GUARDADA + 1))
        );
        // Sin una `M` obligatoria, con un `FIN` que no cuadra o con algo detrás.
        let sin_desde: Vec<&str> = lineas
            .iter()
            .copied()
            .filter(|linea| !linea.starts_with("M\tdesde"))
            .collect();
        assert_eq!(leer(salida_de(&sin_desde)), Err(ErrorFoto::Incompleta));
        let ultimo = lineas.len() - 1;
        assert_eq!(leer(con(ultimo, "FIN\t3")), Err(ErrorFoto::Incompleta));
        let mut detras = lineas.clone();
        detras.push("W\t/tmp/x");
        assert_eq!(
            leer(salida_de(&detras)),
            Err(ErrorFoto::Invalida(lineas.len() + 1))
        );
        // La cabecera.
        assert_eq!(
            leer(con(0, "MAGI-FOTO-LIBRE\t2")),
            Err(ErrorFoto::Invalida(1))
        );
        assert_eq!(leer(con(0, "otra cosa")), Err(ErrorFoto::Incompleta));
        assert_eq!(
            EstadoGuardado::de_texto(&vec![b'M'; MAX_SALIDA + 1]),
            Err(ErrorFoto::DemasiadoGrande)
        );
    }

    #[test]
    fn ningun_fichero_roto_entra_en_panico() {
        let bueno = estado_completo().a_texto().into_bytes();
        let mut estado = 0x2545_F491_4F6C_DD1D;
        for _ in 0..4000 {
            let _ = EstadoGuardado::de_texto(&mutar(&bueno, &mut estado));
        }
    }

    // ------------------------------------------------------------- resumen

    fn datos<'a>(resultado: ResultadoCierre<'a>, recuentos: RecuentosLibre) -> DatosResumen<'a> {
        DatosResumen {
            host_id: 3,
            host: "web-01",
            recuentos,
            sudo_ventana: false,
            rutas_escritas: &[],
            acciones: &[],
            snippets: &[],
            resultado,
        }
    }

    fn procesos_de(lista: &[(u32, &str)]) -> Procesos {
        Procesos {
            disponible: true,
            lista: lista
                .iter()
                .map(|(pid, args)| Proceso {
                    pid: *pid,
                    inicio_epoca: 1_700_000_100,
                    args: (*args).to_string(),
                })
                .collect(),
            mas: 0,
            huella: String::new(),
        }
    }

    #[test]
    fn sin_actividad_es_nada_o_solo_lectura() {
        let resumen = resumen_host(&datos(
            ResultadoCierre::SinActividad,
            RecuentosLibre::default(),
        ));
        assert_eq!(resumen.comprobacion, Comprobacion::Nada);
        assert!(!resumen.en_rojo);
        let lecturas = RecuentosLibre {
            lecturas: 4,
            ..RecuentosLibre::default()
        };
        let resumen = resumen_host(&datos(ResultadoCierre::SinActividad, lecturas));
        assert_eq!(resumen.comprobacion, Comprobacion::SoloLectura);
        assert_eq!((resumen.host_id, resumen.host.as_str()), (3, "web-01"));
        assert_eq!(resumen.recuentos, lecturas);
        assert!(!resumen.en_rojo);
        let reintentando = resumen_host(&datos(ResultadoCierre::Reintentando, lecturas));
        assert_eq!(reintentando.comprobacion, Comprobacion::Reintentando);
    }

    #[test]
    fn lo_que_cambio_o_sigue_vivo_va_en_rojo() {
        let recuentos = RecuentosLibre {
            ordenes_libres: 3,
            ..RecuentosLibre::default()
        };
        let sin_cambios = Comparacion::default();
        let con_cambios = Comparacion {
            cambios: vec![cambio(
                ClaseCambio::Nuevo,
                Grupo::B,
                "~/bin/x",
                Aspectos::default(),
            )],
            ..Comparacion::default()
        };
        let nadie = procesos_de(&[]);
        let uno = procesos_de(&[(4121, "sleep 999")]);
        let mut solo_mas = procesos_de(&[]);
        solo_mas.mas = 3;
        let resumen = |resultado| resumen_host(&datos(resultado, recuentos));

        let r = resumen(ResultadoCierre::Comparada {
            comparacion: &sin_cambios,
            procesos: Some(&nadie),
        });
        assert_eq!(r.comprobacion, Comprobacion::SinCambios);
        assert!(!r.en_rojo && r.procesos_disponibles);

        let r = resumen(ResultadoCierre::Comparada {
            comparacion: &con_cambios,
            procesos: Some(&nadie),
        });
        assert_eq!(r.comprobacion, Comprobacion::ConCambios);
        assert_eq!(r.cambios, con_cambios.cambios);
        assert!(r.en_rojo);

        let r = resumen(ResultadoCierre::Comparada {
            comparacion: &sin_cambios,
            procesos: Some(&uno),
        });
        assert_eq!(r.comprobacion, Comprobacion::SinCambios);
        assert_eq!(
            r.procesos,
            vec![ProcesoVivo {
                pid: 4121,
                inicio_epoca: Some(1_700_000_100),
                argumentos: "sleep 999".into(),
            }]
        );
        assert!(r.en_rojo);

        // Sin foto de antes los procesos se miran igual.
        let r = resumen(ResultadoCierre::SinFotoDeAntes {
            procesos: Some(&uno),
        });
        assert_eq!(r.comprobacion, Comprobacion::SinFotoDeAntes);
        assert!(r.en_rojo);
        let r = resumen(ResultadoCierre::SinFotoDeAntes { procesos: None });
        assert!(!r.en_rojo && !r.procesos_disponibles);

        // Procesos de más sin lista (lo dijo el host) también van en rojo.
        let r = resumen(ResultadoCierre::SinFotoDeAntes {
            procesos: Some(&solo_mas),
        });
        assert_eq!(r.procesos_mas, 3);
        assert!(r.en_rojo);
    }

    #[test]
    fn sin_comprobar_se_dice_con_su_motivo() {
        let recuentos = RecuentosLibre {
            escrituras: 1,
            ..RecuentosLibre::default()
        };
        let r = resumen_host(&datos(
            ResultadoCierre::SinComprobar {
                motivo: "el host no respondió\u{1b}[2J\u{202E}",
            },
            recuentos,
        ));
        assert_eq!(
            r.comprobacion,
            Comprobacion::SinComprobar {
                motivo: "el host no respondió\u{FFFD}[2J\u{FFFD}".into()
            }
        );
        assert!(!r.en_rojo);
        // Sin ningún grupo de A a D comparado, no es «sin cambios».
        let nada = Comparacion {
            grupos_sin_comprobar: vec![Grupo::A, Grupo::B, Grupo::C, Grupo::D],
            ..Comparacion::default()
        };
        let r = resumen_host(&datos(
            ResultadoCierre::Comparada {
                comparacion: &nada,
                procesos: None,
            },
            recuentos,
        ));
        assert!(matches!(r.comprobacion, Comprobacion::SinComprobar { .. }));
        assert_eq!(r.grupos_sin_comprobar, nada.grupos_sin_comprobar);
        // Con E sin comprobar y lo demás comparado, sí.
        let solo_e = Comparacion {
            grupos_sin_comprobar: vec![Grupo::E],
            no_leidas: vec!["~/.profile".into()],
            sin_mirar: 2,
            sin_hash: true,
            ..Comparacion::default()
        };
        let r = resumen_host(&datos(
            ResultadoCierre::Comparada {
                comparacion: &solo_e,
                procesos: None,
            },
            recuentos,
        ));
        assert_eq!(r.comprobacion, Comprobacion::SinCambios);
        assert_eq!(r.grupos_sin_comprobar, vec![Grupo::E]);
        // Lo que no se pudo leer cuenta como sin mirar.
        assert_eq!(r.sin_mirar, 3);
        assert!(r.sin_hash);
    }

    #[test]
    fn los_argumentos_se_tapan_antes_de_recortarlos() {
        let token = format!("ghp_{}", "A".repeat(36));
        // Recortar antes de tapar dejaría «ghp_AAAAAAAAAAAAA» a la vista: el
        // trozo ya no casa con el patrón.
        let largos = format!("{} {token}", "x".repeat(185));
        let cortos =
            format!("curl -H 'Authorization: Bearer abc123def456' --password hunter2 {token}");
        let procesos = procesos_de(&[(1, &largos), (2, &cortos)]);
        let r = resumen_host(&datos(
            ResultadoCierre::SinFotoDeAntes {
                procesos: Some(&procesos),
            },
            RecuentosLibre::default(),
        ));
        let largo = &r.procesos[0].argumentos;
        assert!(
            !largo.contains("ghp_") && !largo.contains("AAAA"),
            "{largo}"
        );
        // Sin media marca de tapado.
        assert!(!largo.contains('⟦'), "{largo}");
        assert_eq!(largo.chars().count(), 187);
        assert!(largo.ends_with('…'));
        let corto = &r.procesos[1].argumentos;
        for secreto in ["abc123def456", "hunter2", "ghp_"] {
            assert!(!corto.contains(secreto), "{corto}");
        }
        assert!(corto.contains("⟦tapado: token de GitHub⟧"), "{corto}");
        // Nunca más de 200 caracteres, con el `…`.
        let enorme = procesos_de(&[(3, &"z".repeat(MAX_ARGUMENTOS))]);
        let r = resumen_host(&datos(
            ResultadoCierre::SinFotoDeAntes {
                procesos: Some(&enorme),
            },
            RecuentosLibre::default(),
        ));
        assert_eq!(
            r.procesos[0].argumentos.chars().count(),
            MAX_ARGUMENTOS_RESUMEN
        );
    }

    #[test]
    fn el_resumen_sanea_lo_que_viene_de_fuera() {
        let rutas = vec!["/tmp/a\u{202E}b".to_string()];
        let acciones = vec!["nginx\u{1b}[31m reiniciar".to_string()];
        let snippets = vec!["copia\u{200B}".to_string()];
        let procesos = procesos_de(&[(7, "sleep\u{0}\u{2066} 9\u{7}")]);
        let r = resumen_host(&DatosResumen {
            host: "web\n01",
            rutas_escritas: &rutas,
            acciones: &acciones,
            snippets: &snippets,
            ..datos(
                ResultadoCierre::SinFotoDeAntes {
                    procesos: Some(&procesos),
                },
                RecuentosLibre::default(),
            )
        });
        assert_eq!(r.host, "web\u{FFFD}01");
        assert_eq!(r.rutas_escritas, vec!["/tmp/a\u{FFFD}b"]);
        assert_eq!(r.acciones, vec!["nginx\u{FFFD}[31m reiniciar"]);
        assert_eq!(r.snippets, vec!["copia\u{FFFD}"]);
        assert_eq!(r.procesos[0].argumentos, "sleep\u{FFFD}\u{FFFD} 9\u{FFFD}");
    }

    /// Un resumen con todo al máximo y caracteres de cuatro bytes.
    fn peor_resumen() -> ResumenHostLibre {
        let ancho = "\u{1D538}";
        let rutas: Vec<String> = (0..40)
            .map(|_| format!("/{}", ancho.repeat(1000)))
            .collect();
        let nombres: Vec<String> = (0..40).map(|_| ancho.repeat(1000)).collect();
        let comparacion = Comparacion {
            cambios: (0..80)
                .map(|n| {
                    cambio(
                        ClaseCambio::Cambiado,
                        Grupo::D,
                        &format!("/etc/{n}{}", ancho.repeat(1000)),
                        Aspectos::default(),
                    )
                })
                .collect(),
            grupos_sin_comprobar: vec![Grupo::E],
            ..Comparacion::default()
        };
        let mut procesos = procesos_de(&[]);
        procesos.lista = (1..=MAX_PROCESOS as u32)
            .map(|pid| Proceso {
                pid,
                inicio_epoca: 1,
                args: ancho.repeat(MAX_ARGUMENTOS / 4),
            })
            .collect();
        procesos.mas = 7;
        resumen_host(&DatosResumen {
            host_id: 1,
            host: &ancho.repeat(500),
            recuentos: RecuentosLibre::default(),
            sudo_ventana: true,
            rutas_escritas: &rutas,
            acciones: &nombres,
            snippets: &nombres,
            resultado: ResultadoCierre::Comparada {
                comparacion: &comparacion,
                procesos: Some(&procesos),
            },
        })
    }

    #[test]
    fn el_resumen_lleva_sus_topes_y_cabe_en_una_linea() {
        let r = peor_resumen();
        assert_eq!(r.rutas_escritas.len(), MAX_LISTA_RESUMEN);
        assert_eq!(r.acciones.len(), MAX_LISTA_RESUMEN);
        assert_eq!(r.snippets.len(), MAX_LISTA_RESUMEN);
        assert_eq!((r.cambios.len(), r.cambios_mas), (MAX_CAMBIOS_RESUMEN, 30));
        assert_eq!(
            (r.procesos.len(), r.procesos_mas),
            (
                MAX_PROCESOS_RESUMEN,
                (MAX_PROCESOS - MAX_PROCESOS_RESUMEN) as u32 + 7
            )
        );
        assert!(r.host.len() <= MAX_NOMBRE_RESUMEN);
        assert!(r
            .rutas_escritas
            .iter()
            .all(|ruta| ruta.len() <= MAX_RUTA_RESUMEN));
        assert!(r.acciones.iter().all(|a| a.len() <= MAX_NOMBRE_RESUMEN));
        assert!(r.cambios.iter().all(|c| c.ruta.len() <= MAX_RUTA_RESUMEN));
        assert!(r
            .procesos
            .iter()
            .all(|p| p.argumentos.chars().count() <= MAX_ARGUMENTOS_RESUMEN));
        assert!(r.en_rojo);
        // 32 hosts así caben en un mensaje del protocolo.
        let bytes = serde_json::to_vec(&r).unwrap().len();
        assert!(bytes * 32 < crate::protocolo::LINEA_MAXIMA, "{bytes}");
    }

    // ------------------------------------------------------------ registro

    #[test]
    fn el_detalle_de_la_foto_no_lleva_rutas() {
        let (foto, _) = parsear_salida(&salida_de(&lineas_validas()), Grupos::CIERRE).unwrap();
        let detalle = detalle_registro_foto(&foto);
        assert_eq!(
            detalle,
            "6 entradas · A 2 · B 3 · C 1 · D no disponible · 3 sin mirar · SHA-256 con \
             sha256sum · D «sin permiso»"
        );
        let mut sin_sha = foto.clone();
        sin_sha.calculadora = Calculadora::No;
        sin_sha
            .grupos
            .insert(Grupo::A, EstadoGrupo::NoDisponible("«falso» · x".into()));
        let detalle = detalle_registro_foto(&sin_sha);
        assert!(detalle.contains("sin SHA-256 (solo tamaño y fecha)"));
        assert!(detalle.contains("A «‹falso› \u{FFFD} x»"), "{detalle}");
        assert!(!detalle.contains('~'));
    }

    #[test]
    fn el_detalle_del_cierre_lleva_lo_que_paso_acotado_y_tapado() {
        let token = format!("ghp_{}", "B".repeat(40));
        let resumen = ResumenHostLibre {
            host_id: 3,
            host: "web-01".into(),
            recuentos: RecuentosLibre {
                lecturas: 1,
                ordenes: 14,
                ordenes_libres: 9,
                escrituras: 2,
                acciones: 1,
                snippets: 0,
                sudo: 2,
            },
            sudo_ventana: true,
            rutas_escritas: vec!["/etc/nginx/conf.d/app.conf".into()],
            acciones: vec!["nginx.service reiniciar".into()],
            snippets: Vec::new(),
            comprobacion: Comprobacion::ConCambios,
            cambios: vec![
                cambio(
                    ClaseCambio::Cambiado,
                    Grupo::B,
                    "~/.bashrc",
                    Aspectos::default(),
                ),
                cambio(
                    ClaseCambio::Nuevo,
                    Grupo::B,
                    "~/x» · nuevo «~/y",
                    Aspectos::default(),
                ),
            ],
            cambios_mas: 4,
            procesos: vec![ProcesoVivo {
                pid: 4121,
                inicio_epoca: Some(1),
                argumentos: format!("python3 -m http.server 8000 {token}"),
            }],
            procesos_mas: 0,
            procesos_disponibles: true,
            sin_hash: false,
            sin_mirar: 2,
            grupos_sin_comprobar: vec![Grupo::E],
            en_rojo: true,
            retenida: false,
            ptrace: crate::agentes::peticiones::Ptrace::Cerrado,
        };
        let detalle = detalle_registro_cerrado(&resumen);
        assert!(
            detalle.starts_with(
                "comprobación con cambios · 1 lecturas · 14 órdenes · 9 órdenes libres · 2 \
                 escrituras · 1 acciones · 0 snippets · sudo 2 hasta el fin · 6 cambios · 1 \
                 procesos vivos · retenida no · ptrace cerrado · 2 sin mirar · sin comprobar E \
                 · host «web-01»"
            ),
            "{detalle}"
        );
        assert!(detalle.contains("escribió «/etc/nginx/conf.d/app.conf»"));
        assert!(detalle.contains("cambiado «~/.bashrc»"));
        // El texto del host no cierra sus comillas ni abre un segmento.
        assert!(
            detalle.contains("nuevo «~/x› \u{FFFD} nuevo ‹~/y»"),
            "{detalle}"
        );
        assert!(detalle.contains("y 4 cambios más"));
        assert!(detalle.contains("sigue 4121 «python3 -m http.server 8000 ⟦tapado"));
        assert!(!detalle.contains("ghp_"));
        assert_eq!(detalle.matches('«').count(), detalle.matches('»').count());

        // Sin comprobar, con su motivo; y nunca más de 8 KiB.
        let mut peor = peor_resumen();
        peor.comprobacion = Comprobacion::SinComprobar {
            motivo: "plazo".into(),
        };
        let detalle = detalle_registro_cerrado(&peor);
        assert!(detalle.len() <= MAX_REGISTRO);
        assert!(detalle.starts_with("comprobación sin comprobar"));
        assert!(detalle.contains("motivo «plazo»"));
    }
}
