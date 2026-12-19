//! La foto de la vía libre (Fase 18b, informe §7.7 y §7.8): lo que se mira de un
//! host antes y después de una vía libre para decir, al acabar, qué cambió y qué
//! sigue vivo. Guarda tipo, tamaño, fecha y SHA-256 de cada entrada de una lista
//! fija (grupos A a E) y los procesos (F), **nunca el contenido**.
//!
//! CONTRATO-S2-T2: la pista de la foto escribe el parseo de la salida de
//! `agentes.sh foto` y `foto_sudo` (entrada no fiable, con topes y sin pánicos),
//! la comparación, el fichero de estado y el resumen, con las firmas que ya
//! están aquí (hoy devuelven lo del lado seguro: nada parsea y nada se da por
//! comparado). Ya hechos en el contrato: [`Grupos`] (con su argumento),
//! [`Grupo::letra`], [`Calculadora`] y [`Tipo`] con sus textos, [`Foto::solo`],
//! [`Foto::unir_e`] y [`aviso_de_arranque`].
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
//! PN\t<n>
//! Q\tno_disponible
//! FIN\t<n entradas>
//! ```
//!
//! - `G`: una por grupo pedido. `no_disponible` lleva su motivo (`HOME` no
//!   absoluto; en E, `pide_clave`, `rechazada`, `no_permitido`, `sin_sudo` o
//!   `plazo`).
//! - `E`: una por entrada. Tipos: `f` fichero, `d` directorio, `l` enlace (su `H`
//!   es el SHA-256 del texto de `readlink`), `o` otro, `c` salida de una orden
//!   (`@crontab`, `@atq`, `@crontab_root`), `x` nombre raro (lleva tabulador, salto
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
//!   REGISTRO no lleva `/home/usuario`); las del sistema, absolutas.
//!
//! La lista fija (informe §7.7): A, `~/.ssh` (`d`) y sus entradas a un nivel; B,
//! los ficheros de arranque del shell y un nivel de `~/bin` y `~/.local/bin`; C,
//! `@crontab`, `@atq` y `~/.config/systemd/user` a dos niveles; D, los del
//! sistema (`/etc/cron.d` y `/etc/profile.d` a un nivel y `/etc/systemd/system` a
//! dos); E, `/etc/sudoers`, `/etc/sudoers.d/`, `/root/.ssh/authorized_keys` y
//! `@crontab_root`.
//!
//! # Lectura (T2: entrada no fiable, nunca pánico)
//!
//! [`parsear_salida`]: 2 MiB y 3000 líneas como mucho ([`MAX_SALIDA`],
//! [`MAX_LINEAS`]); cabecera y `FIN` obligatorios; un tipo de línea desconocido,
//! un grupo no pedido, una ruta repetida o un `H` sin su `E` son
//! [`ErrorFoto::Invalida`]; la ruta, 1024 bytes como mucho y, si no es UTF-8, con
//! `from_utf8_lossy`; el SHA-256, 64 hex en minúscula; el tamaño, `u64`; la
//! fecha, de 0 a 2^40; 400 entradas entre A y D y 100 en E; 200 `P` con
//! argumentos de 4 KiB.
//!
//! # Comparación (T2)
//!
//! [`comparar`]: por ruta, solo en los grupos que están `ok` en las dos fotos
//! (los demás van a `grupos_sin_comprobar`). Solo en la de después, `nuevo`;
//! solo en la de antes, `borrado`; `cambiado` si cambia el tipo, si con SHA-256
//! en las dos el SHA-256 es otro, o, sin SHA-256 en alguna, si cambia el tamaño
//! o la fecha (con el mismo SHA-256 la fecha no cuenta; en los directorios solo
//! cuenta el tipo). Lo `?` en cualquiera de las dos va a `no_leidas` y no cuenta
//! como cambio. Con algo sin mirar, `sin_mirar > 0` (cerca del tope puede haber
//! falsos nuevos o borrados: se dice).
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
//! M\tfoto\t<época del host>|fallida|no_tomada\t<calculadora>
//! M\tprocesos_desde\t<época del host>
//! G/F/R …   la foto de antes (F\t<grupo>\t<tipo>\t<tam>\t<mtime>\t<sha|->\t<ruta>)
//! GE/FE …   la foto E, si la hay
//! C\t<lecturas>\t<ordenes>\t<ordenes_libres>\t<escrituras>\t<acciones>\t<snippets>\t<sudo>\t<sudo_ventana 0|1>
//! W\t<ruta escrita>   A\t<acción>   S\t<snippet>   N\t<agente>   (50 como mucho cada una)
//! FIN
//! ```
//!
//! Solo rutas, nombres y recuentos: nunca contenido, salidas ni contraseñas
//! (desviación H4 del diseño del Sprint 2). Lo que se lee del fichero es entrada
//! no fiable: nada de él elige un host (el `host_id` se valida contra HOSTS).
//!
//! # El resumen (T2)
//!
//! [`resumen_host`] arma el [`ResumenHostLibre`] de un host: los argumentos de
//! los procesos pasan por `tapar::tapar` **antes** de recortarse a 200
//! caracteres y se sanean con la lista de `es_marca_peligrosa`; las rutas, a
//! 512 bytes; 50 cambios, 20 procesos y 20 rutas, acciones y snippets como mucho
//! (con su «y N más»). `en_rojo` si hay cambios o procesos.
//! [`detalle_registro_foto`] y [`detalle_registro_cerrado`] dan el texto de
//! `agente_libre_foto` y `agente_libre_cerrado` (8 KiB como mucho, por
//! `texto_libre_para_registro`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::peticiones::{AvisoArranque, RecuentosLibre, ResumenHostLibre};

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
    /// La foto rápida del arranque (A y B), la que se compara antes de mandar
    /// una contraseña (informe §7.6).
    pub const ARRANQUE: Grupos = Grupos(0b0011);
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

/// Lee la salida de `agentes.sh foto` o `foto_sudo` (gramática de arriba), con
/// los grupos que se pidieron: la foto y, si se pidieron, los procesos.
///
/// CONTRATO-S2-T2: hoy no lee nada (`Incompleta`): una foto que no se puede leer
/// nunca se toma por «sin cambios».
pub fn parsear_salida(
    bytes: &[u8],
    pedidos: Grupos,
) -> Result<(Foto, Option<Procesos>), ErrorFoto> {
    let _ = (bytes, pedidos);
    Err(ErrorFoto::Incompleta)
}

/// Compara dos fotos en los grupos `grupos` (ver «Comparación» arriba).
///
/// CONTRATO-S2-T2: hoy no compara nada y da todos los grupos pedidos como «sin
/// comprobar» (el lado seguro: nunca «sin cambios» sin haber mirado).
#[must_use]
pub fn comparar(antes: &Foto, despues: &Foto, grupos: Grupos) -> Comparacion {
    let _ = (antes, despues);
    Comparacion {
        grupos_sin_comprobar: grupos.grupos().collect(),
        ..Comparacion::default()
    }
}

/// El aviso del arranque de una petición de sudo (informe §7.6): lo que cambió
/// en A y B desde la base, 20 como mucho y cuántos más. Con `comparacion` en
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
    }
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

impl EstadoGuardado {
    /// El texto del fichero (ver «El fichero de estado» arriba).
    ///
    /// CONTRATO-S2-T2: hoy solo la cabecera y `FIN`.
    #[must_use]
    pub fn a_texto(&self) -> String {
        "MAGI-FOTO-LIBRE\t1\nFIN\n".to_string()
    }

    /// Lee el fichero (entrada no fiable, con los topes de la salida del host).
    ///
    /// CONTRATO-S2-T2: hoy no lee nada (`Incompleta`): un fichero que no se
    /// puede leer cuenta como «sin foto de antes válida».
    pub fn de_texto(bytes: &[u8]) -> Result<EstadoGuardado, ErrorFoto> {
        let _ = bytes;
        Err(ErrorFoto::Incompleta)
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

/// El resumen de un host al cerrar su vía libre (ver «El resumen» arriba).
///
/// CONTRATO-S2-T2: hoy solo los recuentos y una comprobación «sin comprobar»
/// (sin listas, sin cambios y sin procesos).
#[must_use]
pub fn resumen_host(datos: &DatosResumen<'_>) -> ResumenHostLibre {
    ResumenHostLibre {
        host_id: datos.host_id,
        host: datos.host.to_string(),
        recuentos: datos.recuentos,
        sudo_ventana: datos.sudo_ventana,
        rutas_escritas: Vec::new(),
        acciones: Vec::new(),
        snippets: Vec::new(),
        comprobacion: super::peticiones::Comprobacion::SinComprobar {
            motivo: "el resumen aún no está hecho".to_string(),
        },
        cambios: Vec::new(),
        cambios_mas: 0,
        procesos: Vec::new(),
        procesos_mas: 0,
        procesos_disponibles: false,
        sin_hash: false,
        sin_mirar: 0,
        grupos_sin_comprobar: Vec::new(),
        en_rojo: true,
    }
}

/// El texto de `agente_libre_foto` (el recuento, los grupos y si fue sin
/// SHA-256), 8 KiB como mucho.
///
/// CONTRATO-S2-T2: hoy solo el número de entradas.
#[must_use]
pub fn detalle_registro_foto(foto: &Foto) -> String {
    format!("{} entradas", foto.entradas.len())
}

/// El texto de `agente_libre_cerrado` de un host (recuentos, rutas y cambios
/// con su clase, procesos tapados y si se comprobó), 8 KiB como mucho.
///
/// CONTRATO-S2-T2: hoy solo el host.
#[must_use]
pub fn detalle_registro_cerrado(resumen: &ResumenHostLibre) -> String {
    format!("host {}", resumen.host_id)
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
        for grupos in [Grupos::CIERRE, Grupos::ANTES, Grupos::ARRANQUE] {
            let argumento = grupos.como_argumento().unwrap();
            assert_eq!(Grupos::de_argumento(&argumento), Some(grupos));
        }
        for malo in ["", "BA", "AA", "ABCDE", "E", "abcd", "ABCDFF", "A B", "G"] {
            assert_eq!(Grupos::de_argumento(malo), None, "{malo:?}");
        }
        assert!(Grupos::CIERRE.procesos() && !Grupos::ANTES.procesos());
        assert!(Grupos::ARRANQUE.contiene(Grupo::B) && !Grupos::ARRANQUE.contiene(Grupo::C));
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

    /// Mientras la pista de la foto no llegue, nada se lee ni se da por
    /// comparado. LEGADO-S2: la retira la pista T2 con el parseo y la
    /// comparación de verdad.
    #[test]
    fn sin_la_pista_de_la_foto_nada_se_da_por_bueno() {
        assert_eq!(
            parsear_salida(b"MAGI-FOTO\t1\t1\tno\nFIN\t0\n", Grupos::ANTES),
            Err(ErrorFoto::Incompleta)
        );
        let vacia = foto(&[], &[]);
        assert_eq!(
            comparar(&vacia, &vacia, Grupos::ARRANQUE).grupos_sin_comprobar,
            vec![Grupo::A, Grupo::B]
        );
    }
}
