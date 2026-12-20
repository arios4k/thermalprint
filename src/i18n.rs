//! Interface translations. The app is written in English; each translation maps an
//! exact English string to its Spanish, German, French, Portuguese (Brazil), or Italian text. A string with no
//! entry is shown in English, so missing translations never break the interface.
//! The language follows the operating system (`LC_ALL`, `LC_MESSAGES`, `LANGUAGE`, `LANG`,
//! and on macOS the language chosen in System Settings).
//! Messages that carry values use `trf!`, whose `{name}` placeholders a translation may
//! reorder. File names, printer names, and the text on the user's labels are never changed.
use std::{
    collections::HashMap,
    sync::{
        LazyLock,
        atomic::{AtomicU8, Ordering},
    },
};

/// The languages the interface is translated into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resolved {
    English = 0,
    Spanish = 1,
    German = 2,
    French = 3,
    /// Brazilian Portuguese, also used for other Portuguese locales.
    Portuguese = 4,
    Italian = 5,
}

static ACTIVE: AtomicU8 = AtomicU8::new(0);

/// Pick a language from a locale such as `es_MX.UTF-8` or a `LANGUAGE` list like `fr:en`.
pub fn detect(locale: &str) -> Resolved {
    let first = locale.split(':').next().unwrap_or_default();
    match first.get(..2).map(str::to_ascii_lowercase).as_deref() {
        Some("es") => Resolved::Spanish,
        Some("de") => Resolved::German,
        Some("fr") => Resolved::French,
        Some("pt") => Resolved::Portuguese,
        Some("it") => Resolved::Italian,
        _ => Resolved::English,
    }
}

/// The first usable locale variable. Snap and desktop sessions pass these through.
#[cfg(all(unix, not(target_os = "macos")))]
fn system_locale() -> String {
    locale_variable(&["LC_ALL", "LC_MESSAGES", "LANGUAGE", "LANG"]).unwrap_or_default()
}

/// An explicit `LC_ALL`, `LC_MESSAGES` or `LANGUAGE` wins, then the language chosen in
/// System Settings. Apps opened from Finder get no `LANG`, and Terminal's `LANG` is
/// often English whatever the system language is, so it comes last.
#[cfg(target_os = "macos")]
fn system_locale() -> String {
    locale_variable(&["LC_ALL", "LC_MESSAGES", "LANGUAGE"])
        .or_else(crate::macos::preferred_language)
        .or_else(|| locale_variable(&["LANG"]))
        .unwrap_or_default()
}

#[cfg(unix)]
fn locale_variable(names: &[&str]) -> Option<String> {
    names
        .iter()
        .filter_map(|name| std::env::var(name).ok())
        .find(|value| !value.is_empty() && value != "C" && value != "POSIX")
}

#[cfg(windows)]
fn system_locale() -> String {
    use windows_sys::Win32::Globalization::GetUserDefaultLocaleName;
    let mut locale = [0; 85];
    let len = unsafe { GetUserDefaultLocaleName(locale.as_mut_ptr(), locale.len() as i32) };
    String::from_utf16_lossy(&locale[..len.saturating_sub(1).max(0) as usize])
}

/// Use the system language when it is translated, and English otherwise. There is no
/// in-app language choice: the language always follows the operating system.
pub fn init() {
    ACTIVE.store(detect(&system_locale()) as u8, Ordering::Relaxed);
}

/// Used by the screenshot tool to render a specific language.
pub fn set_resolved(language: Resolved) {
    ACTIVE.store(language as u8, Ordering::Relaxed);
}

fn lookup(table: &'static [(&'static str, &'static str)]) -> HashMap<&'static str, &'static str> {
    table.iter().copied().collect()
}
static SPANISH: LazyLock<HashMap<&str, &str>> = LazyLock::new(|| lookup(ES));
static GERMAN: LazyLock<HashMap<&str, &str>> = LazyLock::new(|| lookup(DE));
static FRENCH: LazyLock<HashMap<&str, &str>> = LazyLock::new(|| lookup(FR));
static PORTUGUESE: LazyLock<HashMap<&str, &str>> = LazyLock::new(|| lookup(PT));
static ITALIAN: LazyLock<HashMap<&str, &str>> = LazyLock::new(|| lookup(IT));

pub fn translate(language: Resolved, text: &str) -> &str {
    let table = match language {
        Resolved::English => return text,
        Resolved::Spanish => &*SPANISH,
        Resolved::German => &*GERMAN,
        Resolved::French => &*FRENCH,
        Resolved::Portuguese => &*PORTUGUESE,
        Resolved::Italian => &*ITALIAN,
    };
    table.get(text).copied().unwrap_or(text)
}

/// The language the interface is using now.
pub fn active() -> Resolved {
    match ACTIVE.load(Ordering::Relaxed) {
        1 => Resolved::Spanish,
        2 => Resolved::German,
        3 => Resolved::French,
        4 => Resolved::Portuguese,
        5 => Resolved::Italian,
        _ => Resolved::English,
    }
}

/// The text in the active language, or unchanged English when there is no translation.
pub fn tr(text: &str) -> &str {
    let translated = translate(active(), text);
    #[cfg(target_os = "macos")]
    if translated.contains("Ctrl+") || translated.contains("Strg+") {
        return mac_shortcuts(translated);
    }
    translated
}

/// Shortcuts use the Command key on a Mac, so hints say Cmd where other systems say Ctrl.
/// Each changed text is made once and kept for the life of the program.
#[cfg(target_os = "macos")]
fn mac_shortcuts(text: &str) -> &'static str {
    use std::sync::Mutex;
    static CHANGED: LazyLock<Mutex<HashMap<String, &'static str>>> =
        LazyLock::new(Default::default);
    let mut changed = CHANGED.lock().unwrap_or_else(|error| error.into_inner());
    if let Some(&known) = changed.get(text) {
        return known;
    }
    let mac: &'static str = Box::leak(
        text.replace("Ctrl+", "Cmd+")
            .replace("Strg+", "Cmd+")
            .into_boxed_str(),
    );
    changed.insert(text.to_owned(), mac);
    mac
}

/// Translate a template, then put each value where its `{name}` placeholder is. Values are
/// inserted once, so braces inside a file or printer name are left alone.
pub fn fill(template: &str, values: &[(&str, &dyn std::fmt::Display)]) -> String {
    insert(tr(template), values)
}

fn insert(text: &str, values: &[(&str, &dyn std::fmt::Display)]) -> String {
    let mut result = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        result.push_str(&rest[..open]);
        rest = &rest[open..];
        let value = rest.find('}').and_then(|close| {
            let name = &rest[1..close];
            let (_, value) = values.iter().find(|(key, _)| *key == name)?;
            Some((close, value))
        });
        match value {
            Some((close, value)) => {
                result.push_str(&value.to_string());
                rest = &rest[close + 1..];
            }
            None => {
                result.push('{');
                rest = &rest[1..];
            }
        }
    }
    result.push_str(rest);
    result
}

/// `format!` for a translated message: `trf!("Saved {name}", name = file)`.
macro_rules! trf {
    ($text:literal $(, $name:ident = $value:expr)* $(,)?) => {
        $crate::i18n::fill(
            $text,
            &[$((stringify!($name), &$value as &dyn ::std::fmt::Display)),*],
        )
    };
}
pub(crate) use trf;

const ES: &[(&str, &str)] = &[
    ("Check label", "Comprobar etiqueta"),
    (
        "Compare barcodes in the original and prepared label",
        "Comparar los códigos de barras del original y de la etiqueta preparada",
    ),
    ("Checking barcodes…", "Comprobando códigos de barras…"),
    (
        "{matched} matched, {missing} missing or unreadable. Check the crop and label size.",
        "Coincidencias: {matched}. Ausentes o ilegibles: {missing}. Revisa el recorte y el tamaño de la etiqueta.",
    ),
    (
        "Matching barcode values ({count}). Scan a test print to confirm.",
        "Valores de códigos de barras coincidentes ({count}). Escanea una impresión de prueba para confirmarlo.",
    ),
    (
        "No barcode could be read in the original. The label could not be verified.",
        "No se pudo leer ningún código de barras en el original. No se pudo verificar la etiqueta.",
    ),
    ("Show code locations", "Mostrar ubicación de los códigos"),
    (
        "Label Check could not finish. Try again.",
        "No se pudo completar la comprobación. Inténtalo de nuevo.",
    ),
    ("Assist Crop", "Recorte asistido"),
    (
        "Use local text recognition to suggest a shipping label region",
        "Usar el reconocimiento de texto local para sugerir una zona de la etiqueta de envío",
    ),
    (
        "Looking for shipping label text…",
        "Buscando texto de la etiqueta de envío…",
    ),
    (
        "The blue outline on the original page shows the suggested crop.",
        "El contorno azul de la página original muestra el recorte sugerido.",
    ),
    ("Use suggested crop", "Usar recorte sugerido"),
    ("Dismiss suggestion", "Descartar sugerencia"),
    (
        "No clear shipping label found. Choose a region or adjust the crop manually.",
        "No se encontró una etiqueta de envío clara. Selecciona una zona o ajusta el recorte manualmente.",
    ),
    (
        "Install Tesseract with English language data and make it available on PATH to use Assist Crop.",
        "Instala Tesseract con los datos de idioma inglés y añádelo a PATH para usar el recorte asistido.",
    ),
    (
        "Tesseract could not read the page. Check that its English language data is installed.",
        "Tesseract no pudo leer la página. Comprueba que estén instalados los datos de idioma inglés.",
    ),
    (
        "Could not read the OCR result.",
        "No se pudo leer el resultado del reconocimiento de texto.",
    ),
    ("No matches", "Sin coincidencias"),
    ("Open ThermalPrint", "Abrir ThermalPrint"),
    ("Check barcodes", "Comprobar códigos"),
    ("Background printing", "Impresión en segundo plano"),
    (
        "Keep running when the window is closed",
        "Seguir ejecutándose al cerrar la ventana",
    ),
    (
        "The tray menu opens ThermalPrint, pauses automatic printing, or quits. Your computer must be awake.",
        "El menú de la bandeja permite abrir ThermalPrint, pausar la impresión automática o salir. El equipo debe estar activo.",
    ),
    ("Start at login", "Iniciar al iniciar sesión"),
    (
        "Automatic printing checks file contents to prevent repeat prints, even after a file is renamed.",
        "La impresión automática comprueba el contenido para evitar duplicados, incluso si se cambia el nombre del archivo.",
    ),
    (
        "Clear duplicate protection…",
        "Borrar protección contra duplicados…",
    ),
    (
        "Clear duplicate protection?",
        "¿Borrar protección contra duplicados?",
    ),
    (
        "Previously printed files can print automatically again if they arrive in the watch folder.",
        "Los archivos ya impresos podrán volver a imprimirse automáticamente si llegan a la carpeta supervisada.",
    ),
    (
        "Clear duplicate protection",
        "Borrar protección contra duplicados",
    ),
    (
        "Printer setup assistant",
        "Asistente de configuración de impresora",
    ),
    (
        "Set up printer and label stock",
        "Configurar impresora y etiquetas",
    ),
    ("Next", "Siguiente"),
    ("Print one test label", "Imprimir una etiqueta de prueba"),
    ("Close assistant", "Cerrar asistente"),
    ("Saved label stock", "Etiquetas guardadas"),
    ("Stock profile name", "Nombre del perfil de etiquetas"),
    ("Save stock profile", "Guardar perfil de etiquetas"),
    ("Reprint…", "Reimprimir…"),
    (
        "Review and reprint with the recorded settings",
        "Revisar y reimprimir con los ajustes guardados",
    ),
    ("Reprint label?", "¿Reimprimir etiqueta?"),
    (
        "This sends another print job using the recorded settings.",
        "Esto envía otro trabajo con los ajustes guardados.",
    ),
    ("Reprint", "Reimprimir"),
    ("Cable flag", "Bandera para cable"),
    (
        "Matching cable IDs on both sides of a fold",
        "Identificadores iguales a ambos lados del pliegue",
    ),
    ("Price and barcode", "Precio y código de barras"),
    (
        "Product, price, and scannable stock code",
        "Producto, precio y código de inventario",
    ),
    ("Shelf barcode", "Código de estante"),
    (
        "Shelf location with a stock barcode",
        "Ubicación de estante con código de inventario",
    ),
    ("Small product QR", "QR de producto pequeño"),
    (
        "Compact product details and QR code",
        "Datos compactos del producto y código QR",
    ),
    ("Printing", "Imprimiendo"),
    (
        "Print labels automatically?",
        "¿Imprimir etiquetas automáticamente?",
    ),
    (
        "Every label that lands in the watch folder will print by itself, without you pressing Print. A folder used only for labels is safest.",
        "Cada etiqueta que llegue a la carpeta vigilada se imprimirá sola, sin que pulses Imprimir. Lo más seguro es una carpeta usada solo para etiquetas.",
    ),
    (
        "This looks like your Downloads folder: an invoice or any other PDF saved there could print too. A separate folder just for labels is safer.",
        "Parece tu carpeta de Descargas: una factura o cualquier otro PDF guardado allí también podría imprimirse. Es más seguro usar una carpeta aparte solo para etiquetas.",
    ),
    (
        "Only single-page labels whose crop needs no review print. Each one waits 5 seconds with a Cancel button, and Pause stops everything.",
        "Solo se imprimen las etiquetas de una página cuyo recorte no necesita revisión. Cada una espera 5 segundos con un botón Cancelar, y Pausar lo detiene todo.",
    ),
    ("Turn on", "Activar"),
    ("auto-print paused", "impresión automática en pausa"),
    ("auto-print on", "impresión automática activada"),
    ("Resume auto-print", "Reanudar impresión automática"),
    ("Pause auto-print", "Pausar impresión automática"),
    (
        "Stop or restart printing labels by themselves. Waiting labels stay in the queue.",
        "Detiene o reanuda la impresión automática de etiquetas. Las etiquetas en espera permanecen en la cola.",
    ),
    (
        "Print labels automatically",
        "Imprimir etiquetas automáticamente",
    ),
    (
        "Print labels that land in this folder by themselves. Only single-page labels whose crop needs no review print; the rest wait in the queue. Off until you turn it on.",
        "Imprime solas las etiquetas que llegan a esta carpeta. Solo se imprimen las de una página cuyo recorte no necesita revisión; las demás esperan en la cola. Desactivado hasta que lo actives.",
    ),
    ("Only files named", "Solo archivos llamados"),
    (
        "Leave empty to print every label. Use * for any letters and ? for one letter; separate several names with commas.",
        "Déjalo vacío para imprimir todas las etiquetas. Usa * para cualquier grupo de letras y ? para una letra; separa varios nombres con comas.",
    ),
    (
        "File names that print automatically",
        "Nombres de archivo que se imprimen automáticamente",
    ),
    ("Most per minute", "Máximo por minuto"),
    (
        "A burst of files cannot print more labels than this in one minute; the rest wait.",
        "Una ráfaga de archivos no puede imprimir más etiquetas que esto en un minuto; el resto espera.",
    ),
    (
        "Most labels printed automatically per minute",
        "Máximo de etiquetas impresas automáticamente por minuto",
    ),
    ("Safe margin", "Margen de seguridad"),
    (
        "Keep content this far from the label's edge. It is shaded on the canvas and objects inside it are flagged, even when the printer's driver reports no unprintable border. It is remembered for each printer.",
        "Mantén el contenido a esta distancia del borde de la etiqueta. Se sombrea en el lienzo y se señalan los objetos dentro de él, aunque el controlador de la impresora no indique ningún borde no imprimible. Se recuerda para cada impresora.",
    ),
    (
        "Safe margin in millimeters",
        "Margen de seguridad en milímetros",
    ),
    (
        "These objects reach into the unprintable border or your safe margin and may be cut off:",
        "Estos objetos llegan al borde no imprimible o a tu margen de seguridad y pueden recortarse:",
    ),
    (
        "Choose a printer in Print Center to see its unprintable border, or set a safe margin in the View menu.",
        "Elige una impresora en el Centro de impresión para ver su borde no imprimible, o define un margen de seguridad en el menú Ver.",
    ),
    (
        "Select printer media in Print Center to see its unprintable border, or set a safe margin in the View menu.",
        "Selecciona el tamaño de papel en el Centro de impresión para ver su borde no imprimible, o define un margen de seguridad en el menú Ver.",
    ),
    (
        "Choose media that matches this label's size to see the printer's unprintable border, or set a safe margin in the View menu.",
        "Elige un papel que coincida con el tamaño de esta etiqueta para ver el borde no imprimible de la impresora, o define un margen de seguridad en el menú Ver.",
    ),
    (
        "The printer's driver reports no unprintable border for this media. Set a safe margin in the View menu to keep content away from the edge.",
        "El controlador de la impresora no indica ningún borde no imprimible para este papel. Define un margen de seguridad en el menú Ver para mantener el contenido lejos del borde.",
    ),
    (
        "Keeps designs this far from the label's edge. Use it when your printer cuts off the edges but its driver reports no unprintable border. It is remembered for each printer.",
        "Mantiene los diseños a esta distancia del borde de la etiqueta. Úsalo cuando tu impresora recorta los bordes pero su controlador no indica ningún borde no imprimible. Se recuerda para cada impresora.",
    ),
    ("Logo in the center", "Logotipo en el centro"),
    (
        "A logo hides part of the code. ThermalPrint keeps it small enough, and uses the highest error correction, so phones can still scan it.",
        "Un logotipo oculta parte del código. ThermalPrint lo mantiene lo bastante pequeño y usa la máxima corrección de errores, para que los teléfonos puedan escanearlo.",
    ),
    ("Add logo…", "Añadir logotipo…"),
    ("Change logo…", "Cambiar logotipo…"),
    ("Remove logo", "Quitar logotipo"),
    ("Choose a saved logo", "Elegir un logotipo guardado"),
    ("Logo size", "Tamaño del logotipo"),
    (
        "The share of the code's width that is cleared for the logo",
        "La parte del ancho del código que se despeja para el logotipo",
    ),
    (
        "Largest size that scans reliably:",
        "Tamaño máximo que se escanea con fiabilidad:",
    ),
    (
        "Error correction is set to High while a logo is used.",
        "La corrección de errores se fija en Alta mientras se usa un logotipo.",
    ),
    (
        "The code is small for a logo. Make it at least this wide:",
        "El código es pequeño para un logotipo. Hazlo al menos así de ancho:",
    ),
    ("No printer selected", "Ninguna impresora seleccionada"),
    (
        "No recent documents yet. Labels you open will appear here.",
        "Aún no hay documentos recientes. Las etiquetas que abras aparecerán aquí.",
    ),
    ("Reviewed", "Revisada"),
    (
        "Print this label (Ctrl+P)",
        "Imprimir esta etiqueta (Ctrl+P)",
    ),
    ("Add a label first", "Añade primero una etiqueta"),
    (
        "The preview is still being prepared",
        "La vista previa aún se está preparando",
    ),
    (
        "The label would be clipped. Adjust the layout",
        "La etiqueta quedaría recortada. Ajusta el diseño",
    ),
    (
        "Tick Reviewed once you have checked the crop",
        "Marca Revisada cuando hayas comprobado el recorte",
    ),
    (
        "Wait for the current operation to finish",
        "Espera a que termine la operación actual",
    ),
    ("Undo", "Deshacer"),
    ("Dismiss", "Descartar"),
    ("Watching", "Vigilando"),
    ("Hide this", "Ocultar esto"),
    ("Turn watching back on", "Reactivar la vigilancia"),
    ("Recent messages", "Mensajes recientes"),
    ("Show recent messages", "Mostrar mensajes recientes"),
    ("Add from Processed…", "Añadir desde Processed…"),
    (
        "Keep going if a label fails",
        "Continuar si una etiqueta falla",
    ),
    ("Open Import & Convert", "Abrir Importar y convertir"),
    ("Messages", "Mensajes"),
    ("Will print", "Se imprimirá"),
    (
        "Labels added from now on count as reviewed, so Print all does not wait for you to check each crop. Turn this on only for labels whose layout you trust.",
        "Las etiquetas añadidas a partir de ahora cuentan como revisadas, así que Imprimir todo no espera a que compruebes cada recorte. Actívalo solo para etiquetas cuyo diseño conoces.",
    ),
    (
        "Choose labels from the Processed folder to print them again",
        "Elige etiquetas de la carpeta Processed para imprimirlas de nuevo",
    ),
    (
        "Print all skips a label that fails and continues with the rest. Failed labels stay in the queue.",
        "Imprimir todo omite una etiqueta que falla y continúa con el resto. Las etiquetas fallidas permanecen en la cola.",
    ),
    ("Nothing yet", "Aún nada"),
    ("Current printer", "Impresora actual"),
    (
        "Printer for watched labels",
        "Impresora para etiquetas vigiladas",
    ),
    (
        "Skip review for automatic crops",
        "Omitir la revisión de recortes automáticos",
    ),
    ("Get ready to print", "Prepárate para imprimir"),
    (
        "Choose your label printer in Import & Convert",
        "Elige tu impresora de etiquetas en Importar y convertir",
    ),
    (
        "Add your label printer in your system settings, then reopen the app",
        "Añade tu impresora de etiquetas en los ajustes del sistema y vuelve a abrir la aplicación",
    ),
    (
        "Choose the label size your printer has loaded",
        "Elige el tamaño de etiqueta que tiene cargado tu impresora",
    ),
    (
        "Optional: watch a folder such as Downloads so new labels appear by themselves",
        "Opcional: vigila una carpeta como Descargas para que las etiquetas nuevas aparezcan solas",
    ),
    ("Restore your last queue?", "¿Restaurar la última cola?"),
    (
        "Move printed labels to a Processed folder",
        "Mover las etiquetas impresas a una carpeta Processed",
    ),
    (
        "After printing, labels from the watch folder are removed from the queue and moved into a Processed folder inside it. Labels added from elsewhere are not moved.",
        "Tras imprimir, las etiquetas de la carpeta vigilada se quitan de la cola y se mueven a una carpeta Processed dentro de ella. Las etiquetas añadidas desde otro lugar no se mueven.",
    ),
    (
        "Name processed labels by date and recipient",
        "Nombrar las etiquetas procesadas por fecha y destinatario",
    ),
    (
        "Moved labels are renamed to the print date and the ship-to name, such as 2026-12-14_Jane_Doe.pdf. Spaces in the name become underscores. A label whose name cannot be read keeps its own file name.",
        "Las etiquetas movidas se renombran con la fecha de impresión y el nombre del destinatario, por ejemplo 2026-12-14_Jane_Doe.pdf. Los espacios del nombre pasan a ser guiones bajos. Una etiqueta cuyo nombre no se puede leer conserva su nombre de archivo.",
    ),
    ("About ThermalPrint", "Acerca de ThermalPrint"),
    ("Add labels…", "Añadir etiquetas…"),
    (
        "Advanced driver resolution",
        "Resolución avanzada del controlador",
    ),
    ("Copies", "Copias"),
    ("Height", "Alto"),
    ("Width", "Ancho"),
    ("W", "An"),
    ("H", "Al"),
    (
        "Import PDF or image labels (Ctrl+O)",
        "Importar etiquetas PDF o de imagen (Ctrl+O)",
    ),
    ("Printing service: CUPS", "Servicio de impresión: CUPS"),
    (
        "Refresh available CUPS printers",
        "Actualizar las impresoras CUPS disponibles",
    ),
    ("Rendering DPI", "DPI de renderizado"),
    ("Save", "Guardar"),
    ("Serial variable", "Variable de serie"),
    (
        "Swap label width and height",
        "Intercambiar ancho y alto de la etiqueta",
    ),
    ("Swap portrait / landscape", "Cambiar vertical / horizontal"),
    ("Templates", "Plantillas"),
    ("Zoom in", "Acercar"),
    ("Zoom out", "Alejar"),
    (
        "A successful submission means CUPS accepted the job; check physical output and barcode readability.",
        "Enviar correctamente significa que CUPS aceptó el trabajo; comprueba la impresión física y que el código de barras se lea bien.",
    ),
    ("Actual size", "Tamaño real"),
    (
        "Add new PDF and image labels automatically when they appear in a folder, such as Downloads. Files already there when you turn this on are ignored; labels saved while ThermalPrint is closed are added when it opens.",
        "Añade automáticamente las nuevas etiquetas PDF e imagen cuando aparecen en una carpeta, como Descargas. Los archivos que ya estaban al activarlo se ignoran; las etiquetas guardadas con ThermalPrint cerrado se añaden al abrirlo.",
    ),
    ("Alignment", "Alineación"),
    ("Back", "Atrás"),
    ("Backward", "Hacia atrás"),
    (
        "Barcode or QR code content",
        "Contenido del código de barras o QR",
    ),
    (
        "Black-and-white threshold (advanced)",
        "Umbral de blanco y negro (avanzado)",
    ),
    ("Bold", "Negrita"),
    ("Cancel", "Cancelar"),
    ("Center", "Centro"),
    (
        "Check CUPS job status",
        "Comprobar el estado de los trabajos CUPS",
    ),
    (
        "Check jobs submitted to the selected CUPS printer",
        "Comprueba los trabajos enviados a la impresora CUPS seleccionada",
    ),
    (
        "Check jobs submitted to the selected printer",
        "Comprueba los trabajos enviados a la impresora seleccionada",
    ),
    (
        "Check the original crop, then confirm it in the left panel.",
        "Revisa el recorte original y confírmalo en el panel izquierdo.",
    ),
    (
        "Choose a printer in Print Center first.",
        "Elige primero una impresora en el Centro de impresión.",
    ),
    (
        "Choose a printer in Print Center to print this design. Export is available without a printer.",
        "Elige una impresora en el Centro de impresión para imprimir este diseño. Puedes exportar sin impresora.",
    ),
    ("Choose folder…", "Elegir carpeta…"),
    ("Clear", "Quitar"),
    ("Clear history", "Borrar historial"),
    ("Close", "Cerrar"),
    (
        "Copy version information",
        "Copiar información de la versión",
    ),
    ("Credits and license", "Créditos y licencia"),
    ("Custom scale", "Escala personalizada"),
    (
        "Default processing preserves tones. Thresholding can damage fine barcode detail.",
        "El procesado predeterminado conserva los tonos. El umbral puede dañar los detalles finos del código de barras.",
    ),
    ("Delete", "Eliminar"),
    (
        "Delete all selected objects",
        "Eliminar todos los objetos seleccionados",
    ),
    ("Delete selected", "Eliminar selección"),
    (
        "Delete selected objects",
        "Eliminar los objetos seleccionados",
    ),
    (
        "Design a custom label or prepare a downloaded shipping label.",
        "Diseña una etiqueta propia o prepara una etiqueta de envío descargada.",
    ),
    (
        "Design and prepare thermal labels for Linux.",
        "Diseña y prepara etiquetas térmicas para Linux.",
    ),
    (
        "Design and prepare thermal labels for macOS.",
        "Diseña y prepara etiquetas térmicas para macOS.",
    ),
    ("Discard", "Descartar"),
    (
        "Drag to draw. Drag inside to move; drag a corner to resize. Crop coordinates refer to the original page.",
        "Arrastra para dibujar. Arrastra dentro para mover; arrastra una esquina para cambiar el tamaño. Las coordenadas del recorte se refieren a la página original.",
    ),
    (
        "Drag to move · square to resize · circle to rotate · Shift: 15°",
        "Arrastra para mover · cuadrado para redimensionar · círculo para girar · Mayús: 15°",
    ),
    (
        "Drag to rotate freely. Hold Shift to snap to 15°.",
        "Arrastra para girar libremente. Mantén Mayús para ajustar a 15°.",
    ),
    (
        "Driver default resolution",
        "Resolución predeterminada del controlador",
    ),
    (
        "Drop PDFs or images to build a print queue",
        "Suelta PDF o imágenes para crear una cola de impresión",
    ),
    (
        "Drop a downloaded label anywhere.",
        "Suelta una etiqueta descargada en cualquier lugar.",
    ),
    ("Duplicate", "Duplicar"),
    (
        "Duplicate selected objects (Ctrl+D)",
        "Duplicar los objetos seleccionados (Ctrl+D)",
    ),
    (
        "Embedded image. Resize with W/H or the canvas handle.",
        "Imagen incrustada. Cambia el tamaño con An/Al o con el tirador del lienzo.",
    ),
    (
        "Enter your real product code or reference",
        "Introduce tu código de producto o referencia real",
    ),
    (
        "Every row is checked first; nothing prints if a row has a problem.",
        "Primero se revisan todas las filas; no se imprime nada si alguna tiene un problema.",
    ),
    ("Explore ThermalPrint", "Explorar ThermalPrint"),
    ("Export", "Exportar"),
    (
        "Export the prepared label as PDF",
        "Exporta la etiqueta preparada como PDF",
    ),
    (
        "Export the prepared label as PNG",
        "Exporta la etiqueta preparada como PNG",
    ),
    ("File", "Archivo"),
    ("Filled", "Relleno"),
    (
        "Fit label to canvas and reset panning",
        "Ajustar la etiqueta al lienzo y restablecer el desplazamiento",
    ),
    (
        "Fit label to the preview area",
        "Ajustar la etiqueta al área de vista previa",
    ),
    ("Fit within paper", "Ajustar al papel"),
    ("Focus canvas", "Enfocar el lienzo"),
    ("Font size in points", "Tamaño de fuente en puntos"),
    ("Forward", "Hacia delante"),
    (
        "From any marketplace or carrier. No account needed.",
        "De cualquier tienda en línea o transportista. No se necesita cuenta.",
    ),
    (
        "Hide navigation and properties to expand the canvas",
        "Oculta la navegación y las propiedades para ampliar el lienzo",
    ),
    ("Horizontal", "Horizontal"),
    (
        "Horizontal print offset in millimeters",
        "Desplazamiento horizontal de impresión en milímetros",
    ),
    (
        "I checked the crop and barcode edges",
        "He revisado el recorte y los bordes del código de barras",
    ),
    (
        "If the loaded paper matches the printer media, match the output below. Otherwise select media that matches the label size you want.",
        "Si el papel cargado coincide con el papel de la impresora, ajusta la salida de abajo. Si no, elige un papel que coincida con el tamaño de etiqueta que quieres.",
    ),
    (
        "If the loaded paper matches the printer media, use the button below. To keep the current label size, choose matching media in Print Center instead.",
        "Si el papel cargado coincide con el papel de la impresora, usa el botón de abajo. Para mantener el tamaño actual de la etiqueta, elige en su lugar un papel equivalente en el Centro de impresión.",
    ),
    ("Job status", "Estado del trabajo"),
    ("Label", "Etiqueta"),
    (
        "Label height in millimeters",
        "Alto de la etiqueta en milímetros",
    ),
    ("Label name", "Nombre de la etiqueta"),
    (
        "Label setup (no selection)",
        "Configuración de la etiqueta (sin selección)",
    ),
    ("Label stock", "Papel de etiquetas"),
    (
        "Label width in millimeters",
        "Ancho de la etiqueta en milímetros",
    ),
    ("Labels, ready to go.", "Etiquetas listas para usar."),
    ("Left", "Izquierda"),
    ("MIT License", "Licencia MIT"),
    ("Main menu", "Menú principal"),
    (
        "Match label to printer media",
        "Ajustar la etiqueta al papel de la impresora",
    ),
    (
        "Match output to printer media",
        "Ajustar la salida al papel de la impresora",
    ),
    ("More from the author", "Más del autor"),
    (
        "Move label earlier in the print queue",
        "Mover la etiqueta antes en la cola de impresión",
    ),
    (
        "Move label later in the print queue",
        "Mover la etiqueta después en la cola de impresión",
    ),
    (
        "Move object one layer backward",
        "Mover el objeto una capa hacia atrás",
    ),
    (
        "Move object one layer forward",
        "Mover el objeto una capa hacia delante",
    ),
    ("New label", "Nueva etiqueta"),
    ("No folder chosen", "Ninguna carpeta elegida"),
    (
        "No printer selected. Export is available without a printer.",
        "No hay impresora seleccionada. Puedes exportar sin impresora.",
    ),
    ("Object", "Objeto"),
    (
        "Object height in millimeters",
        "Alto del objeto en milímetros",
    ),
    (
        "Object horizontal position in millimeters",
        "Posición horizontal del objeto en milímetros",
    ),
    ("Object text", "Texto del objeto"),
    (
        "Object vertical position in millimeters",
        "Posición vertical del objeto en milímetros",
    ),
    (
        "Object width in millimeters",
        "Ancho del objeto en milímetros",
    ),
    ("Open", "Abrir"),
    (
        "Open a saved label design",
        "Abre un diseño de etiqueta guardado",
    ),
    ("Open import queue", "Abrir la cola de importación"),
    (
        "Open imported labels for review",
        "Abre las etiquetas importadas para revisarlas",
    ),
    (
        "Open this label for review",
        "Abre esta etiqueta para revisarla",
    ),
    ("Original / crop", "Original / recorte"),
    (
        "Output label proportions",
        "Proporciones de la etiqueta de salida",
    ),
    ("Output label size", "Tamaño de la etiqueta de salida"),
    ("Output settings", "Ajustes de salida"),
    ("Page", "Página"),
    ("Prepare your label", "Prepara tu etiqueta"),
    ("Preview row", "Previsualizar fila"),
    ("Preview row number", "Número de fila de la vista previa"),
    (
        "Preview the final label as it will print",
        "Previsualiza la etiqueta final tal como se imprimirá",
    ),
    ("Print", "Imprimir"),
    ("Print Center", "Centro de impresión"),
    ("Print alignment test", "Imprimir prueba de alineación"),
    ("Print label   Ctrl+P", "Imprimir etiqueta   Ctrl+P"),
    (
        "Print label using the selected printer",
        "Imprime la etiqueta con la impresora seleccionada",
    ),
    (
        "Print one label per row of a spreadsheet, filling ${column} placeholders",
        "Imprime una etiqueta por fila de una hoja de cálculo, rellenando los marcadores ${column}",
    ),
    ("Print using raw ZPL", "Imprimir con ZPL sin procesar"),
    ("Printer & media", "Impresora y papel"),
    ("Printer queue", "Cola de la impresora"),
    ("Printer resolution", "Resolución de la impresora"),
    ("Printer status", "Estado de la impresora"),
    ("Printing terms", "Términos de impresión"),
    (
        "Prints a ruler label with a 1 mm border so you can measure the offset",
        "Imprime una etiqueta con regla y un borde de 1 mm para medir el desplazamiento",
    ),
    ("Properties", "Propiedades"),
    ("Properties panel", "Panel de propiedades"),
    (
        "Put ${column} placeholders in text, barcode, and QR content. Each row of your spreadsheet becomes one label.",
        "Pon marcadores ${column} en el texto, el código de barras y el contenido QR. Cada fila de tu hoja de cálculo se convierte en una etiqueta.",
    ),
    ("QR code content", "Contenido del código QR"),
    ("QR content", "Contenido QR"),
    ("Queue & diagnostics", "Cola y diagnóstico"),
    ("Quit", "Salir"),
    (
        "Raw ZPL: verify printer compatibility and loaded label size.",
        "ZPL sin procesar: verifica la compatibilidad de la impresora y el tamaño de etiqueta cargado.",
    ),
    ("Recent documents", "Documentos recientes"),
    ("Recent prints", "Impresiones recientes"),
    ("Redo (Ctrl+Y)", "Rehacer (Ctrl+Y)"),
    ("Refresh printers", "Actualizar impresoras"),
    (
        "Remove this label from the import queue",
        "Quita esta etiqueta de la cola de importación",
    ),
    (
        "Requires a ZPL-compatible printer and raw CUPS queue.",
        "Requiere una impresora compatible con ZPL y una cola CUPS sin procesar.",
    ),
    ("Reset offset", "Restablecer desplazamiento"),
    (
        "Reset the crop to use the entire original page",
        "Restablece el recorte para usar toda la página original",
    ),
    ("Reset to entire page", "Restablecer a la página completa"),
    ("Right", "Derecha"),
    ("Rotate", "Girar"),
    ("Rotation", "Rotación"),
    ("Save as…", "Guardar como…"),
    ("Save changes?", "¿Guardar los cambios?"),
    ("Save design (Ctrl+S)", "Guardar diseño (Ctrl+S)"),
    (
        "Save your changes to keep them, or discard them to continue.",
        "Guarda los cambios para conservarlos o descártalos para continuar.",
    ),
    (
        "Select an object on the canvas.",
        "Selecciona un objeto en el lienzo.",
    ),
    ("Select label object", "Seleccionar objeto de la etiqueta"),
    (
        "Select printer media in Print Center before printing.",
        "Elige el papel de la impresora en el Centro de impresión antes de imprimir.",
    ),
    (
        "Set the canvas dimensions to the selected printer stock. Object sizes and positions are preserved; Ctrl+Z undoes this change.",
        "Ajusta las dimensiones del lienzo al papel de impresora seleccionado. Se conservan los tamaños y posiciones de los objetos; Ctrl+Z deshace el cambio.",
    ),
    (
        "Set up your printer and check your next print run.",
        "Configura tu impresora y revisa tu próxima tanda de impresión.",
    ),
    (
        "Settings above are remembered for each printer. Use the offset if labels print slightly off-center.",
        "Los ajustes de arriba se recuerdan para cada impresora. Usa el desplazamiento si las etiquetas salen ligeramente descentradas.",
    ),
    (
        "Shape stroke width in millimeters",
        "Grosor del trazo de la forma en milímetros",
    ),
    (
        "Shift-click to select multiple objects. Use Ctrl+C/V, Ctrl+D, Delete, Ctrl+Z/Y.",
        "Mayús+clic para seleccionar varios objetos. Usa Ctrl+C/V, Ctrl+D, Supr, Ctrl+Z/Y.",
    ),
    ("Show grid", "Mostrar cuadrícula"),
    ("Show value below bars", "Mostrar el valor bajo las barras"),
    ("Snap to grid", "Ajustar a la cuadrícula"),
    (
        "Text · ${date} and ${serial} are dynamic",
        "Texto · ${date} y ${serial} son dinámicos",
    ),
    ("Thermal label", "Etiqueta térmica"),
    (
        "These dimensions control the output and stock preview. Match them to the printer media size above.",
        "Estas dimensiones controlan la salida y la vista previa del papel. Haz que coincidan con el tamaño de papel de la impresora de arriba.",
    ),
    (
        "This row cannot be previewed. Printing will report the problem.",
        "Esta fila no se puede previsualizar. Al imprimir se informará del problema.",
    ),
    ("Undo (Ctrl+Z)", "Deshacer (Ctrl+Z)"),
    (
        "Update the output width and height to match the selected printer stock",
        "Actualiza el ancho y alto de salida para que coincidan con el papel de impresora seleccionado",
    ),
    ("Vertical", "Vertical"),
    (
        "Vertical print offset in millimeters",
        "Desplazamiento vertical de impresión en milímetros",
    ),
    ("View", "Ver"),
    (
        "View the next label (Alt+Right)",
        "Ver la etiqueta siguiente (Alt+Right)",
    ),
    (
        "View the original document and adjust the crop",
        "Ver el documento original y ajustar el recorte",
    ),
    (
        "View the previous label (Alt+Left)",
        "Ver la etiqueta anterior (Alt+Left)",
    ),
    ("WORKSPACE", "ESPACIO DE TRABAJO"),
    ("Watch a folder", "Vigilar una carpeta"),
    ("Watch for new labels", "Vigilar etiquetas nuevas"),
    (
        "Your label has unsaved changes.",
        "Tu etiqueta tiene cambios sin guardar.",
    ),
    ("Your label workspace", "Tu espacio de etiquetas"),
    ("Home", "Inicio"),
    ("Label Designer", "Diseñador de etiquetas"),
    ("Import & Convert", "Importar y convertir"),
    (
        "Open your workspace and label templates",
        "Abre tu espacio de trabajo y las plantillas de etiquetas",
    ),
    (
        "Create and edit a custom label",
        "Crea y edita una etiqueta personalizada",
    ),
    (
        "Import, crop, and prepare existing labels",
        "Importa, recorta y prepara etiquetas existentes",
    ),
    (
        "Configure printer, stock, and queue settings",
        "Configura la impresora, el papel y la cola",
    ),
    ("Create a label", "Crear una etiqueta"),
    ("Build something of your own", "Construye algo propio"),
    (
        "Add text, shapes, barcodes and QR codes to a precisely sized canvas.",
        "Añade texto, formas, códigos de barras y códigos QR a un lienzo de tamaño exacto.",
    ),
    ("Create new label", "Crear etiqueta nueva"),
    ("Import & convert", "Importar y convertir"),
    (
        "Get existing labels ready to print",
        "Prepara etiquetas existentes para imprimir",
    ),
    (
        "Open PDFs or images, remove instructions, review crops, then print in order.",
        "Abre PDF o imágenes, quita las instrucciones, revisa los recortes e imprime en orden.",
    ),
    ("Open existing labels", "Abrir etiquetas existentes"),
    ("Project & source code", "Proyecto y código fuente"),
    (
        "Documentation, releases, and source",
        "Documentación, versiones y código",
    ),
    ("Report an issue", "Informar de un problema"),
    (
        "Share a bug or suggest an improvement",
        "Comparte un error o sugiere una mejora",
    ),
    ("Created by", "Creado por"),
    (
        "Free to use, modify, and share",
        "Libre para usar, modificar y compartir",
    ),
    ("Thermal labels", "Etiquetas térmicas"),
    ("Linux app", "App para Linux"),
    ("macOS app", "App para macOS"),
    ("Check for updates", "Buscar actualizaciones"),
    (
        "Once a day, look on GitHub for a newer version of ThermalPrint",
        "Una vez al día, busca en GitHub una versión más reciente de ThermalPrint",
    ),
    (
        "Version {version} is available",
        "La versión {version} está disponible",
    ),
    (
        "Open the download page for the new version",
        "Abrir la página de descarga de la nueva versión",
    ),
    ("Open source", "Código abierto"),
    ("Version copied", "Versión copiada"),
    (
        "Power tools for your desktop",
        "Herramientas potentes para tu escritorio",
    ),
    ("Battery health for GNOME", "Salud de la batería para GNOME"),
    ("Version", "Versión"),
    ("Preparing", "Preparando"),
    (
        "Wait for the current operation to finish.",
        "Espera a que termine la operación actual.",
    ),
    ("Add a label", "Añade una etiqueta"),
    (
        "Import a PDF or image to start preparing a print.",
        "Importa un PDF o una imagen para empezar a preparar una impresión.",
    ),
    ("Adjust the layout", "Ajusta la disposición"),
    (
        "The label would be clipped. Use Fit within paper or change the output dimensions.",
        "La etiqueta se recortaría. Usa «Ajustar al papel» o cambia las dimensiones de salida.",
    ),
    ("Review the crop", "Revisa el recorte"),
    (
        "Check the original crop and barcode edges, then confirm the review in Extract.",
        "Revisa el recorte original y los bordes del código de barras, y confirma la revisión en Extraer.",
    ),
    ("Preparing preview", "Preparando la vista previa"),
    (
        "The label preview is being generated.",
        "Se está generando la vista previa de la etiqueta.",
    ),
    ("Choose a printer", "Elige una impresora"),
    (
        "Select an available printer before printing. You can still export a prepared label.",
        "Selecciona una impresora disponible antes de imprimir. Aún puedes exportar una etiqueta preparada.",
    ),
    ("Choose printer media", "Elige el papel de la impresora"),
    (
        "Select a supported media size that matches the loaded labels.",
        "Selecciona un tamaño de papel compatible que coincida con las etiquetas cargadas.",
    ),
    (
        "Label size differs from printer media",
        "El tamaño de la etiqueta difiere del papel de la impresora",
    ),
    ("Ready to submit", "Listo para enviar"),
    ("Printer configured", "Impresora configurada"),
    ("Verify the loaded stock", "Verifica el papel cargado"),
    (
        "The driver does not report dimensions for this media. Check that the loaded labels match the output size.",
        "El controlador no informa de las dimensiones de este papel. Comprueba que las etiquetas cargadas coincidan con el tamaño de salida.",
    ),
    (
        "Crop reviewed and output prepared. Check the loaded stock before printing.",
        "Recorte revisado y salida preparada. Comprueba el papel cargado antes de imprimir.",
    ),
    (
        "Media matches the output dimensions. Import or design a label to print.",
        "El papel coincide con las dimensiones de salida. Importa o diseña una etiqueta para imprimir.",
    ),
    ("Blank custom", "En blanco"),
    ("Shipping 4 × 6", "Envío 4 × 6"),
    ("Return address", "Remitente"),
    ("Product barcode", "Código de producto"),
    ("Inventory", "Inventario"),
    ("QR code", "Código QR"),
    ("Asset tracking", "Seguimiento de activos"),
    ("Shelf", "Estantería"),
    ("Price tag", "Etiqueta de precio"),
    ("Name label", "Etiqueta de nombre"),
    ("Fragile", "Frágil"),
    ("Help", "Ayuda"),
    ("Help & Manual", "Ayuda y manual"),
    ("Tray icon restored", "Icono de la bandeja restaurado"),
    (
        "Open the user manual in your browser (F1)",
        "Abre el manual de usuario en tu navegador (F1)",
    ),
    ("Save as template…", "Guardar como plantilla…"),
    (
        "Keep this design in your Templates menu, named after the label",
        "Conserva este diseño en tu menú de plantillas, con el nombre de la etiqueta",
    ),
    ("Smart guides", "Guías inteligentes"),
    (
        "Snap to other objects' edges and centers while dragging",
        "Se ajusta a los bordes y centros de otros objetos al arrastrar",
    ),
    ("Show printable area", "Mostrar área imprimible"),
    (
        "Shade the border your printer cannot print on",
        "Sombrea el borde donde tu impresora no puede imprimir",
    ),
    (
        "These objects reach into the printer's unprintable border and may be cut off:",
        "Estos objetos llegan al borde no imprimible de la impresora y pueden cortarse:",
    ),
    ("Your templates", "Tus plantillas"),
    ("Remove this template", "Quitar esta plantilla"),
    ("Grid size", "Tamaño de cuadrícula"),
    (
        "Grid size in millimeters",
        "Tamaño de la cuadrícula en milímetros",
    ),
    ("Align", "Alinear"),
    ("Distribute evenly", "Distribuir uniformemente"),
    ("Center on label", "Centrar en la etiqueta"),
    ("Lock all", "Bloquear todo"),
    ("Unlock all", "Desbloquear todo"),
    ("Rotate 90°", "Girar 90°"),
    (
        "Turn the object a quarter turn clockwise",
        "Gira el objeto un cuarto de vuelta a la derecha",
    ),
    ("Flip horizontally", "Voltear horizontalmente"),
    ("Flip vertically", "Voltear verticalmente"),
    ("Lock position and size", "Bloquear posición y tamaño"),
    ("Italic", "Cursiva"),
    ("Inverse", "Invertido"),
    (
        "White letters on a black box",
        "Letras blancas sobre un recuadro negro",
    ),
    ("Wrap long lines", "Ajustar líneas largas"),
    ("Shrink to fit the box", "Reducir para ajustar al recuadro"),
    ("Line spacing", "Interlineado"),
    ("Line spacing multiplier", "Multiplicador del interlineado"),
    ("Text size", "Tamaño del texto"),
    (
        "Readable text size in points",
        "Tamaño del texto legible en puntos",
    ),
    ("Text above the bars", "Texto sobre las barras"),
    (
        "QR error correction level",
        "Nivel de corrección de errores del QR",
    ),
    ("Contrast", "Contraste"),
    (
        "Image contrast in percent",
        "Contraste de la imagen en porcentaje",
    ),
    ("Cut-off", "Umbral"),
    (
        "Pixels darker than this print black",
        "Los píxeles más oscuros que esto se imprimen en negro",
    ),
    ("Invert black and white", "Invertir blanco y negro"),
    ("Reset image adjustments", "Restablecer ajustes de imagen"),
    (
        "Spacing of the guide grid. Snapping moves in steps of a fifth of it.",
        "Separación de la cuadrícula guía. El ajuste se mueve en pasos de un quinto.",
    ),
    (
        "A locked object cannot be moved, resized, rotated, or deleted from the canvas",
        "Un objeto bloqueado no se puede mover, redimensionar, girar ni borrar desde el lienzo",
    ),
    (
        "Break lines at spaces so they fit the box width",
        "Divide las líneas en los espacios para que quepan en el ancho del recuadro",
    ),
    (
        "Make the text smaller until all of it fits inside the box",
        "Reduce el texto hasta que quepa entero en el recuadro",
    ),
    (
        "More error correction survives more damage but makes a denser code",
        "Más corrección de errores resiste más daño pero crea un código más denso",
    ),
    (
        "How the image is reduced to black and white",
        "Cómo se reduce la imagen a blanco y negro",
    ),
    ("Align left", "Alinear a la izquierda"),
    ("Align center", "Alinear al centro"),
    ("Align right", "Alinear a la derecha"),
    ("Align top", "Alinear arriba"),
    ("Align middle", "Alinear en el medio"),
    ("Align bottom", "Alinear abajo"),
    ("Distribute horizontally", "Distribuir horizontalmente"),
    ("Distribute vertically", "Distribuir verticalmente"),
    (
        "Center horizontally on label",
        "Centrar horizontalmente en la etiqueta",
    ),
    (
        "Center vertically on label",
        "Centrar verticalmente en la etiqueta",
    ),
    (
        "Lock all selected objects",
        "Bloquea todos los objetos seleccionados",
    ),
    (
        "Unlock all selected objects",
        "Desbloquea todos los objetos seleccionados",
    ),
    (
        "Return the image mode, contrast, and cut-off to their defaults",
        "Devuelve el modo de imagen, el contraste y el umbral a sus valores predeterminados",
    ),
    ("Website", "Sitio web"),
    ("Wi-Fi", "Wi-Fi"),
    ("Contact card", "Tarjeta de contacto"),
    ("Email", "Correo electrónico"),
    ("Phone number", "Número de teléfono"),
    ("Build the content", "Crear el contenido"),
    ("Kind of QR content", "Tipo de contenido QR"),
    ("Web address", "Dirección web"),
    ("Network name", "Nombre de la red"),
    ("Password", "Contraseña"),
    ("WPA / WPA2", "WPA / WPA2"),
    ("WEP", "WEP"),
    ("No password", "Sin contraseña"),
    ("Hidden network", "Red oculta"),
    ("Name", "Nombre"),
    ("Organization", "Organización"),
    ("Phone", "Teléfono"),
    ("Email address", "Dirección de correo"),
    ("Address", "Dirección"),
    ("Subject", "Asunto"),
    ("Message", "Mensaje"),
    ("Use this content", "Usar este contenido"),
    (
        "Replace the QR content with what you entered",
        "Reemplaza el contenido del QR con lo que escribiste",
    ),
    (
        "Unsaved changes from your last session were found:",
        "Se encontraron cambios sin guardar de tu última sesión:",
    ),
    ("Restore", "Restaurar"),
    (
        "Reopen the design from your last session as an unsaved copy",
        "Reabre el diseño de tu última sesión como copia sin guardar",
    ),
    ("Delete the recovered copy", "Elimina la copia recuperada"),
    ("Template gallery", "Galería de plantillas"),
    ("Search", "Buscar"),
    ("Search templates", "Buscar plantillas"),
    (
        "Nothing saved yet. Use File → Save as template… to add one.",
        "Aún no hay nada guardado. Usa Archivo → Guardar como plantilla… para añadir una.",
    ),
    ("Print on a sheet", "Imprimir en una hoja"),
    ("Paper", "Papel"),
    ("Resolution", "Resolución"),
    ("Columns", "Columnas"),
    ("Rows", "Filas"),
    ("Page margin", "Margen de página"),
    (
        "Page margin in millimeters",
        "Margen de página en milímetros",
    ),
    ("How many labels", "Cuántas etiquetas"),
    ("Number of labels", "Número de etiquetas"),
    ("Fit as many as possible", "Ajustar tantas como quepan"),
    (
        "Choose the most columns and rows of this label size that fit the page",
        "Elige el máximo de columnas y filas de este tamaño de etiqueta que caben en la página",
    ),
    (
        "The selected printer does not list this paper. You can still save a PDF.",
        "La impresora seleccionada no incluye este papel. Aun así puedes guardar un PDF.",
    ),
    ("Save as PDF", "Guardar como PDF"),
    (
        "Save the sheet as a PDF file",
        "Guarda la hoja como archivo PDF",
    ),
    ("Print sheet", "Imprimir hoja"),
    (
        "Send the sheet to the selected printer",
        "Envía la hoja a la impresora seleccionada",
    ),
    ("labels per page", "etiquetas por página"),
    ("page", "página"),
    ("pages", "páginas"),
    ("Print a number range", "Imprimir un rango de números"),
    (
        "Put ${serial} in text, barcode, or QR content. Use ${serial:4} for numbers padded with zeros, like 0007. Add a prefix by typing it before the number, for example INV-${serial:4}.",
        "Pon ${serial} en el texto, código de barras o contenido QR. Usa ${serial:4} para números con ceros a la izquierda, como 0007. Añade un prefijo escribiéndolo antes del número, por ejemplo INV-${serial:4}.",
    ),
    ("First number", "Primer número"),
    ("Step", "Paso"),
    ("Step between numbers", "Incremento entre números"),
    ("Serials", "Series"),
    (
        "This design has no ${serial} yet, so every label would be the same.",
        "Este diseño aún no tiene ${serial}, así que todas las etiquetas serían iguales.",
    ),
    ("Print labels:", "Imprimir etiquetas:"),
    (
        "Every label is checked first; nothing prints if one has a problem.",
        "Primero se revisa cada etiqueta; no se imprime nada si alguna tiene un problema.",
    ),
    ("Template gallery…", "Galería de plantillas…"),
    (
        "Browse the built-in templates and your own with previews",
        "Explora las plantillas incluidas y las tuyas con vistas previas",
    ),
    ("Print on a sheet…", "Imprimir en una hoja…"),
    ("Print a number range…", "Imprimir un rango de números…"),
    (
        "Print labels numbered by ${serial} with a start, step, and count",
        "Imprime etiquetas numeradas con ${serial} según inicio, incremento y cantidad",
    ),
    ("Address book", "Libreta de direcciones"),
    (
        "Nothing saved yet. Select a text object and choose Save to address book.",
        "Aún no hay nada guardado. Selecciona un texto y elige Guardar en la libreta de direcciones.",
    ),
    ("Remove this address", "Quitar esta dirección"),
    ("Symbols", "Símbolos"),
    ("Your logos", "Tus logotipos"),
    ("Remove this logo", "Quitar este logotipo"),
    ("Symbols and logos", "Símbolos y logotipos"),
    (
        "Auto-length (continuous roll)",
        "Longitud automática (rollo continuo)",
    ),
    (
        "Print only as long as the content needs, plus a bottom margin. Use it with continuous label rolls.",
        "Imprime solo el largo que necesita el contenido, más un margen inferior. Úsalo con rollos de etiquetas continuos.",
    ),
    ("Bottom margin", "Margen inferior"),
    (
        "Bottom margin in millimeters",
        "Margen inferior en milímetros",
    ),
    ("Printed length", "Longitud impresa"),
    (
        "Save to address book",
        "Guardar en la libreta de direcciones",
    ),
    (
        "Keep this text, named after its first line, in your address book",
        "Guarda este texto en tu libreta de direcciones, con el nombre de su primera línea",
    ),
    ("Font", "Fuente"),
    (
        "This font is not installed on this computer, so the built-in font is used.",
        "Esta fuente no está instalada en este equipo, así que se usa la fuente incluida.",
    ),
    (
        "Add a font from a .ttf or .otf file",
        "Añade una fuente desde un archivo .ttf u .otf",
    ),
    ("Save as logo", "Guardar como logotipo"),
    (
        "Keep this image under Symbols and logos so you can add it to any label",
        "Guarda esta imagen en Símbolos y logotipos para añadirla a cualquier etiqueta",
    ),
    ("Prints as", "Se imprime como"),
    ("SSCC helper", "Ayuda para SSCC"),
    (
        "An SSCC numbers one pallet or parcel: extension digit, your GS1 company prefix, and a serial reference. The check digit is added for you.",
        "Un SSCC numera un palé o paquete: dígito de extensión, tu prefijo de empresa GS1 y una referencia de serie. El dígito de control se añade por ti.",
    ),
    ("Extension digit", "Dígito de extensión"),
    ("Company prefix", "Prefijo de empresa"),
    ("Serial reference", "Referencia de serie"),
    ("Use this SSCC", "Usar este SSCC"),
    (
        "Replace the barcode content with (00) and the SSCC",
        "Reemplaza el contenido del código de barras con (00) y el SSCC",
    ),
    (
        "The logistics barcode for pallets and cartons. Type GS1 data such as (01)09506000134352(10)LOT7.",
        "El código de barras logístico para palés y cajas. Escribe datos GS1 como (01)09506000134352(10)LOT7.",
    ),
    (
        "A small square symbol for GS1 data such as (01)09506000134352(10)LOT7. Put a batch or serial last.",
        "Un símbolo cuadrado pequeño para datos GS1 como (01)09506000134352(10)LOT7. Pon el lote o la serie al final.",
    ),
    ("Rotate 90° when printing", "Girar 90° al imprimir"),
    (
        "For wide content: design the label turned on its side so the text reads straight, and it is rotated 90° when it prints, to fit the label stock as loaded.",
        "Para contenido ancho: diseña la etiqueta girada de lado para que el texto se lea recto; al imprimir se gira 90° para que quepa en las etiquetas tal como están cargadas.",
    ),
    (
        "Rotated 90° counterclockwise to print on",
        "Se gira 90° en sentido antihorario para imprimir en",
    ),
    (
        "Rotated 90° clockwise to print on",
        "Se gira 90° en sentido horario para imprimir en",
    ),
    ("Rotate the other way", "Girar al otro lado"),
    (
        "Which way the design faces on the printed label. Check “As printed” beside the canvas.",
        "Hacia dónde mira el diseño en la etiqueta impresa. Revisa «Impresa» junto al lienzo.",
    ),
    (
        "Not available with rotated printing.",
        "No disponible con la impresión girada.",
    ),
    ("Rotated printing.", "Impresión girada."),
    (
        "You are designing the label on its side. When it prints, it is rotated 90° counterclockwise to fit",
        "Estás diseñando la etiqueta de lado. Al imprimir, se gira 90° en sentido antihorario para caber en",
    ),
    (
        "You are designing the label on its side. When it prints, it is rotated 90° clockwise to fit",
        "Estás diseñando la etiqueta de lado. Al imprimir, se gira 90° en sentido horario para caber en",
    ),
    (
        "See “As printed” in the corner.",
        "Mira «Impresa» en la esquina.",
    ),
    ("As printed", "Impresa"),
    (
        "Rotated printing: Print rotates it 90° to fit",
        "Impresión girada: Imprimir la gira 90° para caber en",
    ),
    ("Default (DejaVu Sans)", "Predeterminada (DejaVu Sans)"),
    (
        "Built in · prints the same everywhere",
        "Incluidas · se imprimen igual en todas partes",
    ),
    ("Your fonts", "Tus fuentes"),
    ("On this computer", "En este equipo"),
    ("Search fonts", "Buscar fuentes"),
    ("No fonts match.", "Ninguna fuente coincide."),
    (
        "This font has no bold style. Choose a bold font instead.",
        "Esta fuente no tiene estilo negrita. Elige una fuente negrita.",
    ),
    (
        "Another computer needs this font installed to print the label the same way.",
        "Otro equipo necesita esta fuente instalada para imprimir la etiqueta igual.",
    ),
    (
        "Condensed (Noto Sans Condensed)",
        "Estrecha (Noto Sans Condensed)",
    ),
    (
        "Monospace (DejaVu Sans Mono)",
        "Monoespaciada (DejaVu Sans Mono)",
    ),
    ("Serif (DejaVu Serif)", "Con serifa (DejaVu Serif)"),
    (
        "Headline (Noto Sans Display ExtraCondensed Black)",
        "Titular (Noto Sans Display ExtraCondensed Black)",
    ),
    ("Rounded (Varela Round)", "Redondeada (Varela Round)"),
    ("Choose a font", "Elegir una fuente"),
    // Label footer
    ("Label footer", "Pie de etiqueta"),
    (
        "The footer QR code was left out because there is not enough blank space at the bottom of this label for it. The message still prints.",
        "Se omitió el código QR del pie porque no hay suficiente espacio en blanco en la parte inferior de esta etiqueta. El mensaje se imprime igualmente.",
    ),
    ("Print a footer message", "Imprimir un mensaje al pie"),
    ("Footer message", "Mensaje al pie"),
    ("QR code link or text", "Enlace o texto del código QR"),
    ("Footer QR code content", "Contenido del código QR del pie"),
    (
        "Enter a message to print the footer. The QR code prints only with a message.",
        "Escribe un mensaje para imprimir el pie. El código QR solo se imprime junto con un mensaje.",
    ),
    (
        "Scan a test print with your phone before printing a batch.",
        "Escanea una impresión de prueba con tu teléfono antes de imprimir un lote.",
    ),
    ("Reset footer", "Restablecer pie"),
    (
        "The QR text is too long to encode. Shorten it.",
        "El texto del QR es demasiado largo para codificarlo. Acórtalo.",
    ),
    (
        "The footer QR code was left out because it would be large on this short label. The message still prints.",
        "Se omitió el código QR del pie porque sería grande en esta etiqueta corta. El mensaje se imprime igualmente.",
    ),
    // 0.15.0: designer footer, overlap warning, symbols
    (
        "Add a QR code before the message",
        "Añadir un código QR antes del mensaje",
    ),
    (
        "Turn the footer off and restore the default message, QR code link, and alignment",
        "Desactivar el pie y restaurar el mensaje, el enlace del código QR y la alineación predeterminados",
    ),
    (
        "The footer was left out: part of the design is in the blank space it needs at the bottom of the label. Move objects up, choose another alignment, or turn the footer off. The label size is unchanged.",
        "Se omitió el pie: parte del diseño ocupa el espacio en blanco que necesita en la parte inferior de la etiqueta. Sube los objetos, elige otra alineación o desactiva el pie. El tamaño de la etiqueta no cambia.",
    ),
    (
        "The footer was left out: the label is too small for it inside the printable area.",
        "Se omitió el pie: la etiqueta es demasiado pequeña para él dentro del área imprimible.",
    ),
    (
        "Adds a small message, and if you like a QR code, along the bottom of labels you design here when you print them. Imported shipping labels never get a footer.",
        "Añade un mensaje pequeño y, si quieres, un código QR en la parte inferior de las etiquetas que diseñas aquí al imprimirlas. Las etiquetas de envío importadas nunca llevan pie.",
    ),
    (
        "Choose where the whole footer sits along the bottom edge. Pick a side where your design leaves blank space.",
        "Elige dónde va todo el pie a lo largo del borde inferior. Escoge un lado donde tu diseño deje espacio en blanco.",
    ),
    (
        "The label size and printable area never change. If that spot is not blank or is outside the printable area, the QR code, or the whole footer, is left out and a note says why. Exports do not include the footer.",
        "El tamaño de la etiqueta y el área imprimible nunca cambian. Si ese lugar no está en blanco o queda fuera del área imprimible, se omite el código QR, o todo el pie, y una nota explica por qué. Las exportaciones no incluyen el pie.",
    ),
    (
        "Put the whole footer, QR code included, at the bottom-left",
        "Colocar todo el pie, con el código QR, abajo a la izquierda",
    ),
    (
        "Put the whole footer, QR code included, at the bottom center",
        "Colocar todo el pie, con el código QR, abajo en el centro",
    ),
    (
        "Put the whole footer, QR code included, at the bottom-right",
        "Colocar todo el pie, con el código QR, abajo a la derecha",
    ),
    (
        "The footer fits: the canvas shows it where it will print.",
        "El pie cabe: el lienzo lo muestra donde se imprimirá.",
    ),
    ("Footer", "Pie"),
    (
        "Show the label footer settings in the properties panel",
        "Mostrar los ajustes del pie de etiqueta en el panel de propiedades",
    ),
    (
        "Print is off while a barcode or QR code overlaps another object. Move or resize them so they no longer touch, and Print turns back on.",
        "Imprimir está desactivado mientras un código de barras o QR se superpone a otro objeto. Muévelos o cambia su tamaño para que no se toquen, y Imprimir vuelve a activarse.",
    ),
    (
        "Overlap: these codes touch another object, so Print is off until they are apart. Move or resize them:",
        "Superposición: estos códigos tocan otro objeto, así que Imprimir está desactivado hasta que se separen. Muévelos o cambia su tamaño:",
    ),
    ("This side up", "Este lado hacia arriba"),
    ("Keep dry", "Mantener seco"),
    ("Recycling", "Reciclaje"),
    ("Hazard", "Peligro"),
    ("Do not stack", "No apilar"),
    ("Keep cool", "Mantener fresco"),
    ("Keep out of sunlight", "Proteger de la luz solar"),
    ("Package", "Paquete"),
    // Interface reorganization
    (
        "Check every barcode and QR code for content, size, clear space, overlap, and clipping",
        "Comprobar el contenido, el tamaño, el margen libre, las superposiciones y los recortes de cada código de barras y QR",
    ),
    (
        "Choose a printer on the Printer tab first. Stock profiles belong to a printer.",
        "Elige primero una impresora en la pestaña Impresora. Los perfiles de etiquetas pertenecen a una impresora.",
    ),
    ("Compact layout", "Diseño compacto"),
    ("Hide other notes", "Ocultar las demás notas"),
    ("Label footer…", "Pie de etiqueta…"),
    ("Label footer (on)…", "Pie de etiqueta (activado)…"),
    (
        "Labels you print are listed here, so you can open or reprint them.",
        "Las etiquetas que imprimes aparecen aquí para que puedas abrirlas o reimprimirlas.",
    ),
    ("More notes", "Más notas"),
    (
        "Tighter spacing, so more fits on a small screen",
        "Espaciado más ajustado para que quepa más en una pantalla pequeña",
    ),
    ("Zoom to 100%", "Zoom al 100%"),
    ("Printer", "Impresora"),
    ("Automation", "Automatización"),
    (
        "Place copies of this label on one page of any paper size your printer supports, for an office printer or a sheet of sticky labels. ${serial} counts up from one label to the next.",
        "Coloca copias de esta etiqueta en una página de cualquier tamaño que admita tu impresora, para una impresora de oficina o una hoja de etiquetas adhesivas. ${serial} aumenta de una etiqueta a la siguiente.",
    ),
    ("Printer paper size", "Tamaño de papel de la impresora"),
    ("Custom size", "Tamaño personalizado"),
    (
        "Place several labels on one page of any paper size",
        "Coloca varias etiquetas en una página de cualquier tamaño",
    ),
    (
        "Choose the paper or labels loaded in the printer. Custom uses the output dimensions.",
        "Elige el papel o las etiquetas cargadas en la impresora. Personalizado usa las dimensiones de salida.",
    ),
    (
        "Choose a printer and paper size, check alignment, and save it all as a stock profile you can load later.",
        "Elige una impresora y un tamaño de papel, comprueba la alineación y guárdalo todo como un perfil que podrás cargar después.",
    ),
    ("Use the paper size", "Usar el tamaño del papel"),
    ("Choose printer", "Elegir impresora"),
    ("Looking for printers…", "Buscando impresoras…"),
    (
        "No printers found. Add a printer in your system settings, then refresh.",
        "No se encontraron impresoras. Añade una en la configuración del sistema y actualiza.",
    ),
    ("Choose a printer first.", "Elige primero una impresora."),
    ("Paper or label size", "Tamaño de papel o etiqueta"),
    ("Custom dimensions", "Dimensiones personalizadas"),
    (
        "This printer does not list its paper sizes. Configure them in its driver.",
        "Esta impresora no indica sus tamaños de papel. Configúralos en su controlador.",
    ),
    ("Saves:", "Guarda:"),
    (
        "For example: 4 × 6 shipping labels",
        "Por ejemplo: etiquetas de envío 4 × 6",
    ),
    ("Replace stock profile", "Reemplazar perfil de etiquetas"),
    ("Stock profile saved", "Perfil de etiquetas guardado"),
    (
        "A profile with this name already exists for this printer. Saving replaces it.",
        "Ya existe un perfil con este nombre para esta impresora. Al guardar se reemplaza.",
    ),
    (
        "You have reached the limit of saved stock profiles. Delete one to add another.",
        "Has alcanzado el límite de perfiles guardados. Elimina uno para añadir otro.",
    ),
    (
        "A stock profile remembers a printer with its paper size, resolution, and alignment. Load one to switch to all of it at once.",
        "Un perfil de etiquetas recuerda una impresora con su tamaño de papel, resolución y alineación. Cárgalo para cambiar todo a la vez.",
    ),
    (
        "No saved stock yet. Set up the printer and paper, then save them below.",
        "Aún no hay perfiles guardados. Configura la impresora y el papel y guárdalos abajo.",
    ),
    ("Load", "Cargar"),
    (
        "This printer is not connected",
        "Esta impresora no está conectada",
    ),
    ("Delete stock profile?", "¿Eliminar el perfil de etiquetas?"),
    ("Stock profile deleted", "Perfil de etiquetas eliminado"),
    (
        "Choose the printer you will print on.",
        "Elige la impresora en la que vas a imprimir.",
    ),
    (
        "Choose the size loaded in the printer. Label printers list their label sizes; office printers list every paper size they support, such as Letter, Legal, or A4.",
        "Elige el tamaño cargado en la impresora. Las impresoras de etiquetas muestran sus tamaños de etiqueta; las de oficina, todos los tamaños de papel que admiten, como Carta, Oficio o A4.",
    ),
    (
        "Optional. Print one test page and compare its 1 mm border to the edges. If it is off, move it with the offsets.",
        "Opcional. Imprime una página de prueba y compara su borde de 1 mm con los bordes. Si está desplazado, muévelo con los desplazamientos.",
    ),
    (
        "Name this setup so you can switch back to it in one click from Label stock.",
        "Ponle nombre a esta configuración para volver a ella con un clic desde Papel de etiquetas.",
    ),
    (
        "It is now the active profile. Switch profiles any time from Active profile at the top of Print Center.",
        "Ahora es el perfil activo. Cambia de perfil cuando quieras desde Perfil activo, arriba en el Centro de impresión.",
    ),
    ("Finish", "Terminar"),
    ("Set up another", "Configurar otro"),
    ("Active profile:", "Perfil activo:"),
    ("Stock profile updated", "Perfil de etiquetas actualizado"),
    ("None", "Ninguno"),
    (
        "Changed since it was loaded",
        "Modificado desde que se cargó",
    ),
    ("Update profile", "Actualizar perfil"),
    ("Active", "Activo"),
    (
        "Save the current printer, paper, resolution, and alignment into this profile",
        "Guarda en este perfil la impresora, el papel, la resolución y la alineación actuales",
    ),
    (
        "Changed since it was loaded. Update profile saves the changes.",
        "Modificado desde que se cargó. Actualizar perfil guarda los cambios.",
    ),
    ("Saved and active:", "Guardado y activo:"),
    (
        "Save the current setup as a new profile",
        "Guardar la configuración actual como un perfil nuevo",
    ),
    ("Unsaved", "Sin guardar"),
    ("rotated printing", "impresión girada"),
    ("{count} objects", "{count} objetos"),
    ("1 copy", "1 copia"),
    ("{count} copies", "{count} copias"),
    ("Printer media: {media}", "Soporte de la impresora: {media}"),
    ("Not selected", "Sin seleccionar"),
    (
        "Custom — matches output",
        "Personalizado — coincide con la salida",
    ),
    (
        "{count} imported labels queued",
        "{count} etiquetas importadas en cola",
    ),
    (
        "Print queue · {count} labels",
        "Cola de impresión · {count} etiquetas",
    ),
    ("Label {n} of {total}", "Etiqueta {n} de {total}"),
    ("Queued labels", "Etiquetas en cola"),
    (
        "Print all {count} labels in order",
        "Imprimir las {count} etiquetas en orden",
    ),
    ("Recently opened", "Abiertos recientemente"),
    ("of {total}", "de {total}"),
    (
        "Advanced layout & resolution",
        "Diseño y resolución avanzados",
    ),
    (
        "Demo workspace · All sample labels are fictional",
        "Espacio de demostración · Todas las etiquetas de ejemplo son ficticias",
    ),
    ("Automatic", "Automático"),
    ("Manual", "Manual"),
    ("Full page", "Página completa"),
    ("Preview", "Vista previa"),
    ("01  EXTRACT", "01  EXTRAER"),
    ("02  PAPER & LAYOUT", "02  PAPEL Y DISEÑO"),
    ("03  PRINT & EXPORT", "03  IMPRIMIR Y EXPORTAR"),
    (
        "Automatically detect the label region",
        "Detectar automáticamente la zona de la etiqueta",
    ),
    (
        "Manually adjust the crop on the original document",
        "Ajustar manualmente el recorte en el documento original",
    ),
    (
        "Use the entire page without cropping",
        "Usar la página completa sin recortar",
    ),
    (
        "Paper boundary · Final output uses the full-resolution render",
        "Límite del papel · La salida final usa el renderizado a resolución completa",
    ),
    (
        "Original document · Green boundary is the crop · Crop before rotating",
        "Documento original · El borde verde es el recorte · Recorta antes de girar",
    ),
    (
        "Likely thermal label printer",
        "Probablemente una impresora térmica de etiquetas",
    ),
    (
        "Likely label printer · check media",
        "Probablemente una impresora de etiquetas · revisa el soporte",
    ),
    (
        "Supports label-sized media · verify printer type",
        "Admite soportes del tamaño de etiqueta · verifica el tipo de impresora",
    ),
    (
        "Printer type unknown · check its driver and paper",
        "Tipo de impresora desconocido · revisa su controlador y el papel",
    ),
    ("Margins & image enhancement", "Márgenes y mejora de imagen"),
    (
        "Print through the printer driver",
        "Imprimir a través del controlador de la impresora",
    ),
    (
        "Recommended. The printer's driver handles the label size and printing.",
        "Recomendado. El controlador de la impresora gestiona el tamaño de la etiqueta y la impresión.",
    ),
    ("Print using raw TSPL", "Imprimir con TSPL sin procesar"),
    (
        "Raw TSPL: verify printer compatibility and loaded label size.",
        "TSPL sin procesar: verifica la compatibilidad de la impresora y el tamaño de etiqueta cargado.",
    ),
    (
        "For TSPL printers such as many 4 × 6 shipping printers. Requires a raw CUPS queue. The printer keeps its own gap calibration.",
        "Para impresoras TSPL, como muchas impresoras de envío de 4 × 6. Requiere una cola CUPS sin procesar. La impresora conserva su propia calibración de separación.",
    ),
    (
        "For TSPL printers such as many 4 × 6 shipping printers. Requires a printer that accepts RAW jobs. The printer keeps its own gap calibration.",
        "Para impresoras TSPL, como muchas impresoras de envío de 4 × 6. Requiere una impresora que acepte trabajos RAW. La impresora conserva su propia calibración de separación.",
    ),
    (
        "Sample design · editable text, barcode, and QR code",
        "Diseño de ejemplo · texto, código de barras y código QR editables",
    ),
    // 0.20.0: status and error messages, printing terms, and sample labels
    (
        "Could not create the settings folder",
        "No se pudo crear la carpeta de ajustes",
    ),
    (
        "Could not save the address book",
        "No se pudo guardar la libreta de direcciones",
    ),
    (
        "An address needs a name and some text",
        "Una dirección necesita un nombre y algún texto",
    ),
    (
        "The name can have {MAX_NAME} characters and the address {MAX_ADDRESS}",
        "El nombre puede tener {MAX_NAME} caracteres y la dirección {MAX_ADDRESS}",
    ),
    (
        "The address book is full ({MAX_ENTRIES}). Remove an entry first",
        "La libreta de direcciones está llena ({MAX_ENTRIES}). Elimina primero una entrada",
    ),
    (
        "No settings folder is available",
        "No hay ninguna carpeta de ajustes disponible",
    ),
    (
        "has several pages, so it was not printed automatically. Review it in the queue.",
        "tiene varias páginas, así que no se imprimió automáticamente. Revísala en la cola.",
    ),
    (
        "needs a review, so it was not printed automatically. Check the crop in the queue.",
        "necesita revisión, así que no se imprimió automáticamente. Comprueba el recorte en la cola.",
    ),
    (
        "No application settings folder",
        "No hay carpeta de ajustes de la aplicación",
    ),
    (
        "The desktop does not provide a status tray. Enable a StatusNotifier/AppIndicator extension.",
        "El escritorio no ofrece una bandeja de estado. Activa una extensión StatusNotifier/AppIndicator.",
    ),
    (
        "ThermalPrint · automatic printing off",
        "ThermalPrint · impresión automática desactivada",
    ),
    (
        "ThermalPrint · automatic printing paused",
        "ThermalPrint · impresión automática en pausa",
    ),
    (
        "ThermalPrint · watching for labels",
        "ThermalPrint · esperando etiquetas",
    ),
    (
        "No desktop configuration folder",
        "No hay carpeta de configuración del escritorio",
    ),
    (
        "Startup is disabled in Windows. Enable ThermalPrint in Settings → Apps → Startup.",
        "El inicio automático está desactivado en Windows. Activa ThermalPrint en Configuración → Aplicaciones → Inicio.",
    ),
    (
        "Cannot open startup settings: {code}",
        "No se pueden abrir los ajustes de inicio: {code}",
    ),
    (
        "Cannot update startup settings: {result}",
        "No se pueden actualizar los ajustes de inicio: {result}",
    ),
    (
        "The file is larger than {value} MB",
        "El archivo supera los {value} MB",
    ),
    (
        "Could not read the header row",
        "No se pudo leer la fila de encabezado",
    ),
    (
        "The first row must name the columns",
        "La primera fila debe nombrar las columnas",
    ),
    (
        "More than {MAX_COLUMNS} columns",
        "Más de {MAX_COLUMNS} columnas",
    ),
    (
        "Column {value} has no name",
        "La columna {value} no tiene nombre",
    ),
    (
        "Two columns are named \"{header}\"",
        "Dos columnas se llaman “{header}”",
    ),
    (
        "Could not read a data row",
        "No se pudo leer una fila de datos",
    ),
    (
        "More than {MAX_ROWS} rows. Split the file into smaller batches",
        "Más de {MAX_ROWS} filas. Divide el archivo en lotes más pequeños",
    ),
    (
        "The file has a header but no data rows",
        "El archivo tiene encabezado pero ninguna fila de datos",
    ),
    ("Row", "Fila"),
    (
        "Invalid alignment-test geometry",
        "Geometría de la prueba de alineación no válida",
    ),
    (
        "The alignment test is too large at {dpi} DPI. Choose a lower resolution",
        "La prueba de alineación es demasiado grande a {dpi} DPI. Elige una resolución menor",
    ),
    (
        "The printer's unprintable margins leave no room for an alignment pattern",
        "Los márgenes no imprimibles de la impresora no dejan espacio para un patrón de alineación",
    ),
    (
        "The printer's unprintable margins leave no room for the alignment cross",
        "Los márgenes no imprimibles de la impresora no dejan espacio para la cruz de alineación",
    ),
    ("Invalid line spacing", "Interlineado no válido"),
    ("Invalid image contrast", "Contraste de imagen no válido"),
    (
        "Invalid barcode text size",
        "Tamaño de texto del código de barras no válido",
    ),
    ("Invalid font name", "Nombre de fuente no válido"),
    (
        "QR logo is too large",
        "El logotipo del QR es demasiado grande",
    ),
    (
        "Invalid QR logo size",
        "Tamaño del logotipo del QR no válido",
    ),
    ("Text", "Texto"),
    ("Barcode", "Código de barras"),
    ("Rectangle", "Rectángulo"),
    ("Ellipse", "Elipse"),
    ("Line", "Línea"),
    ("Horizontal divider", "Separador horizontal"),
    ("Vertical divider", "Separador vertical"),
    ("Image", "Imagen"),
    ("Untitled label", "Etiqueta sin título"),
    (
        "Unsupported .thermalprint version {version}",
        "Versión {version} de .thermalprint no compatible",
    ),
    (
        "Design exceeds document limits",
        "El diseño supera los límites del documento",
    ),
    (
        "Invalid label dimensions",
        "Dimensiones de etiqueta no válidas",
    ),
    ("Invalid grid size", "Tamaño de cuadrícula no válido"),
    ("Invalid bottom margin", "Margen inferior no válido"),
    ("Invalid design object", "Objeto de diseño no válido"),
    ("Invalid text object", "Objeto de texto no válido"),
    (
        "Barcode data is too long",
        "Los datos del código de barras son demasiado largos",
    ),
    ("Invalid line width", "Grosor de línea no válido"),
    (
        "Embedded image exceeds the 9 MB limit",
        "La imagen incrustada supera el límite de 9 MB",
    ),
    (
        "Design file exceeds 16 MB",
        "El archivo de diseño supera los 16 MB",
    ),
    (
        "CUSTOM SHIPPING LABEL · NOT POSTAGE",
        "ENVÍO PERSONALIZADO · NO ES FRANQUEO",
    ),
    (
        "FROM\nYour name\nStreet address\nCity, region ZIP",
        "DE\nTu nombre\nCalle y número\nCiudad, provincia, CP",
    ),
    (
        "SHIP TO\nRecipient name\nStreet address\nCity, region ZIP",
        "PARA\nNombre del destinatario\nCalle y número\nCiudad, provincia, CP",
    ),
    (
        "Add your own reference or QR code. This label is not carrier postage.",
        "Añade tu referencia o un código QR. Esta etiqueta no es franqueo postal.",
    ),
    (
        "Your name\nStreet address\nCity, region ZIP",
        "Tu nombre\nCalle y número\nCiudad, provincia, CP",
    ),
    ("PRODUCT NAME", "NOMBRE DEL PRODUCTO"),
    ("INVENTORY ITEM", "ARTÍCULO DE INVENTARIO"),
    ("ASSET NAME", "NOMBRE DEL EQUIPO"),
    ("AISLE A · BIN 01", "PASILLO A · CAJA 01"),
    ("$9.99", "9,99 €"),
    ("YOUR NAME", "TU NOMBRE"),
    ("CABLE A-01", "CABLE A-01"),
    ("PRODUCT", "PRODUCTO"),
    ("FRAGILE\nHANDLE WITH CARE", "FRÁGIL\nMANIPULAR CON CUIDADO"),
    (
        "Barcode data is empty",
        "Los datos del código de barras están vacíos",
    ),
    (
        "Code 128 currently accepts printable ASCII",
        "Code 128 admite actualmente ASCII imprimible",
    ),
    (
        "UPC-A requires 11 or 12 digits",
        "UPC-A requiere 11 o 12 dígitos",
    ),
    (
        "EAN-8 requires 7 digits, or 8 including the check digit",
        "EAN-8 requiere 7 dígitos, u 8 con el dígito de control",
    ),
    (
        "ITF requires an even number of digits",
        "ITF requiere un número par de dígitos",
    ),
    (
        "Codabar must start and end with A, B, C, or D and use digits or - $ : / . + between",
        "Codabar debe empezar y terminar con A, B, C o D y usar dígitos o - $ : / . + entre ellos",
    ),
    ("Data Matrix is a 2D symbol", "Data Matrix es un símbolo 2D"),
    (
        "Data Matrix data cannot be encoded: {e}",
        "No se pueden codificar los datos Data Matrix: {e}",
    ),
    (
        "Data Matrix is too small; enlarge the object or use shorter data",
        "Data Matrix es demasiado pequeño; amplía el objeto o usa menos datos",
    ),
    (
        "Barcode is too narrow at {dpi} DPI. Widen it or use a shorter value.",
        "El código de barras es demasiado estrecho a {dpi} DPI. Ensánchalo o usa un valor más corto.",
    ),
    ("The image is larger than 9 MB", "La imagen supera los 9 MB"),
    ("The image could not be read", "No se pudo leer la imagen"),
    (
        "The logo is too detailed; use a simpler image",
        "El logotipo tiene demasiado detalle; usa una imagen más sencilla",
    ),
    (
        "QR data cannot be encoded",
        "No se pueden codificar los datos QR",
    ),
    (
        "QR code is too small; enlarge the object",
        "El código QR es demasiado pequeño; amplía el objeto",
    ),
    (
        "QR code is too small for a logo; enlarge the object or remove the logo",
        "El código QR es demasiado pequeño para un logotipo; amplía el objeto o quita el logotipo",
    ),
    (
        "The QR logo could not be read",
        "No se pudo leer el logotipo del QR",
    ),
    ("Image exceeds 9 MB", "La imagen supera los 9 MB"),
    (
        "Object exceeds render limit",
        "El objeto supera el límite de renderizado",
    ),
    (
        "Rotated object exceeds render limit",
        "El objeto girado supera el límite de renderizado",
    ),
    (
        "This design has no barcodes or QR codes.",
        "Este diseño no tiene códigos de barras ni códigos QR.",
    ),
    (
        "A code or other object extends beyond the label. Move it inside the paper.",
        "Un código u otro objeto sobresale de la etiqueta. Muévelo dentro del papel.",
    ),
    (
        "{count} code(s) passed content, size, and clear-space checks at {dpi} DPI. Check a physical print with your scanner.",
        "{count} código(s) superaron las comprobaciones de contenido, tamaño y zona libre a {dpi} DPI. Comprueba una impresión física con tu lector.",
    ),
    (
        "{value} #{id} overlaps another object. Move the objects apart to preserve the code and its clear space.",
        "{value} #{id} se superpone a otro objeto. Separa los objetos para conservar el código y su zona libre.",
    ),
    ("Choose 203, 300, or 600 DPI", "Elige 203, 300 o 600 DPI"),
    (
        "The label is too large at {dpi} DPI. Choose a lower resolution",
        "La etiqueta es demasiado grande a {dpi} DPI. Elige una resolución menor",
    ),
    (
        "{value} #{id} extends past paper edge",
        "{value} #{id} sobresale del borde del papel",
    ),
    (
        "Create a label or choose a template",
        "Crea una etiqueta o elige una plantilla",
    ),
    (
        "Label matched to the stock profile: {width} × {length} mm",
        "Etiqueta ajustada al perfil de etiquetas: {width} × {length} mm",
    ),
    (
        "Locked objects cannot be deleted. Unlock them first.",
        "Los objetos bloqueados no se pueden eliminar. Desbloquéalos primero.",
    ),
    ("Saved {value}", "Guardado {value}"),
    ("Save failed: {error}", "Error al guardar: {error}"),
    ("ThermalPrint design", "Diseño de ThermalPrint"),
    ("Template replaced", "Plantilla reemplazada"),
    ("Saved as a template", "Guardado como plantilla"),
    (
        "Could not save the template: {error}",
        "No se pudo guardar la plantilla: {error}",
    ),
    (
        "Could not open the template: {error}",
        "No se pudo abrir la plantilla: {error}",
    ),
    (
        "Design restored · save to keep it",
        "Diseño restaurado · guárdalo para conservarlo",
    ),
    (
        "Template opened · save to keep your label",
        "Plantilla abierta · guarda para conservar tu etiqueta",
    ),
    (
        "Past label opened as a copy · save to keep it",
        "Etiqueta anterior abierta como copia · guarda para conservarla",
    ),
    ("Design opened", "Diseño abierto"),
    (
        "Cannot open design: {error}",
        "No se puede abrir el diseño: {error}",
    ),
    (
        "Operation failed unexpectedly",
        "La operación falló de forma inesperada",
    ),
    ("Exporting design…", "Exportando diseño…"),
    ("Exported {value}", "Exportado {value}"),
    (
        "Choose a printer in Print Center",
        "Elige una impresora en el Centro de impresión",
    ),
    ("Submitting design to CUPS…", "Enviando diseño a CUPS…"),
    (
        "Submitting design to Windows…",
        "Enviando diseño a Windows…",
    ),
    ("Template removed", "Plantilla eliminada"),
    ("Preparing sheet…", "Preparando hoja…"),
    (
        "Saved {count} sheet(s) as PDF",
        "{count} hoja(s) guardadas como PDF",
    ),
    (
        "Stopped at sheet {value} of {count}: {e}",
        "Detenido en la hoja {value} de {count}: {e}",
    ),
    (
        "Submitted {count} sheet(s). Use Job status to check the queue.",
        "{count} hoja(s) enviadas. Usa Estado del trabajo para revisar la cola.",
    ),
    ("Printing number range…", "Imprimiendo intervalo numérico…"),
    (
        "{file} · {count} rows · {count2} columns",
        "{file} · {count} filas · {count2} columnas",
    ),
    (
        "This design has no ${column} placeholders yet. Type them into a text, barcode, or QR object, for example ${Name}.",
        "Este diseño aún no tiene marcadores ${column}. Escríbelos en un texto, código de barras o QR, por ejemplo ${Name}.",
    ),
    (
        "The design uses ${{name}} but the file has no column with that name.",
        "El diseño usa ${{name}} pero el archivo no tiene ninguna columna con ese nombre.",
    ),
    ("Columns not used: {value}", "Columnas sin usar: {value}"),
    ("of {count}", "de {count}"),
    (
        "Print {count} labels{suffix}",
        "Imprimir {count} etiquetas{suffix}",
    ),
    (" × {copies} copies", " × {copies} copias"),
    ("Printing batch…", "Imprimiendo lote…"),
    ("batch of", "lote de"),
    (
        "Nothing was printed. {value}",
        "No se imprimió nada. {value}",
    ),
    (
        "Stopped at {noun} {index} of {total}: {error}",
        "Detenido en {noun} {index} de {total}: {error}",
    ),
    (
        "Submitted {total} labels. Use Job status to check the queue.",
        "{total} etiquetas enviadas. Usa Estado del trabajo para revisar la cola.",
    ),
    ("Design preview: {e}", "Vista previa del diseño: {e}"),
    ("PDF document", "Documento PDF"),
    ("PNG image", "Imagen PNG"),
    ("SVG vector", "Vector SVG"),
    ("ZPL label", "Etiqueta ZPL"),
    ("TSPL label", "Etiqueta TSPL"),
    (
        "Requires a ZPL-compatible printer that accepts RAW jobs.",
        "Requiere una impresora compatible con ZPL que acepte trabajos RAW.",
    ),
    (
        "This label is the printer stock turned on its side. Keep designing it this way and rotate it 90° when it prints. Ctrl+Z undoes this change.",
        "Esta etiqueta es el papel de la impresora girado de lado. Sigue diseñándola así y gírala 90° al imprimir. Ctrl+Z deshace este cambio.",
    ),
    (
        "Rotated printing: the label is rotated 90° when it prints",
        "Impresión girada: la etiqueta se gira 90° al imprimir",
    ),
    (
        "Label matched to printer media: {width} × {height} mm",
        "Etiqueta ajustada al papel de la impresora: {width} × {height} mm",
    ),
    ("Address removed", "Dirección eliminada"),
    (
        "Saved {name} to the address book",
        "{name} guardada en la libreta de direcciones",
    ),
    (
        "Could not save the address: {error}",
        "No se pudo guardar la dirección: {error}",
    ),
    (
        "Could not read the logo: {error}",
        "No se pudo leer el logotipo: {error}",
    ),
    ("Logo removed", "Logotipo eliminado"),
    (
        "Logo added to the QR code · the code now uses High error correction",
        "Logotipo añadido al código QR · ahora usa corrección de errores Alta",
    ),
    (
        "Could not use that logo: {error}",
        "No se pudo usar ese logotipo: {error}",
    ),
    (
        "Saved to your logos · find it under Symbols and logos",
        "Guardado en tus logotipos · está en Símbolos y logotipos",
    ),
    (
        "Could not save the logo: {error}",
        "No se pudo guardar el logotipo: {error}",
    ),
    ("Your text", "Tu texto"),
    (
        "Name\nStreet address\nCity, region ZIP",
        "Nombre\nCalle y número\nCiudad, provincia, CP",
    ),
    (
        "Image could not be read or exceeds 9 MB",
        "No se pudo leer la imagen o supera los 9 MB",
    ),
    ("Select an object", "Selecciona un objeto"),
    ("{count} objects selected", "{count} objetos seleccionados"),
    ("Auto", "Auto"),
    ("Font {name} added", "Fuente {name} añadida"),
    ("Original", "Original"),
    ("Black and white", "Blanco y negro"),
    ("Dithered", "Tramado"),
    (
        "Draw the picture as it is and let the printer convert it",
        "Dibuja la imagen tal cual y deja que la impresora la convierta",
    ),
    (
        "Every pixel becomes black or white. Good for logos and line art",
        "Cada píxel pasa a ser negro o blanco. Bueno para logotipos y dibujos de línea",
    ),
    (
        "Shading made of black dots. Good for photos",
        "Sombreado hecho de puntos negros. Bueno para fotos",
    ),
    (
        "Check digit {digit} is added when printed",
        "El dígito de control {digit} se añade al imprimir",
    ),
    (
        "The check digit is correct",
        "El dígito de control es correcto",
    ),
    (
        "Wrong check digit: it should be {digit}",
        "Dígito de control incorrecto: debe ser {digit}",
    ),
    (
        "A compact barcode for letters, digits, and product references.",
        "Un código de barras compacto para letras, dígitos y referencias de producto.",
    ),
    (
        "A barcode for uppercase letters, digits, and a limited set of symbols.",
        "Un código de barras para mayúsculas, dígitos y unos pocos símbolos.",
    ),
    (
        "A denser alternative to Code 39 for letters, digits, and symbols.",
        "Una alternativa más densa a Code 39 para letras, dígitos y símbolos.",
    ),
    (
        "A short retail barcode for small packages. Enter 7 digits, or 8 with the check digit.",
        "Un código comercial corto para paquetes pequeños. Introduce 7 dígitos, u 8 con el de control.",
    ),
    (
        "Digits only, in pairs. Common on shipping cartons.",
        "Solo dígitos, en pares. Habitual en cajas de envío.",
    ),
    (
        "Digits and a few symbols, framed by A–D. Used in libraries and blood banks.",
        "Dígitos y algunos símbolos, delimitados por A–D. Se usa en bibliotecas y bancos de sangre.",
    ),
    (
        "A small square 2D symbol for tiny parts and labels. Keep the object roughly square.",
        "Un símbolo 2D cuadrado y pequeño para piezas y etiquetas diminutas. Mantén el objeto casi cuadrado.",
    ),
    (
        "No clear content found. Full page preserved; choose a crop manually.",
        "No se encontró contenido claro. Se conserva la página completa; recorta manualmente.",
    ),
    (
        "Whitespace trimmed with a safety buffer. Check all edges and barcode quiet zones before printing.",
        "Espacios en blanco recortados con un margen de seguridad. Revisa todos los bordes y las zonas libres de los códigos antes de imprimir.",
    ),
    (
        "Likely shipping label selected; separate instructions are excluded from the processed preview and print. Check every edge and barcode quiet zone before confirming.",
        "Se seleccionó la probable etiqueta de envío; las instrucciones aparte quedan fuera de la vista previa y la impresión. Revisa cada borde y zona libre antes de confirmar.",
    ),
    (
        "Separate content groups found. Full page preserved. Select a candidate and confirm that all shipping information and barcode quiet zones remain.",
        "Se encontraron grupos de contenido separados. Se conserva la página completa. Elige una región y confirma que quedan todos los datos de envío y las zonas libres.",
    ),
    (
        "Document exceeds the 256 MB import limit",
        "El documento supera el límite de importación de 256 MB",
    ),
    (
        "Cannot render PDF. Encrypted or damaged PDFs may need to be re-exported",
        "No se puede renderizar el PDF. Los PDF cifrados o dañados quizá haya que volver a exportarlos",
    ),
    (
        "Cannot render PDF. Install libpdfium.so or Poppler utilities (pdfinfo and pdftoppm). Encrypted or damaged PDFs may need to be re-exported.",
        "No se puede renderizar el PDF. Instala libpdfium.so o las utilidades Poppler (pdfinfo y pdftoppm). Los PDF cifrados o dañados quizá haya que volver a exportarlos.",
    ),
    (
        "Unsupported or damaged image",
        "Imagen no compatible o dañada",
    ),
    (
        "Image exceeds the 45 megapixel limit",
        "La imagen supera el límite de 45 megapíxeles",
    ),
    (
        "Missing application directory",
        "Falta el directorio de la aplicación",
    ),
    ("Could not load PDFium", "No se pudo cargar PDFium"),
    (
        "Page is outside the document",
        "La página está fuera del documento",
    ),
    (
        "PDF page exceeds the 45 megapixel render limit",
        "La página PDF supera el límite de renderizado de 45 megapíxeles",
    ),
    (
        "PDF has no page count",
        "El PDF no indica el número de páginas",
    ),
    (
        "Missing PDF page dimensions",
        "Faltan las dimensiones de la página PDF",
    ),
    (
        "PDF page exceeds the render limit",
        "La página PDF supera el límite de renderizado",
    ),
    (
        "PDF render failed: {value}",
        "Error al renderizar el PDF: {value}",
    ),
    ("Label exceeds 50 MB", "La etiqueta supera los 50 MB"),
    (
        "Cannot read automatic print reservations",
        "No se pueden leer las reservas de impresión automática",
    ),
    ("No reservation folder", "No hay carpeta de reservas"),
    (
        "This label was already submitted or needs review after an interrupted print. Review it and use Print manually if another copy is wanted.",
        "Esta etiqueta ya se envió o requiere revisión tras una impresión interrumpida. Revísala y usa la impresión manual si quieres otra copia.",
    ),
    (
        "Automatic print history is full. Review and clear duplicate protection in Print Center.",
        "El historial de impresión automática está lleno. Revisa y borra la protección contra duplicados en el Centro de impresión.",
    ),
    (
        "Automatic print history is full",
        "El historial de impresión automática está lleno",
    ),
    (
        "Resolve clipping before exporting",
        "Corrige el recorte de contenido antes de exportar",
    ),
    (
        "Choose a .pdf, .png, or .svg filename",
        "Elige un nombre de archivo .pdf, .png o .svg",
    ),
    (
        "Choose a .ttf or .otf font file",
        "Elige un archivo de fuente .ttf u .otf",
    ),
    (
        "The font file could not be read",
        "No se pudo leer el archivo de fuente",
    ),
    (
        "The font file is larger than 20 MB",
        "El archivo de fuente supera los 20 MB",
    ),
    (
        "This is not a usable font: {e}",
        "Esta fuente no se puede usar: {e}",
    ),
    (
        "The font file name is not usable",
        "El nombre del archivo de fuente no es utilizable",
    ),
    (
        "Could not create the fonts folder",
        "No se pudo crear la carpeta de fuentes",
    ),
    (
        "You already have {MAX_FONTS} fonts. Remove one first",
        "Ya tienes {MAX_FONTS} fuentes. Elimina una primero",
    ),
    ("Could not store the font", "No se pudo guardar la fuente"),
    (
        "({ai}) is not a supported GS1 identifier",
        "({ai}) no es un identificador GS1 compatible",
    ),
    ("({ai}) must be digits only", "({ai}) solo admite dígitos"),
    (
        "({ai}) needs {len} digits{value}",
        "({ai}) necesita {len} dígitos{value}",
    ),
    (
        ", or {value} without the check digit",
        ", o {value} sin el dígito de control",
    ),
    (
        "({ai}) has a wrong check digit",
        "({ai}) tiene un dígito de control incorrecto",
    ),
    (
        "({ai}) must be a date as YYMMDD",
        "({ai}) debe ser una fecha AAMMDD",
    ),
    (
        "({ai}) needs 1 to {max} digits",
        "({ai}) necesita de 1 a {max} dígitos",
    ),
    (
        "({ai}) needs 1 to {max} characters",
        "({ai}) necesita de 1 a {max} caracteres",
    ),
    (
        "({ai}) accepts letters, digits, and symbols but no spaces or brackets",
        "({ai}) admite letras, dígitos y símbolos, pero no espacios ni paréntesis",
    ),
    (
        "Enter GS1 data such as (01)09506000134352(10)LOT7",
        "Introduce datos GS1 como (01)09506000134352(10)LOT7",
    ),
    (
        "GS1 data must look like (01)09506000134352(10)LOT7",
        "Los datos GS1 deben tener la forma (01)09506000134352(10)LOT7",
    ),
    ("A bracket is not closed", "Falta cerrar un paréntesis"),
    ("({ai}) appears twice", "({ai}) aparece dos veces"),
    (
        "In a GS1 Data Matrix, put the variable-length field (such as batch or serial) last",
        "En un GS1 Data Matrix, pon al final el campo de longitud variable (como lote o serie)",
    ),
    (
        "The extension digit is 0 to 9",
        "El dígito de extensión va de 0 a 9",
    ),
    (
        "The company prefix is 6 to 12 digits",
        "El prefijo de empresa tiene de 6 a 12 dígitos",
    ),
    (
        "The serial reference is digits only",
        "La referencia de serie solo admite dígitos",
    ),
    (
        "The serial reference can have at most {room} digits with this prefix",
        "La referencia de serie puede tener como máximo {room} dígitos con este prefijo",
    ),
    ("About {term}", "Acerca de {term}"),
    (
        "A little printing clarity",
        "Un poco de claridad sobre impresión",
    ),
    (
        "Plain-language explanations, all in one place.",
        "Explicaciones en lenguaje sencillo, todas en un solo lugar.",
    ),
    (
        "Search terms or explanations…",
        "Buscar términos o explicaciones…",
    ),
    (
        "Show all printing terms",
        "Mostrar todos los términos de impresión",
    ),
    ("No matching terms", "No hay términos coincidentes"),
    (
        "Try a word such as printer, image, or barcode, or clear the search.",
        "Prueba una palabra como impresora, imagen o código de barras, o borra la búsqueda.",
    ),
    (
        "Open in your browser: {url}",
        "Abrir en el navegador: {url}",
    ),
    ("Imported label", "Etiqueta importada"),
    (
        "History path has no folder",
        "La ruta del historial no tiene carpeta",
    ),
    ("No history folder", "No hay carpeta de historial"),
    (
        "Printer media dimensions are invalid",
        "Las dimensiones del papel de la impresora no son válidas",
    ),
    (
        "The output is too large at {dpi} DPI. Choose a lower resolution",
        "La salida es demasiado grande a {dpi} DPI. Elige una resolución menor",
    ),
    (
        "Invalid paper or scaling settings",
        "Ajustes de papel o de escala no válidos",
    ),
    (
        "Margins leave no printable area",
        "Los márgenes no dejan área imprimible",
    ),
    (
        "{width_mm} mm too wide and {height_mm} mm too tall",
        "{width_mm} mm de más a lo ancho y {height_mm} mm de más a lo alto",
    ),
    ("{width_mm} mm too wide", "{width_mm} mm de más a lo ancho"),
    ("{height_mm} mm too tall", "{height_mm} mm de más a lo alto"),
    (
        "Content is reduced to {value}% of its source size. Small text and barcode modules may become unreadable.",
        "El contenido se reduce al {value}% de su tamaño original. El texto pequeño y las barras pueden volverse ilegibles.",
    ),
    (
        "Source pixels are enlarged. Increasing resolution cannot recover missing barcode detail.",
        "Se amplían los píxeles originales. Subir la resolución no recupera el detalle perdido de los códigos.",
    ),
    (
        "Image physical size is estimated at 300 DPI. Verify dimensions when using Actual size.",
        "El tamaño físico de la imagen se estima a 300 DPI. Comprueba las dimensiones al usar Tamaño real.",
    ),
    (
        "Black-and-white thresholding is enabled. Inspect fine bars before printing.",
        "El umbral de blanco y negro está activado. Revisa las barras finas antes de imprimir.",
    ),
    ("Open Windows printer", "Abrir la impresora de Windows"),
    ("Query Windows printer", "Consultar la impresora de Windows"),
    (
        "Read Windows printer information",
        "Leer la información de la impresora de Windows",
    ),
    (
        "Enumerate Windows printers",
        "Enumerar las impresoras de Windows",
    ),
    (
        "Printer driver did not return print settings",
        "El controlador no devolvió los ajustes de impresión",
    ),
    (
        "Could not load printer settings",
        "No se pudieron cargar los ajustes de la impresora",
    ),
    (
        "Select a size advertised by the Windows printer",
        "Selecciona un tamaño ofrecido por la impresora de Windows",
    ),
    (
        "Selected printer resolution is no longer supported",
        "La resolución seleccionada ya no es compatible",
    ),
    (
        "Invalid printer resolution",
        "Resolución de impresora no válida",
    ),
    (
        "Printer driver rejected the print settings",
        "El controlador rechazó los ajustes de impresión",
    ),
    (
        "Create Windows printer device context",
        "Crear el contexto de dispositivo de la impresora de Windows",
    ),
    (
        "Printer driver did not report a usable resolution",
        "El controlador no indicó una resolución utilizable",
    ),
    (
        "Selected media is {width_mm} × {height_mm} mm, but the Windows driver configured {actual_w} × {actual_h} mm. Check the selected label size and driver paper setting.",
        "El papel seleccionado mide {width_mm} × {height_mm} mm, pero el controlador de Windows configuró {actual_w} × {actual_h} mm. Revisa el tamaño de etiqueta y el papel en el controlador.",
    ),
    (
        "Windows printer driver returned invalid printable-area metrics",
        "El controlador de Windows devolvió medidas de área imprimible no válidas",
    ),
    (
        "Printer driver changed the requested resolution",
        "El controlador cambió la resolución solicitada",
    ),
    (
        "Printer selection has changed. Refresh printers and try again.",
        "La impresora seleccionada ha cambiado. Actualiza las impresoras e inténtalo de nuevo.",
    ),
    (
        "Copies must be between 1 and 999",
        "Las copias deben estar entre 1 y 999",
    ),
    (
        "Printing blocked: content would be clipped",
        "Impresión bloqueada: el contenido quedaría cortado",
    ),
    (
        "Printing blocked: content extends {value} mm beyond printable width and {value2} mm beyond printable height (left {value3}, right {value4}, top {value5}, bottom {value6}). Reduce scale, move content inward, or choose media with a larger printable area.",
        "Impresión bloqueada: el contenido sobrepasa en {value} mm el ancho imprimible y en {value2} mm el alto imprimible (izquierda {value3}, derecha {value4}, arriba {value5}, abajo {value6}). Reduce la escala, mueve el contenido hacia dentro o elige un papel con mayor área imprimible.",
    ),
    (
        "Start Windows print job",
        "Iniciar el trabajo de impresión de Windows",
    ),
    ("Start label page", "Iniciar la página de la etiqueta"),
    (
        "Send label raster to printer driver",
        "Enviar la imagen de la etiqueta al controlador",
    ),
    ("Finish label page", "Finalizar la página de la etiqueta"),
    (
        "Submit Windows print job",
        "Enviar el trabajo de impresión de Windows",
    ),
    (
        "Job {id} submitted to the Windows print queue",
        "Trabajo {id} enviado a la cola de impresión de Windows",
    ),
    ("Offline", "Sin conexión"),
    ("Paused", "En pausa"),
    ("Out of paper", "Sin papel"),
    ("Paper jam", "Atasco de papel"),
    ("Printer error", "Error de impresora"),
    ("Available", "Disponible"),
    (
        "{printer}: {state}\nPending jobs: {cJobs}",
        "{printer}: {state}\nTrabajos pendientes: {cJobs}",
    ),
    (
        "Start raw {name} print job",
        "Iniciar el trabajo de impresión {name} sin procesar",
    ),
    (
        "Start raw {name} label",
        "Iniciar la etiqueta {name} sin procesar",
    ),
    (
        "Write raw {name} label",
        "Escribir la etiqueta {name} sin procesar",
    ),
    (
        "Printer accepted only {written} of {len} {name} bytes",
        "La impresora solo aceptó {written} de {len} bytes {name}",
    ),
    (
        "Finish raw {name} label",
        "Finalizar la etiqueta {name} sin procesar",
    ),
    (
        "Submit raw {name} job",
        "Enviar el trabajo {name} sin procesar",
    ),
    (
        "{copies} {name} copies submitted in job {id}",
        "{copies} copias {name} enviadas en el trabajo {id}",
    ),
    (
        "Output is {width} × {height} mm; printer media is {w} × {h} mm. Choose matching media or change the output dimensions.",
        "La salida mide {width} × {height} mm; el papel de la impresora, {w} × {h} mm. Elige un papel que coincida o cambia las dimensiones de salida.",
    ),
    ("Select media", "Seleccionar papel"),
    (
        "Custom — match output dimensions",
        "Personalizado — igual a las dimensiones de salida",
    ),
    (
        "{code} — driver-defined size",
        "{code} — tamaño definido por el controlador",
    ),
    (
        "The selected printer does not support custom media",
        "La impresora seleccionada no admite papel personalizado",
    ),
    (
        "Custom media dimensions are invalid",
        "Las dimensiones del papel personalizado no son válidas",
    ),
    (
        "The printer did not report dimensions for the selected media",
        "La impresora no indicó las dimensiones del papel seleccionado",
    ),
    (
        "{program} failed. Check that CUPS is running and its client utilities are installed.",
        "{program} falló. Comprueba que CUPS esté en marcha y sus utilidades de cliente instaladas.",
    ),
    (
        "Printing is not connected. In a terminal run: sudo snap connect thermalprint:cups cups:cups (install the cups Snap first if needed)",
        "La impresión no está conectada. Ejecuta en un terminal: sudo snap connect thermalprint:cups cups:cups (instala antes el Snap cups si hace falta)",
    ),
    (
        "This printer queue is paused or offline in CUPS",
        "Esta cola de impresora está en pausa o sin conexión en CUPS",
    ),
    (
        "This printer did not answer. It may be off or disconnected",
        "Esta impresora no respondió. Puede estar apagada o desconectada",
    ),
    (
        "Select an advertised printer media size. If the driver exposes no media, configure a label queue in CUPS first.",
        "Selecciona un tamaño ofrecido por la impresora. Si el controlador no ofrece ninguno, configura antes una cola de etiquetas en CUPS.",
    ),
    ("CUPS did not accept the job", "CUPS no aceptó el trabajo"),
    (
        "CUPS rejected the job: {value}",
        "CUPS rechazó el trabajo: {value}",
    ),
    ("Job submitted to CUPS", "Trabajo enviado a CUPS"),
    (
        "No pending jobs. This does not confirm physical delivery.",
        "No hay trabajos pendientes. Esto no confirma la entrega física.",
    ),
    (
        "Printer selection changed",
        "La impresora seleccionada ha cambiado",
    ),
    (
        "CUPS rejected raw {name}: {value}",
        "CUPS rechazó {name} sin procesar: {value}",
    ),
    (
        "{copies} {name} copies submitted. Last job: {last}",
        "{copies} copias {name} enviadas. Último trabajo: {last}",
    ),
    ("Could not start {program}", "No se pudo iniciar {program}"),
    (
        "{program} did not answer within {value} seconds",
        "{program} no respondió en {value} segundos",
    ),
    (
        "Enter a phone number with digits only, such as +1 555 0100",
        "Introduce un número de teléfono solo con dígitos, como +1 555 0100",
    ),
    (
        "Enter a web address without spaces",
        "Introduce una dirección web sin espacios",
    ),
    (
        "Only http and https addresses are supported",
        "Solo se admiten direcciones http y https",
    ),
    ("Enter the network name", "Introduce el nombre de la red"),
    (
        "Enter the password, or choose an open network",
        "Introduce la contraseña o elige una red abierta",
    ),
    (
        "Enter a name for the contact card",
        "Introduce un nombre para la tarjeta de contacto",
    ),
    (
        "The email address does not look right",
        "La dirección de correo no parece correcta",
    ),
    (
        "Enter a valid email address",
        "Introduce una dirección de correo válida",
    ),
    (
        "Could not create the recovery folder",
        "No se pudo crear la carpeta de recuperación",
    ),
    (
        "Could not store the recovery copy",
        "No se pudo guardar la copia de recuperación",
    ),
    (
        "The sheet settings are not valid numbers",
        "Los ajustes de la hoja no son números válidos",
    ),
    (
        "The paper size is not valid",
        "El tamaño de papel no es válido",
    ),
    (
        "Use 1 to 50 columns and rows",
        "Usa de 1 a 50 columnas y filas",
    ),
    (
        "{columns}×{rows} labels of {label_w} × {label_h} mm do not fit on a {pw} × {ph} mm page with these margins",
        "{columns}×{rows} etiquetas de {label_w} × {label_h} mm no caben en una página de {pw} × {ph} mm con estos márgenes",
    ),
    (
        "There are no labels to place",
        "No hay etiquetas que colocar",
    ),
    (
        "Every label on a sheet must have the same size",
        "Todas las etiquetas de una hoja deben tener el mismo tamaño",
    ),
    (
        "The sheet is too large at {dpi} DPI. Choose a lower resolution",
        "La hoja es demasiado grande a {dpi} DPI. Elige una resolución menor",
    ),
    (
        "Could not create the logos folder",
        "No se pudo crear la carpeta de logotipos",
    ),
    (
        "You already have {MAX_LOGOS} saved logos. Remove one first",
        "Ya tienes {MAX_LOGOS} logotipos guardados. Elimina uno primero",
    ),
    (
        "That file is not one of your logos",
        "Ese archivo no es uno de tus logotipos",
    ),
    (
        "Could not remove the logo",
        "No se pudo eliminar el logotipo",
    ),
    (
        "Resolve clipping before TSPL output",
        "Corrige el recorte de contenido antes de generar TSPL",
    ),
    (
        "Design and prepare thermal labels for Windows 11.",
        "Diseña y prepara etiquetas térmicas para Windows 11.",
    ),
    (
        "Copy ThermalPrint version information",
        "Copiar la información de versión de ThermalPrint",
    ),
    (
        "{title}. {subtitle}. Opens in your browser",
        "{title}. {subtitle}. Se abre en el navegador",
    ),
    (
        "Label with an object near the edge",
        "Etiqueta con un objeto cerca del borde",
    ),
    ("TOO CLOSE TO THE EDGE", "MUY CERCA DEL BORDE"),
    (
        "Label with a safe margin",
        "Etiqueta con margen de seguridad",
    ),
    ("NEAR THE EDGE", "CERCA DEL BORDE"),
    ("Photo label", "Etiqueta con foto"),
    ("Scan to track", "Escanea para rastrear"),
    ("Demo thermal printer", "Impresora térmica de muestra"),
    ("Office inkjet", "Impresora de oficina"),
    ("Square 4 × 4", "Cuadrada 4 × 4"),
    ("Legal paper", "Papel Legal"),
    (
        "Demo thermal printer · example queue",
        "Impresora térmica de muestra · cola de ejemplo",
    ),
    (
        "Northline · shipping label",
        "Northline · etiqueta de envío",
    ),
    (
        "SMALL BATCH GOODS / ORDER TP-1048",
        "PRODUCCIÓN ARTESANAL / PEDIDO TP-1048",
    ),
    (
        "FROM\nNorthline Studio\n42 Demo Lane\nExample City, CA 00000",
        "DE\nNorthline Studio\nCalle de Muestra 42\n00000 Ciudad Ejemplo",
    ),
    ("SHIP TO", "ENVIAR A"),
    (
        "Alex Morgan\n123 Example Street\nSample City, CA 00000",
        "Alex Moreno\nCalle Ejemplo 123\n00000 Villa Muestra",
    ),
    (
        "DEMO LABEL / NOT POSTAGE",
        "ETIQUETA DE MUESTRA / SIN FRANQUEO",
    ),
    ("Fragile carton", "Caja frágil"),
    (
        "Handle with care · this side up · order TP-1048",
        "Manipular con cuidado · este lado arriba · pedido TP-1048",
    ),
    ("Customer label", "Etiqueta de cliente"),
    ("Ship to: ${Name}", "Enviar a: ${Name}"),
    ("Shelf tag", "Rótulo de estante"),
    ("Close window", "Cerrar ventana"),
    ("Restore window", "Restaurar ventana"),
    ("Maximize window", "Maximizar ventana"),
    ("Minimize window", "Minimizar ventana"),
    (
        "Background printing needs a tray icon: {error}",
        "La impresión en segundo plano necesita un icono en la bandeja: {error}",
    ),
    (
        "The desktop status tray is not ready.",
        "La bandeja de estado del escritorio no está lista.",
    ),
    (
        "Cannot create a tray icon. Enable your desktop's tray support and try again: {error}",
        "No se puede crear el icono de la bandeja. Activa la compatibilidad con bandeja del escritorio e inténtalo de nuevo: {error}",
    ),
    (
        "Cannot disable startup: {error}",
        "No se puede desactivar el inicio automático: {error}",
    ),
    (
        "Cannot update startup: {error}",
        "No se puede actualizar el inicio automático: {error}",
    ),
    (
        "Duplicate protection cleared",
        "Protección contra duplicados borrada",
    ),
    ("Driver code: {m}", "Código del controlador: {m}"),
    (
        "{printer} · {copies} copies · {width_mm} × {height_mm} mm · {dpi} DPI · {media}",
        "{printer} · {copies} copias · {width_mm} × {height_mm} mm · {dpi} DPI · {media}",
    ),
    (
        "The recorded printer is unavailable. Open the label and choose a printer.",
        "La impresora registrada no está disponible. Abre la etiqueta y elige una impresora.",
    ),
    ("Reprinting label…", "Reimprimiendo etiqueta…"),
    (
        "Open this saved design for review before sending raw {value} again.",
        "Abre este diseño guardado para revisarlo antes de volver a enviar {value} sin procesar.",
    ),
    (
        "Saved design is unavailable",
        "El diseño guardado no está disponible",
    ),
    (
        "The saved design changed. Open it for review before printing.",
        "El diseño guardado cambió. Ábrelo para revisarlo antes de imprimir.",
    ),
    (
        "Source label is unavailable",
        "La etiqueta original no está disponible",
    ),
    (
        "The source label changed. Open it for review before printing.",
        "La etiqueta original cambió. Ábrela para revisarla antes de imprimir.",
    ),
    (
        "Ready · Your documents stay on this computer",
        "Listo · Tus documentos no salen de este equipo",
    ),
    (
        "Processing failed unexpectedly. Try another document.",
        "El procesamiento falló de forma inesperada. Prueba con otro documento.",
    ),
    (
        "Could not read the printer list",
        "No se pudo leer la lista de impresoras",
    ),
    (
        "Rendering document at 300 DPI…",
        "Renderizando documento a 300 DPI…",
    ),
    ("Choose shipping labels…", "Elige etiquetas de envío…"),
    ("Labels", "Etiquetas"),
    (
        "Watch folder is off · {error}",
        "Carpeta vigilada desactivada · {error}",
    ),
    (
        "The watch folder is readable again",
        "La carpeta vigilada vuelve a ser legible",
    ),
    (
        "{while_closed} label(s) saved while ThermalPrint was closed were added from the watch folder and will print automatically. Press Cancel or Pause auto-print to stop them.",
        "{while_closed} etiqueta(s) guardadas con ThermalPrint cerrado se añadieron desde la carpeta vigilada y se imprimirán automáticamente. Pulsa Cancelar o Pausar impresión automática para detenerlas.",
    ),
    (
        "{while_closed} label(s) saved while ThermalPrint was closed were added from the watch folder.",
        "{while_closed} etiqueta(s) guardadas con ThermalPrint cerrado se añadieron desde la carpeta vigilada.",
    ),
    (
        "{count} new label(s) from the watch folder are waiting in Import & Convert",
        "{count} etiqueta(s) nuevas de la carpeta vigilada esperan en Importar y convertir",
    ),
    (
        "Cannot read the watch folder, still trying · {error}",
        "No se puede leer la carpeta vigilada, se sigue intentando · {error}",
    ),
    (
        "Select printer media",
        "Selecciona el papel de la impresora",
    ),
    (
        "Review every queued label before printing all",
        "Revisa todas las etiquetas de la cola antes de imprimirlas todas",
    ),
    (
        "Submitting labels to CUPS in order…",
        "Enviando etiquetas a CUPS en orden…",
    ),
    (
        "Submitting labels to Windows in order…",
        "Enviando etiquetas a Windows en orden…",
    ),
    (
        "All labels submitted to CUPS in order",
        "Todas las etiquetas se enviaron a CUPS en orden",
    ),
    (
        "All labels submitted to Windows in order",
        "Todas las etiquetas se enviaron a Windows en orden",
    ),
    (
        "{count} label(s) failed and stayed in the queue · first, label {value}: {e}",
        "{count} etiqueta(s) fallaron y siguen en la cola · primera, etiqueta {value}: {e}",
    ),
    (
        "Stopped at label {value}: {e}",
        "Detenido en la etiqueta {value}: {e}",
    ),
    ("Preparing label…", "Preparando etiqueta…"),
    (
        "Printer switched to {name} for labels from the watch folder",
        "Impresora cambiada a {name} para las etiquetas de la carpeta vigilada",
    ),
    (
        "Label {value} of {count} ready for review",
        "Etiqueta {value} de {count} lista para revisar",
    ),
    (
        "Printed automatically · {name} · {detail}",
        "Impresa automáticamente · {name} · {detail}",
    ),
    (
        "Printed automatically: {name}",
        "Impresa automáticamente: {name}",
    ),
    (
        "Adjust layout to resolve clipping",
        "Ajusta el diseño para evitar el recorte",
    ),
    (
        "Label ready · Inspect barcode detail before printing",
        "Etiqueta lista · Revisa el detalle de los códigos antes de imprimir",
    ),
    (
        "Could not list printers: {e}",
        "No se pudieron listar las impresoras: {e}",
    ),
    (
        "No printers found. Add a label printer in your system settings; export is available.",
        "No se encontraron impresoras. Añade una impresora de etiquetas en los ajustes del sistema; puedes exportar.",
    ),
    ("CUPS printers refreshed", "Impresoras CUPS actualizadas"),
    (
        "Windows printers refreshed",
        "Impresoras de Windows actualizadas",
    ),
    (
        "{detail} · {submitted}/{total} submitted",
        "{detail} · {submitted}/{total} enviadas",
    ),
    ("Ready", "Listo"),
    (
        "Could not save preferences: {e}",
        "No se pudieron guardar las preferencias: {e}",
    ),
    ("Select a CUPS printer", "Selecciona una impresora CUPS"),
    (
        "Select a Windows printer",
        "Selecciona una impresora de Windows",
    ),
    ("Submitting to CUPS…", "Enviando a CUPS…"),
    ("Submitting to Windows…", "Enviando a Windows…"),
    (
        "Submitted · {submitted}. Use Job status to check the queue.",
        "Enviado · {submitted}. Usa Estado del trabajo para revisar la cola.",
    ),
    (
        "Cannot update print history: {error}",
        "No se puede actualizar el historial de impresión: {error}",
    ),
    (
        "Printed, but could not move a label to Processed · {e}",
        "Impresa, pero no se pudo mover una etiqueta a Processed · {e}",
    ),
    (
        "{count} label(s) moved to {value}",
        "{count} etiqueta(s) movidas a {value}",
    ),
    (
        "no printer is selected",
        "no hay ninguna impresora seleccionada",
    ),
    (
        "the selected printer is not available",
        "la impresora seleccionada no está disponible",
    ),
    (
        "no printer media is selected",
        "no hay ningún papel seleccionado",
    ),
    (
        "Automatic printing is paused, so {name} was not printed.",
        "La impresión automática está en pausa, así que {name} no se imprimió.",
    ),
    (
        "{name} was not printed automatically · {reason}",
        "{name} no se imprimió automáticamente · {reason}",
    ),
    (
        "Cannot check duplicate labels: {e}",
        "No se pueden comprobar etiquetas duplicadas: {e}",
    ),
    (
        "{name} matches a label already submitted or awaiting review. Use Print manually for another copy.",
        "{name} coincide con una etiqueta ya enviada o pendiente de revisión. Usa la impresión manual para otra copia.",
    ),
    (
        "Automatic printing is limited to {per_minute} labels per minute; the rest are waiting.",
        "La impresión automática está limitada a {per_minute} etiquetas por minuto; las demás esperan.",
    ),
    (
        "Printing {name} automatically…",
        "Imprimiendo {name} automáticamente…",
    ),
    (
        "The label changed during its countdown. Review it before printing.",
        "La etiqueta cambió durante la cuenta atrás. Revísala antes de imprimir.",
    ),
    (
        "Automatic printing paused · {reason}",
        "Impresión automática en pausa · {reason}",
    ),
    (
        "Automatic printing is paused · {reason}",
        "La impresión automática está en pausa · {reason}",
    ),
    (
        "Automatic printing is paused. {waiting} waiting label(s) stay in the queue.",
        "La impresión automática está en pausa. {waiting} etiqueta(s) en espera siguen en la cola.",
    ),
    (
        "Automatic printing is paused.",
        "La impresión automática está en pausa.",
    ),
    (
        "Automatic printing resumed.",
        "Impresión automática reanudada.",
    ),
    (
        "Nothing to undo: the files were already moved or replaced",
        "Nada que deshacer: los archivos ya se movieron o reemplazaron",
    ),
    (
        "{count} label(s) moved back to the watch folder and added to the queue",
        "{count} etiqueta(s) devueltas a la carpeta vigilada y añadidas a la cola",
    ),
    (
        "Submitting alignment test…",
        "Enviando prueba de alineación…",
    ),
    (
        "Alignment test submitted · {value}",
        "Prueba de alineación enviada · {value}",
    ),
    ("Exporting label…", "Exportando etiqueta…"),
    (
        "{count} label(s) were still in the queue when you last closed the app.",
        "{count} etiqueta(s) seguían en la cola cuando cerraste la aplicación.",
    ),
    (
        "That label is no longer available. Add the file again with Add labels…",
        "Esa etiqueta ya no está disponible. Vuelve a añadir el archivo con Añadir etiquetas…",
    ),
    (
        "Open a past label to review it. Nothing prints until you press Print.",
        "Abre una etiqueta anterior para revisarla. Nada se imprime hasta que pulses Imprimir.",
    ),
    ("Driver default", "Predeterminada del controlador"),
    (
        "Check Windows print queue status",
        "Comprobar el estado de la cola de Windows",
    ),
    ("Checking CUPS queue…", "Comprobando la cola de CUPS…"),
    (
        "Checking Windows print queue…",
        "Comprobando la cola de Windows…",
    ),
    (
        "Windows accepted the job. Check the printed label and scan its barcode.",
        "Windows aceptó el trabajo. Revisa la etiqueta impresa y escanea su código.",
    ),
    (
        "Label {value} of {count}: {name}",
        "Etiqueta {value} de {count}: {name}",
    ),
    ("Review", "Por revisar"),
    ("Region {value}", "Región {value}"),
    (
        "Queue all {count} detected regions",
        "Poner en cola las {count} regiones detectadas",
    ),
    (
        "Review each detected region before printing all",
        "Revisa cada región detectada antes de imprimirlas todas",
    ),
    (
        "Refresh available Windows printers",
        "Actualizar las impresoras de Windows disponibles",
    ),
    (
        "{value}: {copies} × {width_mm} × {height_mm} mm · {printer} · {dpi} dpi",
        "{value}: {copies} × {width_mm} × {height_mm} mm · {printer} · {dpi} dpi",
    ),
    (
        "Check jobs submitted to the selected Windows printer",
        "Comprobar los trabajos enviados a la impresora de Windows seleccionada",
    ),
    (
        "Automatic print cancelled. The label stays in the queue.",
        "Impresión automática cancelada. La etiqueta sigue en la cola.",
    ),
    (
        "Could not create the templates folder",
        "No se pudo crear la carpeta de plantillas",
    ),
    (
        "You already have {MAX_TEMPLATES} templates. Remove one first",
        "Ya tienes {MAX_TEMPLATES} plantillas. Elimina una primero",
    ),
    (
        "That file is not one of your templates",
        "Ese archivo no es una de tus plantillas",
    ),
    (
        "Could not remove the template",
        "No se pudo eliminar la plantilla",
    ),
    ("Cannot read {value}", "No se puede leer {value}"),
    ("Cannot create {value}", "No se puede crear {value}"),
    (
        "Cannot move {value} to {value2}",
        "No se puede mover {value} a {value2}",
    ),
    (
        "Cannot move {value} back to {value2}",
        "No se puede devolver {value} a {value2}",
    ),
    (
        "The Snap can read your home folder only. For folders on other drives, run: sudo snap connect thermalprint:removable-media",
        "El Snap solo puede leer tu carpeta personal. Para carpetas en otras unidades, ejecuta: sudo snap connect thermalprint:removable-media",
    ),
    (
        "The Snap cannot read hidden folders. Choose a folder such as Downloads.",
        "El Snap no puede leer carpetas ocultas. Elige una carpeta como Descargas.",
    ),
    ("{value} is not a folder", "{value} no es una carpeta"),
    (
        "Resolve clipping before ZPL output",
        "Corrige el recorte de contenido antes de generar ZPL",
    ),
    ("Start with an empty canvas", "Empieza con un lienzo vacío"),
    (
        "Custom shipment address layout",
        "Diseño propio de dirección de envío",
    ),
    ("Compact sender details", "Datos compactos del remitente"),
    (
        "Product name and Code 128",
        "Nombre del producto y Code 128",
    ),
    ("Item and stock code", "Artículo y código de inventario"),
    ("Scannable URL or text", "URL o texto escaneable"),
    ("Asset name and code", "Nombre y código del equipo"),
    ("Large location text", "Texto grande de ubicación"),
    ("Product and price", "Producto y precio"),
    ("Large centered name", "Nombre grande centrado"),
    ("Handling warning", "Advertencia de manipulación"),
    (
        "Windows manages printers, drivers, and queued jobs. After submitting a job, check the physical output.",
        "Windows administra impresoras, controladores y trabajos en cola. Tras enviar un trabajo, revisa la salida física.",
    ),
    (
        "Common UNIX Printing System: the printing service on Linux and macOS. It manages printers, drivers, and queued jobs. Accepted by CUPS means the job was submitted, not that paper has printed.",
        "Common UNIX Printing System: el servicio de impresión de Linux y macOS. Administra impresoras, controladores y trabajos en cola. Que CUPS acepte un trabajo significa que se envió, no que el papel se haya impreso.",
    ),
    (
        "Dots per inch: the resolution used to render or print a label. Match your printer’s supported resolution for sharp text and barcodes.",
        "Puntos por pulgada: la resolución usada para generar o imprimir una etiqueta. Usa la resolución de tu impresora para que texto y códigos salgan nítidos.",
    ),
    (
        "Portable Document Format: a document format that preserves page size and layout, useful for sharing and printing labels.",
        "Portable Document Format: un formato que conserva el tamaño y la maquetación de la página, útil para compartir e imprimir etiquetas.",
    ),
    (
        "Portable Network Graphics: a lossless image format that preserves sharp text and barcode edges.",
        "Portable Network Graphics: un formato de imagen sin pérdida que conserva nítidos el texto y los bordes de los códigos.",
    ),
    (
        "Scalable Vector Graphics: an image format that keeps shapes and text sharp when resized.",
        "Scalable Vector Graphics: un formato de imagen que mantiene nítidas las formas y el texto al cambiar de tamaño.",
    ),
    (
        "Zebra Programming Language: printer commands for compatible label printers. Raw ZPL bypasses normal driver processing and requires a compatible printer and queue.",
        "Zebra Programming Language: órdenes para impresoras de etiquetas compatibles. El ZPL sin procesar omite el controlador habitual y requiere impresora y cola compatibles.",
    ),
    (
        "Quick Response code: a square barcode that can store a web address or text and be scanned with a phone or compatible scanner.",
        "Código Quick Response: un código cuadrado que puede guardar una dirección web o texto y leerse con un móvil o un lector compatible.",
    ),
    (
        "European Article Number: a retail product barcode standard. EAN-13 uses 13 digits, including a check digit.",
        "European Article Number: un estándar de códigos de barras para el comercio. EAN-13 usa 13 dígitos, incluido el de control.",
    ),
    (
        "Universal Product Code: a retail product barcode standard. UPC-A uses 12 digits, including a check digit.",
        "Universal Product Code: un estándar de códigos de barras para el comercio. UPC-A usa 12 dígitos, incluido el de control.",
    ),
    (
        "Stock keeping unit: your own identifier for a product or inventory item.",
        "Stock keeping unit: tu propio identificador para un producto o artículo de inventario.",
    ),
    (
        "A compressed photo format. Compression can blur barcode edges; prefer PDF or PNG when available.",
        "Un formato de foto comprimido. La compresión puede difuminar los bordes de los códigos; usa PDF o PNG si es posible.",
    ),
    (
        "Tagged Image File Format: an image format often used for scanned documents.",
        "Tagged Image File Format: un formato de imagen usado a menudo para documentos escaneados.",
    ),
    (
        "Bitmap: a raster image format that stores an image as pixels.",
        "Mapa de bits: un formato de imagen que guarda la imagen como píxeles.",
    ),
    (
        "An image format that supports compressed pictures. Lossy compression can soften fine barcode detail.",
        "Un formato de imagen con compresión. La compresión con pérdida puede suavizar los detalles finos de los códigos.",
    ),
    ("Windows print queue", "Cola de impresión de Windows"),
    ("Printers & quality", "Impresoras y calidad"),
    ("Documents & images", "Documentos e imágenes"),
    ("Barcodes & inventory", "Códigos e inventario"),
    ("Add Rectangle", "Añadir rectángulo"),
    ("Add Ellipse", "Añadir elipse"),
    ("Add Line", "Añadir línea"),
    ("Add Horizontal divider", "Añadir separador horizontal"),
    ("Add Vertical divider", "Añadir separador vertical"),
    ("Add text", "Añadir texto"),
    ("Add address", "Añadir dirección"),
    ("Add Code 128", "Añadir Code 128"),
    ("Add QR code", "Añadir código QR"),
    ("Add image / logo...", "Añadir imagen o logotipo..."),
    (
        "Choose a label template",
        "Elegir una plantilla de etiqueta",
    ),
    ("numbers", "números"),
    ("row", "fila"),
    ("label", "etiqueta"),
    (
        "Content is {exceeds} for the printable area. Printing is blocked. Use Fit, rotate, reduce scale, or choose larger paper.",
        "El contenido sobrepasa el área imprimible: {exceeds}. La impresión está bloqueada. Usa Ajustar, gira, reduce la escala o elige un papel más grande.",
    ),
    ("Printed with ThermalPrint", "Impreso con ThermalPrint"),
    ("Round label (die cut)", "Etiqueta redonda (troquelada)"),
    (
        "Round stickers such as 2 in circle thermal labels: the label is the largest circle inside the canvas, the canvas becomes square, and everything outside the circle prints white.",
        "Pegatinas redondas como las etiquetas térmicas circulares de 2 pulgadas: la etiqueta es el círculo más grande dentro del lienzo, el lienzo pasa a ser cuadrado y todo lo que queda fuera del círculo se imprime en blanco.",
    ),
    (
        "Round label: the circle is the printed area",
        "Etiqueta redonda: el círculo es el área impresa",
    ),
    (
        "These objects reach outside the round label and will print white:",
        "Estos objetos salen de la etiqueta redonda y se imprimirán en blanco:",
    ),
    ("Diameter", "Diámetro"),
    (
        "Label diameter in millimeters",
        "Diámetro de la etiqueta en milímetros",
    ),
    ("Common sizes", "Tamaños comunes"),
    ("Round 2 in", "Redonda de 2 pulgadas"),
    (
        "Round product sticker with a QR code",
        "Pegatina redonda de producto con código QR",
    ),
    ("Curve text along an arc", "Curvar el texto en un arco"),
    (
        "Set the letters on a circle, as on the rim of a round label",
        "Coloca las letras sobre un círculo, como en el borde de una etiqueta redonda",
    ),
    ("Radius", "Radio"),
    ("Radius in millimeters", "Radio en milímetros"),
    ("From", "Desde"),
    ("Start angle in degrees", "Ángulo inicial en grados"),
    ("To", "Hasta"),
    ("End angle in degrees", "Ángulo final en grados"),
    (
        "Angles run clockwise from the top. The text is centered between From and To and shrinks if it does not fit.",
        "Los ángulos avanzan en sentido horario desde arriba. El texto se centra entre Desde y Hasta y se reduce si no cabe.",
    ),
    ("Invalid curve radius", "Radio de curva no válido"),
    ("Invalid curve angle", "Ángulo de curva no válido"),
    (
        "The curve needs an arc of at least 1 degree",
        "La curva necesita un arco de al menos 1 grado",
    ),
    (
        "The curve radius is too small to print at this resolution",
        "El radio de la curva es demasiado pequeño para imprimir a esta resolución",
    ),
    ("Round rim text", "Texto en el borde"),
    (
        "Round sticker with lettering along the rim",
        "Pegatina redonda con texto en el borde",
    ),
    (
        "Alignment, wrapping, shrink to fit, and italic do not apply to curved text.",
        "La alineación, el ajuste de línea, la reducción para encajar y la cursiva no se aplican al texto curvo.",
    ),
    (
        "Copies of this label to print",
        "Copias de esta etiqueta para imprimir",
    ),
    (
        "How many copies of this label to print. Labels printed automatically always print one copy.",
        "Cuántas copias de esta etiqueta imprimir. Las etiquetas que se imprimen automáticamente siempre imprimen una copia.",
    ),
    ("Labels & design", "Etiquetas y diseño"),
    ("Curved text", "Texto curvo"),
    (
        "Text set on a circle: a radius and start and end angles place the letters along an arc, as around the rim of a round label.",
        "Texto sobre un círculo: un radio y ángulos inicial y final colocan las letras en un arco, como en el borde de una etiqueta redonda.",
    ),
    (
        "Batch print from a spreadsheet",
        "Imprimir por lotes desde una hoja de cálculo",
    ),
    (
        "Batch print from a spreadsheet…",
        "Imprimir por lotes desde una hoja de cálculo…",
    ),
    ("Choose spreadsheet…", "Elegir hoja de cálculo…"),
    ("Spreadsheets", "Hojas de cálculo"),
    ("Sheet", "Hoja"),
    (
        "Open an Excel or LibreOffice workbook, or a CSV file. The first row names the columns. Column names are not case-sensitive; ${serial} counts up from the design's serial number.",
        "Abre un libro de Excel o LibreOffice, o un archivo CSV. La primera fila nombra las columnas. Los nombres de columna no distinguen mayúsculas; ${serial} cuenta a partir del número de serie del diseño.",
    ),
    (
        "The workbook has no worksheets",
        "El libro no tiene hojas de cálculo",
    ),
    (
        "This is not an Excel or LibreOffice workbook, or it is damaged or protected with a password",
        "No es un libro de Excel o LibreOffice, o está dañado o protegido con contraseña",
    ),
    (
        "Could not read the sheet {sheet}: {error}",
        "No se pudo leer la hoja {sheet}: {error}",
    ),
    (
        "Continue numbering after each print",
        "Continuar la numeración después de cada impresión",
    ),
    (
        "After printing, ${serial} moves past the last number printed, so the next print starts where this one ended. A saved design is updated by itself when it has no other changes.",
        "Después de imprimir, ${serial} pasa del último número impreso, así que la siguiente impresión empieza donde terminó esta. Un diseño guardado se actualiza solo cuando no tiene otros cambios.",
    ),
    (
        "Afterwards the design continues at {value}.",
        "Después, el diseño continúa en {value}.",
    ),
    (
        "Next serial number: {value}",
        "Siguiente número de serie: {value}",
    ),
    ("Gap between columns", "Espacio entre columnas"),
    (
        "Gap between columns in millimeters",
        "Espacio entre columnas en milímetros",
    ),
    ("Gap between rows", "Espacio entre filas"),
    (
        "Gap between rows in millimeters",
        "Espacio entre filas en milímetros",
    ),
    ("Find by product number…", "Buscar por número de producto…"),
    (
        "For example 30252, DK-1201, or 5160",
        "Por ejemplo 30252, DK-1201 o 5160",
    ),
    ("Search label stock", "Buscar etiquetas"),
    (
        "No stock matches. Type the size into Width and Height instead.",
        "Ninguna etiqueta coincide. Escribe el tamaño en Ancho y Alto.",
    ),
    (
        "Set the label size from the product number on the box of DYMO, Brother, Avery, and common thermal labels",
        "Define el tamaño de la etiqueta con el número de producto de la caja de etiquetas DYMO, Brother, Avery y térmicas comunes",
    ),
    (
        "Label size set for {stock}: {size}",
        "Tamaño de etiqueta para {stock}: {size}",
    ),
    (
        "{stock}: {count} labels on a sheet. Use Print on a sheet to print them.",
        "{stock}: {count} etiquetas por hoja. Usa Imprimir en una hoja para imprimirlas.",
    ),
    ("Large address", "Dirección grande"),
    ("Shipping", "Envío"),
    ("Multi-purpose", "Multiuso"),
    ("File folder", "Carpeta de archivo"),
    ("Name badge", "Credencial"),
    ("Square", "Cuadrada"),
    ("Round", "Redonda"),
    ("Continuous roll", "Rollo continuo"),
    ("Barcode and product", "Código de barras y producto"),
    ("Full sheet", "Hoja completa"),
    (
        "The ZPL file is larger than 16 MB",
        "El archivo ZPL ocupa más de 16 MB",
    ),
    (
        "The ZPL file has no labels",
        "El archivo ZPL no tiene etiquetas",
    ),
    (
        "The ZPL file uses the graphic {name}, which it never stores",
        "El archivo ZPL usa el gráfico {name}, que nunca guarda",
    ),
    (
        "This ZPL label uses a barcode type ThermalPrint cannot draw yet (^{name}). Print it from the carrier's PDF instead.",
        "Esta etiqueta ZPL usa un tipo de código de barras que ThermalPrint aún no puede dibujar (^{name}). Imprímela desde el PDF del transportista.",
    ),
    (
        "This ZPL file uses stored formats (^DF and ^XF), which ThermalPrint cannot open. Save the label from the carrier as a finished label instead.",
        "Este archivo ZPL usa formatos guardados (^DF y ^XF), que ThermalPrint no puede abrir. Guarda la etiqueta del transportista como etiqueta terminada.",
    ),
    (
        "A barcode in the ZPL file cannot be drawn: {error}",
        "No se puede dibujar un código de barras del archivo ZPL: {error}",
    ),
    (
        "A graphic in the ZPL file has no size",
        "Un gráfico del archivo ZPL no tiene tamaño",
    ),
    (
        "A graphic in the ZPL file is damaged",
        "Un gráfico del archivo ZPL está dañado",
    ),
    (
        "A MaxiCode in the ZPL file is missing its postal code, country, or service class",
        "A un MaxiCode del archivo ZPL le falta el código postal, el país o la clase de servicio",
    ),
    (
        "MaxiCode cannot encode the character {value}",
        "MaxiCode no puede codificar el carácter {value}",
    ),
    (
        "MaxiCode country and service class have three digits",
        "El país y la clase de servicio de MaxiCode tienen tres dígitos",
    ),
    (
        "MaxiCode modes 2 and 3 need a postal code, country, and service class",
        "Los modos 2 y 3 de MaxiCode necesitan código postal, país y clase de servicio",
    ),
    (
        "The MaxiCode message is too long for one symbol",
        "El mensaje MaxiCode es demasiado largo para un símbolo",
    ),
    (
        "The MaxiCode postal code has a character it cannot carry",
        "El código postal MaxiCode tiene un carácter que no admite",
    ),
    ("Arrange", "Organizar"),
    ("Content", "Contenido"),
    ("Flip", "Voltear"),
    ("More below", "Más abajo"),
    ("No printer", "Sin impresora"),
    ("Open…", "Abrir…"),
    ("Position and size", "Posición y tamaño"),
    ("Print all options", "Opciones de Imprimir todo"),
    ("Print this label", "Imprimir esta etiqueta"),
    ("Tools", "Herramientas"),
    ("Horizontally", "Horizontalmente"),
    ("Vertically", "Verticalmente"),
    ("Hide this note", "Ocultar esta nota"),
    (
        "A message can carry up to 10 files.",
        "Un mensaje puede llevar hasta 10 archivos.",
    ),
    ("AI assistant", "Asistente de IA"),
    (
        "AI changes reverted. Ctrl+Z brings them back.",
        "Cambios de la IA revertidos. Ctrl+Z los recupera.",
    ),
    ("AI settings", "Ajustes de IA"),
    ("API key", "Clave de API"),
    (
        "Add a QR code for https://example.com in the bottom right corner",
        "Añade un código QR de https://example.com en la esquina inferior derecha",
    ),
    ("Add another AI", "Añadir otra IA"),
    ("Advanced", "Avanzado"),
    ("An AI app on this computer", "Una app de IA en este equipo"),
    (
        "Attach files: pictures, PDFs, text, CSV, spreadsheets or ZPL. You can also drop files on the window.",
        "Adjuntar archivos: imágenes, PDF, texto, CSV, hojas de cálculo o ZPL. También puedes soltarlos en la ventana.",
    ),
    (
        "Center everything and make the title bold",
        "Centra todo y pon el título en negrita",
    ),
    ("Changing the label…", "Cambiando la etiqueta…"),
    ("Choose what you use", "Elige lo que usas"),
    ("Choose your AI app", "Elige tu app de IA"),
    (
        "Claude Code, Codex, Antigravity CLI or GitHub Copilot, already signed in",
        "Claude Code, Codex, Antigravity CLI o GitHub Copilot, con la sesión ya iniciada",
    ),
    ("Close the AI assistant", "Cerrar el asistente de IA"),
    ("Command", "Comando"),
    ("Connect your own AI", "Conecta tu propia IA"),
    ("Connect {name}", "Conectar {name}"),
    ("Connect", "Conectar"),
    (
        "Connected to {name}. The AI assistant is ready.",
        "Conectado a {name}. El asistente de IA está listo.",
    ),
    (
        "Connected, but there are no models yet. Download a model in your AI program, then press Connect again.",
        "Conectado, pero todavía no hay modelos. Descarga un modelo en tu programa de IA y pulsa Conectar de nuevo.",
    ),
    (
        "Connected, but your account doesn't offer the model \"{model}\". Open Advanced and choose a model from the list.",
        "Conectado, pero tu cuenta no ofrece el modelo \"{model}\". Abre Avanzado y elige un modelo de la lista.",
    ),
    ("Connecting…", "Conectando…"),
    ("Copy this reply", "Copiar esta respuesta"),
    ("Copy", "Copiar"),
    ("Cut", "Cortar"),
    ("Paste", "Pegar"),
    (
        "Describe a label in your own words and your AI makes it here. Use the AI service you already pay for: Claude, OpenAI, Gemini, Grok, a local model, or an AI command line tool. Set one up and test its connection to turn on the chat.",
        "Describe una etiqueta con tus palabras y tu IA la crea aquí. Usa el servicio de IA que ya pagas: Claude, OpenAI, Gemini, Grok, un modelo local o una herramienta de IA de línea de comandos. Configura uno y prueba la conexión para activar el chat.",
    ),
    (
        "Describe a label or a change… (Enter sends, Shift+Enter adds a line)",
        "Describe una etiqueta o un cambio… (Intro envía, Mayús+Intro añade una línea)",
    ),
    ("Don't print", "No imprimir"),
    (
        "Done. The changes are on the label.",
        "Listo. Los cambios están en la etiqueta.",
    ),
    ("Done.", "Listo."),
    ("Files for the AI", "Archivos para la IA"),
    (
        "Found {tool}. The AI assistant is ready.",
        "Se encontró {tool}. El asistente de IA está listo.",
    ),
    ("From Anthropic", "De Anthropic"),
    ("From Google", "De Google"),
    ("From xAI", "De xAI"),
    (
        "GPT models, including Codex models",
        "Modelos GPT, incluidos los de Codex",
    ),
    ("Get your key", "Consigue tu clave"),
    ("Local AI or another service", "IA local u otro servicio"),
    (
        "Local AI runs on this computer for free; start Ollama or LM Studio and download a model that supports tools first. For other services, enter their address under Advanced.",
        "La IA local funciona gratis en este equipo; primero abre Ollama o LM Studio y descarga un modelo que admita herramientas. Para otros servicios, escribe su dirección en Avanzado.",
    ),
    ("Looking things up…", "Buscando información…"),
    (
        "Make a 2 × 1 inch label with the product name and a Code 128 barcode for SKU-1042",
        "Haz una etiqueta de 2 × 1 pulgadas con el nombre del producto y un código de barras Code 128 para SKU-1042",
    ),
    (
        "Make sure it is installed and signed in",
        "Asegúrate de que está instalada y con la sesión iniciada",
    ),
    ("Message to the AI", "Mensaje para la IA"),
    ("Model", "Modelo"),
    ("New chat", "Nuevo chat"),
    (
        "Ollama, LM Studio, OpenRouter and others",
        "Ollama, LM Studio, OpenRouter y otros",
    ),
    (
        "Open a terminal, start the app once and sign in with your account. ThermalPrint then uses it with your subscription, with no API key.",
        "Abre una terminal, inicia la app una vez e inicia sesión con tu cuenta. Después ThermalPrint la usa con tu suscripción, sin clave de API.",
    ),
    (
        "Open the {name} key page",
        "Abrir la página de claves de {name}",
    ),
    ("Paste your key first.", "Primero pega tu clave."),
    ("Paste your key here", "Pega tu clave aquí"),
    ("Paste your key", "Pega tu clave"),
    (
        "Paste your key, if the service needs one",
        "Pega tu clave, si el servicio la pide",
    ),
    (
        "Pick the AI you want to use. An AI on this computer can be free; the others use your own account. You can add more later.",
        "Elige la IA que quieres usar. Una IA en este equipo puede ser gratis; las demás usan tu propia cuenta. Puedes añadir más después.",
    ),
    ("Reading the label…", "Leyendo la etiqueta…"),
    ("Remove key", "Quitar clave"),
    ("Remove this AI", "Quitar esta IA"),
    ("Remove this file", "Quitar este archivo"),
    (
        "Requests go to {provider} under your own account and costs.",
        "Las solicitudes van a {provider} con tu propia cuenta y a tu costo.",
    ),
    (
        "Return the label to how it was before the AI's first change in this chat. Your own edits since then are undone too; Ctrl+Z brings everything back.",
        "Devuelve la etiqueta a como estaba antes del primer cambio de la IA en este chat. También se deshacen tus propias ediciones desde entonces; Ctrl+Z lo recupera todo.",
    ),
    (
        "Revert all AI changes",
        "Revertir todos los cambios de la IA",
    ),
    ("Saved key {key}", "Clave guardada {key}"),
    ("Send", "Enviar"),
    (
        "Sent {copies} copies to the printer",
        "Se enviaron {copies} copias a la impresora",
    ),
    ("Set up an AI service…", "Configurar un servicio de IA…"),
    (
        "Sign in, create a key, and copy it.",
        "Inicia sesión, crea una clave y cópiala.",
    ),
    (
        "Stop the AI. Changes already made stay on the label.",
        "Detener la IA. Los cambios ya hechos se quedan en la etiqueta.",
    ),
    ("Stop", "Detener"),
    ("Stopped.", "Detenido."),
    (
        "The AI wants to print {copies} copies on {printer}.",
        "La IA quiere imprimir {copies} copias en {printer}.",
    ),
    (
        "The chat turns on once an AI service passes Test connection",
        "El chat se activa cuando un servicio de IA supera la prueba de conexión",
    ),
    (
        "ThermalPrint couldn't reach {address}. Make sure the AI program is running, then try again.",
        "ThermalPrint no pudo conectar con {address}. Asegúrate de que el programa de IA está abierto e inténtalo de nuevo.",
    ),
    (
        "ThermalPrint couldn't reach {name}. Check your internet connection and try again.",
        "ThermalPrint no pudo conectar con {name}. Revisa tu conexión a internet e inténtalo de nuevo.",
    ),
    (
        "ThermalPrint couldn't start {name}. Install it, open it once in a terminal to sign in, then press Connect again.",
        "ThermalPrint no pudo iniciar {name}. Instálalo, ábrelo una vez en una terminal para iniciar sesión y pulsa Conectar de nuevo.",
    ),
    (
        "ThermalPrint couldn't find {name}. Install it, or give its full path in AI settings, then try again.",
        "ThermalPrint no pudo encontrar {name}. Instálalo o indica su ruta completa en la configuración de IA y vuelve a intentarlo.",
    ),
    (
        "You're not signed in to {name}. Press Sign in, finish signing in in the window that opens, then press Connect again.",
        "No has iniciado sesión en {name}. Pulsa Iniciar sesión, termina de iniciar sesión en la ventana que se abre y pulsa Conectar de nuevo.",
    ),
    (
        "ThermalPrint sends the request on standard input. {mcp_config} is a file that connects ThermalPrint's MCP server, {thermalprint} is the ThermalPrint command and {label} is the label file.",
        "ThermalPrint envía la solicitud por la entrada estándar. {mcp_config} es un archivo que conecta el servidor MCP de ThermalPrint, {thermalprint} es el comando de ThermalPrint y {label} es el archivo de la etiqueta.",
    ),
    ("Thinking…", "Pensando…"),
    (
        "This computer has no password store ThermalPrint can use, so the key is kept only until ThermalPrint closes.",
        "Este equipo no tiene un almacén de contraseñas que ThermalPrint pueda usar, así que la clave solo se guarda hasta que cierres ThermalPrint.",
    ),
    (
        "This key isn't allowed to use {name} yet. Check the key's permissions or billing on the {name} website.",
        "Esta clave aún no puede usar {name}. Revisa los permisos de la clave o la facturación en el sitio web de {name}.",
    ),
    (
        "This key isn't valid. Copy it again from the {name} website and paste it here.",
        "Esta clave no es válida. Cópiala de nuevo desde el sitio web de {name} y pégala aquí.",
    ),
    (
        "This model can't read one of the attached files. Remove the attachment, or choose a model that reads pictures and PDFs. ({name}: {message})",
        "Este modelo no puede leer uno de los archivos adjuntos. Quita el adjunto o elige un modelo que lea imágenes y PDF. ({name}: {message})",
    ),
    ("Try asking:", "Prueba a pedir:"),
    ("Updated the label", "Se actualizó la etiqueta"),
    (
        "Use this AI in the assistant",
        "Usar esta IA en el asistente",
    ),
    (
        "Waiting for you to confirm printing…",
        "Esperando a que confirmes la impresión…",
    ),
    ("Which AI do you use?", "¿Qué IA usas?"),
    ("Writing…", "Escribiendo…"),
    ("Your AI services", "Tus servicios de IA"),
    (
        "Your requests and the label go straight from this computer to the AI you choose, under your own account, and that service bills you for what you use. Nothing goes to ThermalPrint. Keys are kept in your system's password store.",
        "Tus solicitudes y la etiqueta van directamente de este equipo a la IA que elijas, con tu propia cuenta, y ese servicio te cobra lo que uses. Nada pasa por ThermalPrint. Las claves se guardan en el almacén de contraseñas del sistema.",
    ),
    (
        "Your {name} account is out of credit or busy right now. Check your plan on the {name} website, or wait a minute and try again.",
        "Tu cuenta de {name} no tiene crédito o está ocupada ahora. Revisa tu plan en el sitio web de {name} o espera un minuto e inténtalo de nuevo.",
    ),
    ("command line", "línea de comandos"),
    ("used by the assistant", "usada por el asistente"),
    ("{name} answered: {message}", "{name} respondió: {message}"),
    (
        "{name} doesn't offer the model \"{model}\". Choose another model under Advanced.",
        "{name} no ofrece el modelo \"{model}\". Elige otro modelo en Avanzado.",
    ),
    (
        "{name} is having trouble right now. Try again in a few minutes.",
        "{name} tiene problemas ahora mismo. Inténtalo de nuevo en unos minutos.",
    ),
    ("✓ Connected and ready.", "✓ Conectado y listo."),
    (
        "✓ The assistant uses this AI.",
        "✓ El asistente usa esta IA.",
    ),
    ("Claude (Anthropic)", "Claude (Anthropic)"),
    ("OpenAI (GPT, Codex models)", "OpenAI (modelos GPT y Codex)"),
    ("Gemini (Google)", "Gemini (Google)"),
    ("Grok (xAI)", "Grok (xAI)"),
    (
        "OpenAI-compatible or local",
        "Compatible con OpenAI o local",
    ),
    (
        "AI command line tool",
        "Herramienta de IA de línea de comandos",
    ),
    (
        "Enter the command that runs the AI tool.",
        "Escribe el comando que abre la herramienta de IA.",
    ),
    ("Choose a model.", "Elige un modelo."),
    ("Add your API key.", "Añade tu clave de API."),
    ("Picture", "Imagen"),
    ("PDF", "PDF"),
    ("Ask AI", "Pedir a la IA"),
    (
        "Open the AI assistant: describe a label in your own words and your own AI makes it",
        "Abrir el asistente de IA: describe una etiqueta con tus palabras y tu propia IA la crea",
    ),
    (
        "The microphone did not respond.",
        "El micrófono no respondió.",
    ),
    (
        "The recording is too short. Speak a little longer before pressing Done.",
        "La grabación es demasiado corta. Habla un poco más antes de pulsar Listo.",
    ),
    (
        "No sound was recorded. Check that ThermalPrint may use the microphone in System Settings → Privacy & Security → Microphone, and that the right microphone is chosen in System Settings → Sound.",
        "No se grabó ningún sonido. Comprueba que ThermalPrint puede usar el micrófono en Ajustes del Sistema → Privacidad y seguridad → Micrófono, y que el micrófono correcto está elegido en Ajustes del Sistema → Sonido.",
    ),
    (
        "No sound was recorded. Check that ThermalPrint may use the microphone in Settings → Privacy & security → Microphone, and that the right microphone is chosen in Settings → System → Sound.",
        "No se grabó ningún sonido. Comprueba que ThermalPrint puede usar el micrófono en Configuración → Privacidad y seguridad → Micrófono, y que el micrófono correcto está elegido en Configuración → Sistema → Sonido.",
    ),
    (
        "No sound was recorded. Check that the microphone is on and chosen as the input in your system's sound settings.",
        "No se grabó ningún sonido. Comprueba que el micrófono está encendido y elegido como entrada en los ajustes de sonido del sistema.",
    ),
    (
        "No words were recognized. Try again a little closer to the microphone.",
        "No se reconoció ninguna palabra. Inténtalo de nuevo un poco más cerca del micrófono.",
    ),
    (
        "No microphone was found. Connect one, or choose it as the input in your system's sound settings.",
        "No se encontró ningún micrófono. Conecta uno o elígelo como entrada en los ajustes de sonido del sistema.",
    ),
    (
        "The microphone could not be opened.",
        "No se pudo abrir el micrófono.",
    ),
    (
        "The sound system could not be reached. Voice typing needs PipeWire or PulseAudio, which most Linux desktops use. In the Snap, also run: sudo snap connect thermalprint:audio-record",
        "No se pudo conectar con el sistema de sonido. El dictado por voz necesita PipeWire o PulseAudio, que usan la mayoría de escritorios Linux. En el Snap, ejecuta también: sudo snap connect thermalprint:audio-record",
    ),
    ("■ Done {time}", "■ Listo {time}"),
    (
        "Stop recording and write down what you said. Escape throws the recording away.",
        "Detén la grabación y escribe lo que dijiste. Escape descarta la grabación.",
    ),
    ("Writing down what you said…", "Escribiendo lo que dijiste…"),
    (
        "Dictate your message instead of typing it. What you say is sent to {name} to turn it into text, and you can check it before sending.",
        "Dicta tu mensaje en lugar de escribirlo. Lo que dices se envía a {name} para convertirlo en texto, y puedes revisarlo antes de enviarlo.",
    ),
    ("Speech model", "Modelo de voz"),
    (
        "For voice typing: the model that turns speech into text. Leave it empty for OpenAI's default; for other services, enter one they offer to turn voice typing on.",
        "Para el dictado por voz: el modelo que convierte la voz en texto. Déjalo vacío para usar el predeterminado de OpenAI; en otros servicios, escribe uno que ofrezcan para activar el dictado.",
    ),
    (
        "Changed the label settings",
        "Se cambió la configuración de la etiqueta",
    ),
    (
        "Started a new label: {name} ({size})",
        "Nueva etiqueta: {name} ({size})",
    ),
    ("Added {names}", "Se añadió {names}"),
    ("Changed {names}", "Se cambió {names}"),
    ("Removed {names}", "Se quitó {names}"),
    ("Moved {names}", "Se movió {names}"),
    ("Aligned {names}", "Se alineó {names}"),
    ("Spaced out {names}", "Se distribuyó {names}"),
    (
        "FRAGILE · HANDLE WITH CARE",
        "FRÁGIL · MANIPULAR CON CUIDADO",
    ),
    (
        "Make the order number bold, and turn the bottom line into a FRAGILE warning in a box.",
        "Pon el número de pedido en negrita y convierte la línea de abajo en un aviso de FRÁGIL dentro de un recuadro.",
    ),
    (
        "Done. The order line is bold, and the bottom line now reads FRAGILE · HANDLE WITH CARE in 11 pt bold, inside a box across the label. The barcode and the address didn't move. Want me to print one?",
        "Listo. La línea del pedido está en negrita y la de abajo ahora dice FRÁGIL · MANIPULAR CON CUIDADO en negrita de 11 pt, dentro de un recuadro a lo ancho de la etiqueta. El código de barras y la dirección no se movieron. ¿Quieres que imprima una?",
    ),
    ("Print 3 copies", "Imprime 3 copias"),
    ("Sign in…", "Iniciar sesión…"),
    (
        "Opens a terminal window that signs you in to this AI app",
        "Abre una ventana de terminal para iniciar sesión en esta app de IA",
    ),
    (
        "Finish signing in in the window that opened, then press Connect.",
        "Termina de iniciar sesión en la ventana que se abrió y luego pulsa Conectar.",
    ),
    ("Sign in to {name}", "Iniciar sesión en {name}"),
    (
        "You're not signed in to {name}. Press Sign in, finish signing in in the window that opens, then send your message again.",
        "No has iniciado sesión en {name}. Pulsa Iniciar sesión, termina en la ventana que se abre y vuelve a enviar tu mensaje.",
    ),
    (
        "{name} can't use ThermalPrint's tools because your organization's Copilot policy turns off MCP servers. Ask your GitHub organization's admin to allow MCP servers in Copilot, or use another AI.",
        "{name} no puede usar las herramientas de ThermalPrint porque la política de Copilot de tu organización desactiva los servidores MCP. Pide al administrador de tu organización de GitHub que permita los servidores MCP en Copilot, o usa otra IA.",
    ),
    (
        "GitHub said your account can't use {name}. Check that your GitHub account has a Copilot plan. If Copilot comes from your work or school, ask the organization's admin to turn on Copilot CLI.",
        "GitHub indicó que tu cuenta no puede usar {name}. Comprueba que tu cuenta de GitHub tenga un plan de Copilot. Si Copilot te lo da tu trabajo o centro de estudios, pide al administrador de la organización que active Copilot CLI.",
    ),
    (
        "{name} doesn't accept classic GitHub tokens (ghp_…). Remove the COPILOT_GITHUB_TOKEN setting from your computer, or replace it with a fine-grained token that has the Copilot Requests permission, then press Sign in.",
        "{name} no acepta tokens clásicos de GitHub (ghp_…). Quita el ajuste COPILOT_GITHUB_TOKEN de tu equipo, o cámbialo por un token detallado con el permiso Copilot Requests, y pulsa Iniciar sesión.",
    ),
    (
        "{name} is installed as the Snap package \"{snap}\", which is sealed off from the rest of the computer, so it can't reach ThermalPrint. Install GitHub's own Copilot CLI instead (in a terminal: npm install -g @github/copilot), then try again.",
        "{name} está instalado como el paquete Snap \"{snap}\", que está aislado del resto del equipo, así que no puede llegar a ThermalPrint. Instala en su lugar la Copilot CLI de GitHub (en una terminal: npm install -g @github/copilot) e inténtalo de nuevo.",
    ),
    (
        "{name} is installed as the Snap package \"{snap}\", which is sealed off from the rest of the computer, so it can't reach ThermalPrint. Install {name} another way, such as with its own installer or npm, then try again.",
        "{name} está instalado como el paquete Snap \"{snap}\", que está aislado del resto del equipo, así que no puede llegar a ThermalPrint. Instala {name} de otra forma, por ejemplo con su propio instalador o con npm, e inténtalo de nuevo.",
    ),
    (
        "Your {name} plan has used up this month's requests. Wait for it to reset, raise the limit in your GitHub Copilot settings, or use another AI.",
        "Tu plan de {name} ha agotado las solicitudes de este mes. Espera a que se renueve, sube el límite en los ajustes de GitHub Copilot o usa otra IA.",
    ),
    (
        "Google no longer lets personal Google accounts use Gemini CLI, so signing in again won't help. Switch to Antigravity CLI, Google's replacement, under An AI app on this computer, or use the Gemini card in AI settings with a key from Google AI Studio.",
        "Google ya no permite usar Gemini CLI con cuentas personales de Google, así que volver a iniciar sesión no servirá. Cambia a Antigravity CLI, su sustituto de Google, en Una app de IA en este equipo, o usa la tarjeta Gemini en los ajustes de IA con una clave de Google AI Studio.",
    ),
    ("Hide labels", "Ocultar nombres"),
    (
        "Hide the button labels",
        "Ocultar los nombres de los botones",
    ),
    (
        "Show the button labels",
        "Mostrar los nombres de los botones",
    ),
    (
        "The app's own default",
        "La opción predeterminada de la app",
    ),
    ("{model} (recommended)", "{model} (recomendado)"),
    (
        "Leave it on the app's default, or pick a model your plan includes.",
        "Déjalo en la opción predeterminada de la app o elige un modelo que incluya tu plan.",
    ),
    (
        "The recommended model is chosen for you. After Connect, the list shows every model your account offers.",
        "El modelo recomendado se elige por ti. Después de Conectar, la lista muestra todos los modelos que ofrece tu cuenta.",
    ),
    (
        "The list shows every model your account offers. Changing it needs Connect again.",
        "La lista muestra todos los modelos que ofrece tu cuenta. Si lo cambias, pulsa Conectar de nuevo.",
    ),
    ("The download was cancelled.", "Se canceló la descarga."),
    (
        "The downloaded speech model is damaged. Please try again.",
        "El modelo de voz descargado está dañado. Inténtalo de nuevo.",
    ),
    (
        "The speech model isn't downloaded yet.",
        "El modelo de voz aún no se ha descargado.",
    ),
    (
        "Could not reach the download server: {error}",
        "No se pudo conectar con el servidor de descarga: {error}",
    ),
    (
        "The download server answered with error {status}.",
        "El servidor de descarga respondió con el error {status}.",
    ),
    (
        "Downloading the speech model. Recording starts when it's ready.",
        "Descargando el modelo de voz. La grabación empieza cuando esté listo.",
    ),
    (
        "Dictate your message instead of typing it. Speech is recognized on this computer, so it works with every AI and what you say never leaves this computer. You can check the text before sending.",
        "Dicta tu mensaje en lugar de escribirlo. La voz se reconoce en este equipo, así que funciona con cualquier IA y lo que dices nunca sale de él. Puedes revisar el texto antes de enviarlo.",
    ),
    ("Turn on voice typing", "Activar el dictado por voz"),
    ("Not now", "Ahora no"),
    ("Voice typing", "Dictado por voz"),
    (
        "On this computer (free, private)",
        "En este equipo (gratis, privado)",
    ),
    ("With a connected AI", "Con una IA conectada"),
    (
        "Connect OpenAI, Gemini or Grok, or an OpenAI-compatible service with a speech model, to use its speech service instead.",
        "Conecta OpenAI, Gemini o Grok, o un servicio compatible con OpenAI con un modelo de voz, para usar su servicio de voz.",
    ),
    (
        "What you say is sent to that service to turn it into text, under your account.",
        "Lo que dices se envía a ese servicio para convertirlo en texto, con tu cuenta.",
    ),
    ("Delete the model", "Eliminar el modelo"),
    (
        "Frees the space. It is downloaded again the next time you dictate.",
        "Libera el espacio. Se vuelve a descargar la próxima vez que dictes.",
    ),
    (
        "Speech is recognized right on this computer: it's free, works with every AI and what you say never leaves this computer. It needs a one-time download of a speech model ({size} MB).",
        "La voz se reconoce en este mismo equipo: es gratis, funciona con cualquier IA y lo que dices nunca sale de él. Necesita descargar una sola vez un modelo de voz ({size} MB).",
    ),
    ("Download ({size} MB)", "Descargar ({size} MB)"),
    ("Use {name} instead", "Usar {name} en su lugar"),
    ("With {name}", "Con {name}"),
    (
        "✓ The speech model is on this computer ({size} MB). It works with every AI, and nothing you say leaves this computer.",
        "✓ El modelo de voz está en este equipo ({size} MB). Funciona con cualquier IA y nada de lo que dices sale de él.",
    ),
    ("Other model…", "Otro modelo…"),
    ("Model name", "Nombre del modelo"),
    (
        "The first time you press the microphone button, ThermalPrint offers to download its speech model ({size} MB, once). After that, it works with every AI, offline, and nothing you say leaves this computer.",
        "La primera vez que pulses el botón del micrófono, ThermalPrint te ofrecerá descargar su modelo de voz ({size} MB, una sola vez). Después funciona con cualquier IA, sin conexión, y nada de lo que dices sale de este equipo.",
    ),
    (
        "\"With a connected AI\" needs OpenAI, Gemini or Grok: Claude and AI apps on this computer can't turn speech into text.",
        "«Con una IA conectada» necesita OpenAI, Gemini o Grok: Claude y las apps de IA de este equipo no convierten voz en texto.",
    ),
    ("Add one…", "Añadir uno…"),
    (
        "Close window · ThermalPrint keeps running in the tray",
        "Cerrar ventana · ThermalPrint sigue en la bandeja",
    ),
    (
        "Keep ThermalPrint running?",
        "¿Mantener ThermalPrint en marcha?",
    ),
    ("Keep running in the tray", "Seguir en la bandeja"),
    ("Quit ThermalPrint", "Salir de ThermalPrint"),
    (
        "Background printing is on, so closing the window keeps ThermalPrint running in the tray to print labels that arrive in the watch folder.",
        "La impresión en segundo plano está activada, así que al cerrar la ventana ThermalPrint sigue en la bandeja para imprimir las etiquetas que lleguen a la carpeta vigilada.",
    ),
    (
        "To quit later, choose Quit in the tray menu or in the main menu. You can turn background printing off in Import & Convert, on the Automation tab.",
        "Para salir más tarde, elige Salir en el menú de la bandeja o en el menú principal. Puedes desactivar la impresión en segundo plano en Importar y convertir, en la pestaña Automatización.",
    ),
    (
        "Your {name} sign-in has run out. Open AI settings and press Connect next to {name}.",
        "Tu sesión de {name} ha caducado. Abre los ajustes de IA y pulsa Conectar junto a {name}.",
    ),
    ("Added a picture", "Imagen añadida"),
    ("Connecting your services…", "Conectando tus servicios…"),
    ("Adding the picture…", "Añadiendo la imagen…"),
    ("Your AI", "Tu IA"),
    ("Connected services", "Servicios conectados"),
    ("Using {service}…", "Usando {service}…"),
    (
        "Let the AI use your other apps while it works on labels, with every AI you set up. It uses a service only when you ask for it.",
        "Deja que la IA use tus otras aplicaciones mientras trabaja en etiquetas, con cualquier IA que configures. Solo usa un servicio cuando se lo pides.",
    ),
    ("Signing in…", "Iniciando sesión…"),
    ("✓ Connected", "✓ Conectado"),
    ("Connected, turned off", "Conectado, desactivado"),
    ("Not connected", "No conectado"),
    ("Remove this service", "Quitar este servicio"),
    ("Sign out", "Cerrar sesión"),
    (
        "Forget the sign-in on this computer",
        "Olvidar la sesión en este equipo",
    ),
    ("Use with AI", "Usar con la IA"),
    ("Sign in in your browser", "Inicia sesión en tu navegador"),
    (
        "Finish signing in in your browser, then come back here.",
        "Termina de iniciar sesión en tu navegador y vuelve aquí.",
    ),
    ("Open the page again", "Abrir la página de nuevo"),
    ("Add a service", "Añadir un servicio"),
    (
        "Services are reached straight from this computer, under your own account, and only while they're connected. Sign-ins are kept in your system's password store.",
        "Los servicios se contactan directamente desde este equipo, con tu propia cuenta, y solo mientras estén conectados. Las sesiones se guardan en el almacén de contraseñas del sistema.",
    ),
    (
        "Any service that offers an MCP server on the web. Its website gives the address, which often ends in /mcp.",
        "Cualquier servicio que ofrezca un servidor MCP en la web. Su sitio web indica la dirección, que suele terminar en /mcp.",
    ),
    ("Such as My Shop", "Por ejemplo, Mi tienda"),
    ("Key (optional)", "Clave (opcional)"),
    (
        "Only if the service gave you one",
        "Solo si el servicio te dio una",
    ),
    ("Add and connect", "Añadir y conectar"),
    (
        "Enter the server's address, starting with https://",
        "Escribe la dirección del servidor, empezando por https://",
    ),
    (
        "✓ {name} is connected. Ask the AI to use it, such as \"put my {name} logo on this label\".",
        "✓ {name} está conectado. Pide a la IA que lo use, por ejemplo: \"pon mi logo de {name} en esta etiqueta\".",
    ),
    (
        "✓ {name} is connected with your key.",
        "✓ {name} está conectado con tu clave.",
    ),
    (
        "Find your Canva designs and put them on labels, or let the AI make new designs in your Canva account.",
        "Busca tus diseños de Canva y ponlos en etiquetas, o deja que la IA cree diseños nuevos en tu cuenta de Canva.",
    ),
    (
        "Compare shipping rates, buy USPS, UPS, FedEx and other carrier labels, track packages, and print the labels on your thermal printer at 4 x 6 in. The AI asks before it buys a label.",
        "Compara tarifas de envío, compra etiquetas de USPS, UPS, FedEx y otras transportistas, rastrea paquetes e imprime las etiquetas en tu impresora térmica a 4 x 6 in. La IA pregunta antes de comprar una etiqueta.",
    ),
    (
        "Read your store's orders and products to make packing slips, shipping, product, price and barcode labels. The AI only reads your store; it never changes it.",
        "Lee los pedidos y productos de tu tienda para hacer albaranes y etiquetas de envío, producto, precio y código de barras. La IA solo lee tu tienda; nunca la cambia.",
    ),
    (
        "Read the items, prices, SKUs and stock in your Square catalog to make price tags, shelf labels and barcode stickers. The AI only reads your account; it never changes it.",
        "Lee los artículos, precios, SKU y existencias de tu catálogo de Square para hacer etiquetas de precio, de estante y de código de barras. La IA solo lee tu cuenta; nunca la cambia.",
    ),
    (
        "Fill batch labels from the rows of your Airtable bases, such as addresses, inventory, asset tags or name badges.",
        "Rellena etiquetas por lotes con las filas de tus bases de Airtable, como direcciones, inventario, etiquetas de activos o gafetes.",
    ),
    ("Free account works", "Funciona con una cuenta gratuita"),
    (
        "Free account works; you pay only for the labels you buy",
        "Funciona con una cuenta gratuita; solo pagas las etiquetas que compras",
    ),
    (
        "Connecting is free; you need a Shopify store (its free trial works)",
        "Conectar es gratis; necesitas una tienda de Shopify (sirve su prueba gratuita)",
    ),
    (
        "ThermalPrint is free. If a service needs a paid plan, you pay the service, never ThermalPrint.",
        "ThermalPrint es gratis. Si un servicio necesita un plan de pago, lo pagas al servicio, nunca a ThermalPrint.",
    ),
    (
        "Enter your store and its app's keys",
        "Escribe tu tienda y las claves de su app",
    ),
    (
        "Shopify asks for a small app of your own, made once in your store. It's free and takes about five minutes:",
        "Shopify pide una pequeña app propia, creada una sola vez en tu tienda. Es gratis y toma unos cinco minutos:",
    ),
    (
        "1. Open the Shopify Dev Dashboard (dev.shopify.com) with your store's account and create an app named ThermalPrint.",
        "1. Abre el Dev Dashboard de Shopify (dev.shopify.com) con la cuenta de tu tienda y crea una app llamada ThermalPrint.",
    ),
    (
        "2. Create a version of the app with the scopes read_orders and read_products, and release it.",
        "2. Crea una versión de la app con los permisos read_orders y read_products, y publícala.",
    ),
    (
        "3. On the app's overview page, press Install app and choose your store.",
        "3. En la página de resumen de la app, pulsa Install app y elige tu tienda.",
    ),
    (
        "4. Copy the Client ID and Client secret from the app's Settings and paste them here.",
        "4. Copia el Client ID y el Client secret de la configuración (Settings) de la app y pégalos aquí.",
    ),
    ("Open the Dev Dashboard", "Abrir el Dev Dashboard"),
    ("Step-by-step guide", "Guía paso a paso"),
    ("Store", "Tienda"),
    ("Client ID", "Client ID"),
    ("Client secret", "Client secret"),
    (
        "Or an Admin API access token (shpat_…)",
        "O un token de acceso de Admin API (shpat_…)",
    ),
    (
        "The AI wants to print {copies} copies of a label from a connected service on {printer}.",
        "La IA quiere imprimir {copies} copias de una etiqueta de un servicio conectado en {printer}.",
    ),
];
const DE: &[(&str, &str)] = &[
    ("Check label", "Etikett prüfen"),
    (
        "Compare barcodes in the original and prepared label",
        "Barcodes im Original und auf dem vorbereiteten Etikett vergleichen",
    ),
    ("Checking barcodes…", "Barcodes werden geprüft…"),
    (
        "{matched} matched, {missing} missing or unreadable. Check the crop and label size.",
        "Übereinstimmungen: {matched}. Fehlend oder unlesbar: {missing}. Prüfe Zuschnitt und Etikettengröße.",
    ),
    (
        "Matching barcode values ({count}). Scan a test print to confirm.",
        "Übereinstimmende Barcodewerte ({count}). Scanne zur Bestätigung einen Testdruck.",
    ),
    (
        "No barcode could be read in the original. The label could not be verified.",
        "Im Original war kein Barcode lesbar. Das Etikett konnte nicht geprüft werden.",
    ),
    ("Show code locations", "Codepositionen anzeigen"),
    (
        "Label Check could not finish. Try again.",
        "Die Etikettenprüfung konnte nicht abgeschlossen werden. Versuche es erneut.",
    ),
    ("Assist Crop", "Zuschnitthilfe"),
    (
        "Use local text recognition to suggest a shipping label region",
        "Mit lokaler Texterkennung einen Bereich für das Versandetikett vorschlagen",
    ),
    (
        "Looking for shipping label text…",
        "Text des Versandetiketts wird gesucht…",
    ),
    (
        "The blue outline on the original page shows the suggested crop.",
        "Der blaue Rahmen auf der Originalseite zeigt den vorgeschlagenen Zuschnitt.",
    ),
    ("Use suggested crop", "Vorgeschlagenen Zuschnitt verwenden"),
    ("Dismiss suggestion", "Vorschlag verwerfen"),
    (
        "No clear shipping label found. Choose a region or adjust the crop manually.",
        "Kein eindeutiges Versandetikett gefunden. Wähle einen Bereich oder passe den Zuschnitt manuell an.",
    ),
    (
        "Install Tesseract with English language data and make it available on PATH to use Assist Crop.",
        "Installiere Tesseract mit englischen Sprachdaten und füge es zu PATH hinzu, um die Zuschnitthilfe zu nutzen.",
    ),
    (
        "Tesseract could not read the page. Check that its English language data is installed.",
        "Tesseract konnte die Seite nicht lesen. Prüfe, ob die englischen Sprachdaten installiert sind.",
    ),
    (
        "Could not read the OCR result.",
        "Das Ergebnis der Texterkennung konnte nicht gelesen werden.",
    ),
    ("No matches", "Keine Treffer"),
    ("Open ThermalPrint", "ThermalPrint öffnen"),
    ("Check barcodes", "Barcodes prüfen"),
    ("Background printing", "Drucken im Hintergrund"),
    (
        "Keep running when the window is closed",
        "Nach dem Schließen des Fensters weiterlaufen",
    ),
    (
        "The tray menu opens ThermalPrint, pauses automatic printing, or quits. Your computer must be awake.",
        "Über das Infobereich-Menü können Sie ThermalPrint öffnen, den automatischen Druck pausieren oder beenden. Der Computer muss eingeschaltet sein.",
    ),
    ("Start at login", "Bei der Anmeldung starten"),
    (
        "Automatic printing checks file contents to prevent repeat prints, even after a file is renamed.",
        "Der automatische Druck prüft den Dateiinhalt, um doppelte Ausdrucke auch nach dem Umbenennen zu verhindern.",
    ),
    (
        "Clear duplicate protection…",
        "Duplikatschutz zurücksetzen…",
    ),
    (
        "Clear duplicate protection?",
        "Duplikatschutz zurücksetzen?",
    ),
    (
        "Previously printed files can print automatically again if they arrive in the watch folder.",
        "Bereits gedruckte Dateien können erneut automatisch gedruckt werden, wenn sie im überwachten Ordner eintreffen.",
    ),
    ("Clear duplicate protection", "Duplikatschutz zurücksetzen"),
    ("Printer setup assistant", "Druckereinrichtungsassistent"),
    (
        "Set up printer and label stock",
        "Drucker und Etikettenmaterial einrichten",
    ),
    ("Next", "Weiter"),
    ("Print one test label", "Ein Testetikett drucken"),
    ("Close assistant", "Assistent schließen"),
    ("Saved label stock", "Gespeichertes Etikettenmaterial"),
    ("Stock profile name", "Name des Materialprofils"),
    ("Save stock profile", "Materialprofil speichern"),
    ("Reprint…", "Erneut drucken…"),
    (
        "Review and reprint with the recorded settings",
        "Mit den gespeicherten Einstellungen prüfen und erneut drucken",
    ),
    ("Reprint label?", "Etikett erneut drucken?"),
    (
        "This sends another print job using the recorded settings.",
        "Dies sendet einen weiteren Druckauftrag mit den gespeicherten Einstellungen.",
    ),
    ("Reprint", "Erneut drucken"),
    ("Cable flag", "Kabelfahne"),
    (
        "Matching cable IDs on both sides of a fold",
        "Gleiche Kabelkennung auf beiden Seiten der Falz",
    ),
    ("Price and barcode", "Preis und Barcode"),
    (
        "Product, price, and scannable stock code",
        "Produkt, Preis und scanbarer Artikelcode",
    ),
    ("Shelf barcode", "Regalbarcode"),
    (
        "Shelf location with a stock barcode",
        "Regalplatz mit Artikelbarcode",
    ),
    ("Small product QR", "Kleiner Produkt-QR-Code"),
    (
        "Compact product details and QR code",
        "Kompakte Produktangaben und QR-Code",
    ),
    ("Printing", "Druckt"),
    (
        "Print labels automatically?",
        "Etiketten automatisch drucken?",
    ),
    (
        "Every label that lands in the watch folder will print by itself, without you pressing Print. A folder used only for labels is safest.",
        "Jedes Etikett, das im überwachten Ordner landet, wird von selbst gedruckt, ohne dass Sie auf Drucken klicken. Am sichersten ist ein Ordner, der nur für Etiketten verwendet wird.",
    ),
    (
        "This looks like your Downloads folder: an invoice or any other PDF saved there could print too. A separate folder just for labels is safer.",
        "Das sieht nach Ihrem Download-Ordner aus: Eine Rechnung oder jedes andere dort gespeicherte PDF könnte ebenfalls gedruckt werden. Ein eigener Ordner nur für Etiketten ist sicherer.",
    ),
    (
        "Only single-page labels whose crop needs no review print. Each one waits 5 seconds with a Cancel button, and Pause stops everything.",
        "Es werden nur einseitige Etiketten gedruckt, deren Zuschnitt keine Prüfung braucht. Jedes wartet 5 Sekunden mit einer Schaltfläche „Abbrechen“, und „Pause“ stoppt alles.",
    ),
    ("Turn on", "Einschalten"),
    ("auto-print paused", "Auto-Druck pausiert"),
    ("auto-print on", "Auto-Druck an"),
    ("Resume auto-print", "Auto-Druck fortsetzen"),
    ("Pause auto-print", "Auto-Druck pausieren"),
    (
        "Stop or restart printing labels by themselves. Waiting labels stay in the queue.",
        "Stoppt oder startet das automatische Drucken von Etiketten. Wartende Etiketten bleiben in der Warteschlange.",
    ),
    (
        "Print labels automatically",
        "Etiketten automatisch drucken",
    ),
    (
        "Print labels that land in this folder by themselves. Only single-page labels whose crop needs no review print; the rest wait in the queue. Off until you turn it on.",
        "Druckt Etiketten, die in diesem Ordner landen, von selbst. Es werden nur einseitige Etiketten gedruckt, deren Zuschnitt keine Prüfung braucht; die übrigen warten in der Warteschlange. Aus, bis Sie es einschalten.",
    ),
    ("Only files named", "Nur Dateien namens"),
    (
        "Leave empty to print every label. Use * for any letters and ? for one letter; separate several names with commas.",
        "Leer lassen, um jedes Etikett zu drucken. * steht für beliebige Zeichen, ? für ein Zeichen; mehrere Namen mit Kommas trennen.",
    ),
    (
        "File names that print automatically",
        "Dateinamen, die automatisch gedruckt werden",
    ),
    ("Most per minute", "Höchstens pro Minute"),
    (
        "A burst of files cannot print more labels than this in one minute; the rest wait.",
        "Eine Flut von Dateien kann nicht mehr Etiketten als diese Zahl pro Minute drucken; der Rest wartet.",
    ),
    (
        "Most labels printed automatically per minute",
        "Höchstzahl automatisch gedruckter Etiketten pro Minute",
    ),
    ("Safe margin", "Sicherheitsrand"),
    (
        "Keep content this far from the label's edge. It is shaded on the canvas and objects inside it are flagged, even when the printer's driver reports no unprintable border. It is remembered for each printer.",
        "Halten Sie den Inhalt so weit vom Etikettenrand entfernt. Der Bereich wird auf der Zeichenfläche schattiert, und Objekte darin werden markiert, auch wenn der Druckertreiber keinen nicht bedruckbaren Rand meldet. Er wird für jeden Drucker gespeichert.",
    ),
    (
        "Safe margin in millimeters",
        "Sicherheitsrand in Millimetern",
    ),
    (
        "These objects reach into the unprintable border or your safe margin and may be cut off:",
        "Diese Objekte reichen in den nicht bedruckbaren Rand oder Ihren Sicherheitsrand und können abgeschnitten werden:",
    ),
    (
        "Choose a printer in Print Center to see its unprintable border, or set a safe margin in the View menu.",
        "Wählen Sie im Druckcenter einen Drucker, um dessen nicht bedruckbaren Rand zu sehen, oder legen Sie im Menü Ansicht einen Sicherheitsrand fest.",
    ),
    (
        "Select printer media in Print Center to see its unprintable border, or set a safe margin in the View menu.",
        "Wählen Sie im Druckcenter das Druckmedium, um den nicht bedruckbaren Rand zu sehen, oder legen Sie im Menü Ansicht einen Sicherheitsrand fest.",
    ),
    (
        "Choose media that matches this label's size to see the printer's unprintable border, or set a safe margin in the View menu.",
        "Wählen Sie ein Medium passend zur Etikettengröße, um den nicht bedruckbaren Rand des Druckers zu sehen, oder legen Sie im Menü Ansicht einen Sicherheitsrand fest.",
    ),
    (
        "The printer's driver reports no unprintable border for this media. Set a safe margin in the View menu to keep content away from the edge.",
        "Der Druckertreiber meldet für dieses Medium keinen nicht bedruckbaren Rand. Legen Sie im Menü Ansicht einen Sicherheitsrand fest, um Inhalte vom Rand fernzuhalten.",
    ),
    (
        "Keeps designs this far from the label's edge. Use it when your printer cuts off the edges but its driver reports no unprintable border. It is remembered for each printer.",
        "Hält Entwürfe so weit vom Etikettenrand entfernt. Nutzen Sie dies, wenn Ihr Drucker die Ränder abschneidet, der Treiber aber keinen nicht bedruckbaren Rand meldet. Wird für jeden Drucker gespeichert.",
    ),
    ("Logo in the center", "Logo in der Mitte"),
    (
        "A logo hides part of the code. ThermalPrint keeps it small enough, and uses the highest error correction, so phones can still scan it.",
        "Ein Logo verdeckt einen Teil des Codes. ThermalPrint hält es klein genug und nutzt die höchste Fehlerkorrektur, damit Smartphones den Code weiterhin scannen können.",
    ),
    ("Add logo…", "Logo hinzufügen…"),
    ("Change logo…", "Logo ändern…"),
    ("Remove logo", "Logo entfernen"),
    ("Choose a saved logo", "Gespeichertes Logo wählen"),
    ("Logo size", "Logogröße"),
    (
        "The share of the code's width that is cleared for the logo",
        "Der Anteil der Codebreite, der für das Logo freigehalten wird",
    ),
    (
        "Largest size that scans reliably:",
        "Größte Größe, die zuverlässig scannt:",
    ),
    (
        "Error correction is set to High while a logo is used.",
        "Die Fehlerkorrektur ist mit Logo auf „Hoch“ eingestellt.",
    ),
    (
        "The code is small for a logo. Make it at least this wide:",
        "Der Code ist für ein Logo zu klein. Machen Sie ihn mindestens so breit:",
    ),
    ("No printer selected", "Kein Drucker ausgewählt"),
    (
        "No recent documents yet. Labels you open will appear here.",
        "Noch keine zuletzt geöffneten Dokumente. Etiketten, die Sie öffnen, erscheinen hier.",
    ),
    ("Reviewed", "Geprüft"),
    (
        "Print this label (Ctrl+P)",
        "Dieses Etikett drucken (Strg+P)",
    ),
    ("Add a label first", "Fügen Sie zuerst ein Etikett hinzu"),
    (
        "The preview is still being prepared",
        "Die Vorschau wird noch erstellt",
    ),
    (
        "The label would be clipped. Adjust the layout",
        "Das Etikett würde abgeschnitten. Passen Sie das Layout an",
    ),
    (
        "Tick Reviewed once you have checked the crop",
        "Setzen Sie Geprüft, sobald Sie den Zuschnitt kontrolliert haben",
    ),
    (
        "Wait for the current operation to finish",
        "Warten Sie, bis der aktuelle Vorgang beendet ist",
    ),
    ("Undo", "Rückgängig"),
    ("Dismiss", "Schließen"),
    ("Watching", "Überwacht:"),
    ("Hide this", "Ausblenden"),
    ("Turn watching back on", "Überwachung wieder einschalten"),
    ("Recent messages", "Letzte Meldungen"),
    ("Show recent messages", "Letzte Meldungen anzeigen"),
    ("Add from Processed…", "Aus Processed hinzufügen…"),
    (
        "Keep going if a label fails",
        "Bei einem Fehler mit dem Rest fortfahren",
    ),
    ("Open Import & Convert", "Importieren öffnen"),
    ("Messages", "Meldungen"),
    ("Will print", "Wird gedruckt"),
    (
        "Labels added from now on count as reviewed, so Print all does not wait for you to check each crop. Turn this on only for labels whose layout you trust.",
        "Ab jetzt hinzugefügte Etiketten gelten als geprüft, sodass Alle drucken nicht auf die Prüfung jedes Zuschnitts wartet. Nur für Etiketten einschalten, deren Layout Sie kennen.",
    ),
    (
        "Choose labels from the Processed folder to print them again",
        "Etiketten aus dem Ordner Processed auswählen, um sie erneut zu drucken",
    ),
    (
        "Print all skips a label that fails and continues with the rest. Failed labels stay in the queue.",
        "Alle drucken überspringt ein fehlgeschlagenes Etikett und macht mit den übrigen weiter. Fehlgeschlagene Etiketten bleiben in der Warteschlange.",
    ),
    ("Nothing yet", "Noch nichts"),
    ("Current printer", "Aktueller Drucker"),
    (
        "Printer for watched labels",
        "Drucker für überwachte Etiketten",
    ),
    (
        "Skip review for automatic crops",
        "Prüfung bei automatischem Zuschnitt überspringen",
    ),
    ("Get ready to print", "Druck vorbereiten"),
    (
        "Choose your label printer in Import & Convert",
        "Wählen Sie Ihren Etikettendrucker unter Importieren",
    ),
    (
        "Add your label printer in your system settings, then reopen the app",
        "Fügen Sie Ihren Etikettendrucker in den Systemeinstellungen hinzu und öffnen Sie die App erneut",
    ),
    (
        "Choose the label size your printer has loaded",
        "Wählen Sie die im Drucker eingelegte Etikettengröße",
    ),
    (
        "Optional: watch a folder such as Downloads so new labels appear by themselves",
        "Optional: Überwachen Sie einen Ordner wie Downloads, damit neue Etiketten von selbst erscheinen",
    ),
    (
        "Restore your last queue?",
        "Letzte Warteschlange wiederherstellen?",
    ),
    (
        "Move printed labels to a Processed folder",
        "Gedruckte Etiketten in einen Ordner Processed verschieben",
    ),
    (
        "After printing, labels from the watch folder are removed from the queue and moved into a Processed folder inside it. Labels added from elsewhere are not moved.",
        "Nach dem Drucken werden Etiketten aus dem überwachten Ordner aus der Warteschlange entfernt und in einen Ordner Processed darin verschoben. Von anderswo hinzugefügte Etiketten werden nicht verschoben.",
    ),
    (
        "Name processed labels by date and recipient",
        "Verarbeitete Etiketten nach Datum und Empfänger benennen",
    ),
    (
        "Moved labels are renamed to the print date and the ship-to name, such as 2026-12-14_Jane_Doe.pdf. Spaces in the name become underscores. A label whose name cannot be read keeps its own file name.",
        "Verschobene Etiketten erhalten das Druckdatum und den Namen des Empfängers, etwa 2026-12-14_Jane_Doe.pdf. Leerzeichen im Namen werden zu Unterstrichen. Ein Etikett, dessen Name nicht gelesen werden kann, behält seinen Dateinamen.",
    ),
    ("About ThermalPrint", "Über ThermalPrint"),
    ("Add labels…", "Etiketten hinzufügen…"),
    ("Advanced driver resolution", "Erweiterte Treiberauflösung"),
    ("Copies", "Kopien"),
    ("Height", "Höhe"),
    ("Width", "Breite"),
    ("W", "B"),
    ("H", "H"),
    (
        "Import PDF or image labels (Ctrl+O)",
        "PDF- oder Bild-Etiketten importieren (Strg+O)",
    ),
    ("Printing service: CUPS", "Druckdienst: CUPS"),
    (
        "Refresh available CUPS printers",
        "Verfügbare CUPS-Drucker aktualisieren",
    ),
    ("Rendering DPI", "Render-DPI"),
    ("Save", "Speichern"),
    ("Serial variable", "Seriennummern-Variable"),
    (
        "Swap label width and height",
        "Breite und Höhe des Etiketts tauschen",
    ),
    ("Swap portrait / landscape", "Hoch-/Querformat tauschen"),
    ("Templates", "Vorlagen"),
    ("Zoom in", "Vergrößern"),
    ("Zoom out", "Verkleinern"),
    (
        "A successful submission means CUPS accepted the job; check physical output and barcode readability.",
        "Eine erfolgreiche Übergabe bedeutet, dass CUPS den Auftrag akzeptiert hat; prüfen Sie den Ausdruck und die Lesbarkeit des Barcodes.",
    ),
    ("Actual size", "Tatsächliche Größe"),
    (
        "Add new PDF and image labels automatically when they appear in a folder, such as Downloads. Files already there when you turn this on are ignored; labels saved while ThermalPrint is closed are added when it opens.",
        "Neue PDF- und Bildetiketten automatisch hinzufügen, sobald sie in einem Ordner wie Downloads erscheinen. Dateien, die beim Einschalten schon da sind, werden ignoriert; Etiketten, die bei geschlossenem ThermalPrint gespeichert wurden, kommen beim Öffnen hinzu.",
    ),
    ("Alignment", "Ausrichtung"),
    ("Back", "Zurück"),
    ("Backward", "Nach hinten"),
    (
        "Barcode or QR code content",
        "Inhalt des Barcodes oder QR-Codes",
    ),
    (
        "Black-and-white threshold (advanced)",
        "Schwarz-Weiß-Schwelle (erweitert)",
    ),
    ("Bold", "Fett"),
    ("Cancel", "Abbrechen"),
    ("Center", "Zentriert"),
    ("Check CUPS job status", "CUPS-Auftragsstatus prüfen"),
    (
        "Check jobs submitted to the selected CUPS printer",
        "Prüft die an den gewählten CUPS-Drucker gesendeten Aufträge",
    ),
    (
        "Check jobs submitted to the selected printer",
        "Prüft die an den gewählten Drucker gesendeten Aufträge",
    ),
    (
        "Check the original crop, then confirm it in the left panel.",
        "Prüfen Sie den ursprünglichen Zuschnitt und bestätigen Sie ihn im linken Bereich.",
    ),
    (
        "Choose a printer in Print Center first.",
        "Wählen Sie zuerst im Druckcenter einen Drucker.",
    ),
    (
        "Choose a printer in Print Center to print this design. Export is available without a printer.",
        "Wählen Sie im Druckcenter einen Drucker, um dieses Design zu drucken. Der Export funktioniert auch ohne Drucker.",
    ),
    ("Choose folder…", "Ordner wählen…"),
    ("Clear", "Entfernen"),
    ("Clear history", "Verlauf löschen"),
    ("Close", "Schließen"),
    ("Copy version information", "Versionsinformationen kopieren"),
    ("Credits and license", "Danksagungen und Lizenz"),
    ("Custom scale", "Benutzerdefinierte Skalierung"),
    (
        "Default processing preserves tones. Thresholding can damage fine barcode detail.",
        "Die Standardverarbeitung erhält Tonwerte. Die Schwellenwertbildung kann feine Barcode-Details beschädigen.",
    ),
    ("Delete", "Löschen"),
    (
        "Delete all selected objects",
        "Alle ausgewählten Objekte löschen",
    ),
    ("Delete selected", "Auswahl löschen"),
    ("Delete selected objects", "Ausgewählte Objekte löschen"),
    (
        "Design a custom label or prepare a downloaded shipping label.",
        "Gestalten Sie ein eigenes Etikett oder bereiten Sie ein heruntergeladenes Versandetikett vor.",
    ),
    (
        "Design and prepare thermal labels for Linux.",
        "Thermoetiketten für Linux gestalten und vorbereiten.",
    ),
    (
        "Design and prepare thermal labels for macOS.",
        "Thermoetiketten für macOS gestalten und vorbereiten.",
    ),
    ("Discard", "Verwerfen"),
    (
        "Drag to draw. Drag inside to move; drag a corner to resize. Crop coordinates refer to the original page.",
        "Ziehen zum Zeichnen. Im Rahmen ziehen zum Verschieben, an einer Ecke ziehen zum Skalieren. Die Zuschnittkoordinaten beziehen sich auf die Originalseite.",
    ),
    (
        "Drag to move · square to resize · circle to rotate · Shift: 15°",
        "Ziehen zum Verschieben · Quadrat zum Skalieren · Kreis zum Drehen · Umschalt: 15°",
    ),
    (
        "Drag to rotate freely. Hold Shift to snap to 15°.",
        "Ziehen zum freien Drehen. Mit Umschalt rasten Sie in 15°-Schritten ein.",
    ),
    (
        "Driver default resolution",
        "Standardauflösung des Treibers",
    ),
    (
        "Drop PDFs or images to build a print queue",
        "PDFs oder Bilder hierher ziehen, um eine Druckwarteschlange zu erstellen",
    ),
    (
        "Drop a downloaded label anywhere.",
        "Ziehen Sie ein heruntergeladenes Etikett einfach irgendwohin.",
    ),
    ("Duplicate", "Duplizieren"),
    (
        "Duplicate selected objects (Ctrl+D)",
        "Ausgewählte Objekte duplizieren (Strg+D)",
    ),
    (
        "Embedded image. Resize with W/H or the canvas handle.",
        "Eingebettetes Bild. Größe mit B/H oder dem Griff auf der Zeichenfläche ändern.",
    ),
    (
        "Enter your real product code or reference",
        "Geben Sie Ihren echten Produktcode oder Ihre Referenz ein",
    ),
    (
        "Every row is checked first; nothing prints if a row has a problem.",
        "Zuerst wird jede Zeile geprüft; bei einem Problem wird nichts gedruckt.",
    ),
    ("Explore ThermalPrint", "ThermalPrint entdecken"),
    ("Export", "Exportieren"),
    (
        "Export the prepared label as PDF",
        "Das vorbereitete Etikett als PDF exportieren",
    ),
    (
        "Export the prepared label as PNG",
        "Das vorbereitete Etikett als PNG exportieren",
    ),
    ("File", "Datei"),
    ("Filled", "Gefüllt"),
    (
        "Fit label to canvas and reset panning",
        "Etikett an Zeichenfläche anpassen und Verschiebung zurücksetzen",
    ),
    (
        "Fit label to the preview area",
        "Etikett an den Vorschaubereich anpassen",
    ),
    ("Fit within paper", "In Papier einpassen"),
    ("Focus canvas", "Zeichenfläche fokussieren"),
    ("Font size in points", "Schriftgröße in Punkt"),
    ("Forward", "Nach vorn"),
    (
        "From any marketplace or carrier. No account needed.",
        "Von jedem Marktplatz oder Versanddienstleister. Kein Konto nötig.",
    ),
    (
        "Hide navigation and properties to expand the canvas",
        "Navigation und Eigenschaften ausblenden, um die Zeichenfläche zu vergrößern",
    ),
    ("Horizontal", "Horizontal"),
    (
        "Horizontal print offset in millimeters",
        "Horizontaler Druckversatz in Millimetern",
    ),
    (
        "I checked the crop and barcode edges",
        "Ich habe Zuschnitt und Barcode-Ränder geprüft",
    ),
    (
        "If the loaded paper matches the printer media, match the output below. Otherwise select media that matches the label size you want.",
        "Wenn das eingelegte Papier dem Druckermedium entspricht, passen Sie die Ausgabe unten an. Wählen Sie andernfalls ein Medium passend zur gewünschten Etikettengröße.",
    ),
    (
        "If the loaded paper matches the printer media, use the button below. To keep the current label size, choose matching media in Print Center instead.",
        "Wenn das eingelegte Papier dem Druckermedium entspricht, verwenden Sie die Schaltfläche unten. Um die aktuelle Etikettengröße beizubehalten, wählen Sie stattdessen im Druckcenter ein passendes Medium.",
    ),
    ("Job status", "Auftragsstatus"),
    ("Label", "Etikett"),
    ("Label height in millimeters", "Etiketthöhe in Millimetern"),
    ("Label name", "Etikettenname"),
    (
        "Label setup (no selection)",
        "Etiketteneinrichtung (keine Auswahl)",
    ),
    ("Label stock", "Etikettenmaterial"),
    (
        "Label width in millimeters",
        "Etikettenbreite in Millimetern",
    ),
    ("Labels, ready to go.", "Etiketten, startklar."),
    ("Left", "Links"),
    ("MIT License", "MIT-Lizenz"),
    ("Main menu", "Hauptmenü"),
    (
        "Match label to printer media",
        "Etikett an Druckermedium anpassen",
    ),
    (
        "Match output to printer media",
        "Ausgabe an Druckermedium anpassen",
    ),
    ("More from the author", "Mehr vom Autor"),
    (
        "Move label earlier in the print queue",
        "Etikett in der Druckwarteschlange nach vorn verschieben",
    ),
    (
        "Move label later in the print queue",
        "Etikett in der Druckwarteschlange nach hinten verschieben",
    ),
    (
        "Move object one layer backward",
        "Objekt eine Ebene nach hinten",
    ),
    (
        "Move object one layer forward",
        "Objekt eine Ebene nach vorn",
    ),
    ("New label", "Neues Etikett"),
    ("No folder chosen", "Kein Ordner gewählt"),
    (
        "No printer selected. Export is available without a printer.",
        "Kein Drucker gewählt. Der Export funktioniert auch ohne Drucker.",
    ),
    ("Object", "Objekt"),
    ("Object height in millimeters", "Objekthöhe in Millimetern"),
    (
        "Object horizontal position in millimeters",
        "Horizontale Objektposition in Millimetern",
    ),
    ("Object text", "Objekttext"),
    (
        "Object vertical position in millimeters",
        "Vertikale Objektposition in Millimetern",
    ),
    ("Object width in millimeters", "Objektbreite in Millimetern"),
    ("Open", "Öffnen"),
    (
        "Open a saved label design",
        "Ein gespeichertes Etikettendesign öffnen",
    ),
    ("Open import queue", "Importwarteschlange öffnen"),
    (
        "Open imported labels for review",
        "Importierte Etiketten zur Prüfung öffnen",
    ),
    (
        "Open this label for review",
        "Dieses Etikett zur Prüfung öffnen",
    ),
    ("Original / crop", "Original / Zuschnitt"),
    (
        "Output label proportions",
        "Proportionen des Ausgabeetiketts",
    ),
    ("Output label size", "Größe des Ausgabeetiketts"),
    ("Output settings", "Ausgabeeinstellungen"),
    ("Page", "Seite"),
    ("Prepare your label", "Bereiten Sie Ihr Etikett vor"),
    ("Preview row", "Vorschau der Zeile"),
    ("Preview row number", "Zeilennummer der Vorschau"),
    (
        "Preview the final label as it will print",
        "Vorschau des fertigen Etiketts, wie es gedruckt wird",
    ),
    ("Print", "Drucken"),
    ("Print Center", "Druckcenter"),
    ("Print alignment test", "Ausrichtungstest drucken"),
    ("Print label   Ctrl+P", "Etikett drucken   Strg+P"),
    (
        "Print label using the selected printer",
        "Etikett mit dem gewählten Drucker drucken",
    ),
    (
        "Print one label per row of a spreadsheet, filling ${column} placeholders",
        "Pro Tabellenzeile ein Etikett drucken und die ${column}-Platzhalter füllen",
    ),
    ("Print using raw ZPL", "Mit Roh-ZPL drucken"),
    ("Printer & media", "Drucker und Medien"),
    ("Printer queue", "Druckerwarteschlange"),
    ("Printer resolution", "Druckerauflösung"),
    ("Printer status", "Druckerstatus"),
    ("Printing terms", "Druckbegriffe"),
    (
        "Prints a ruler label with a 1 mm border so you can measure the offset",
        "Druckt ein Lineal-Etikett mit 1-mm-Rand, um den Versatz zu messen",
    ),
    ("Properties", "Eigenschaften"),
    ("Properties panel", "Eigenschaftenbereich"),
    (
        "Put ${column} placeholders in text, barcode, and QR content. Each row of your spreadsheet becomes one label.",
        "Setzen Sie ${column}-Platzhalter in Text, Barcode und QR-Inhalt. Jede Zeile Ihrer Tabelle wird zu einem Etikett.",
    ),
    ("QR code content", "QR-Code-Inhalt"),
    ("QR content", "QR-Inhalt"),
    ("Queue & diagnostics", "Warteschlange und Diagnose"),
    ("Quit", "Beenden"),
    (
        "Raw ZPL: verify printer compatibility and loaded label size.",
        "Roh-ZPL: Druckerkompatibilität und eingelegte Etikettengröße prüfen.",
    ),
    ("Recent documents", "Zuletzt verwendet"),
    ("Recent prints", "Letzte Drucke"),
    ("Redo (Ctrl+Y)", "Wiederholen (Strg+Y)"),
    ("Refresh printers", "Drucker aktualisieren"),
    (
        "Remove this label from the import queue",
        "Dieses Etikett aus der Importwarteschlange entfernen",
    ),
    (
        "Requires a ZPL-compatible printer and raw CUPS queue.",
        "Erfordert einen ZPL-kompatiblen Drucker und eine rohe CUPS-Warteschlange.",
    ),
    ("Reset offset", "Versatz zurücksetzen"),
    (
        "Reset the crop to use the entire original page",
        "Zuschnitt zurücksetzen, um die gesamte Originalseite zu verwenden",
    ),
    ("Reset to entire page", "Auf ganze Seite zurücksetzen"),
    ("Right", "Rechts"),
    ("Rotate", "Drehen"),
    ("Rotation", "Drehung"),
    ("Save as…", "Speichern unter…"),
    ("Save changes?", "Änderungen speichern?"),
    ("Save design (Ctrl+S)", "Design speichern (Strg+S)"),
    (
        "Save your changes to keep them, or discard them to continue.",
        "Speichern Sie Ihre Änderungen, um sie zu behalten, oder verwerfen Sie sie, um fortzufahren.",
    ),
    (
        "Select an object on the canvas.",
        "Wählen Sie ein Objekt auf der Zeichenfläche.",
    ),
    ("Select label object", "Etikettenobjekt auswählen"),
    (
        "Select printer media in Print Center before printing.",
        "Wählen Sie vor dem Drucken das Druckermedium im Druckcenter.",
    ),
    (
        "Set the canvas dimensions to the selected printer stock. Object sizes and positions are preserved; Ctrl+Z undoes this change.",
        "Setzt die Maße der Zeichenfläche auf das gewählte Druckermedium. Objektgrößen und -positionen bleiben erhalten; Strg+Z macht die Änderung rückgängig.",
    ),
    (
        "Set up your printer and check your next print run.",
        "Richten Sie Ihren Drucker ein und prüfen Sie Ihren nächsten Druckauftrag.",
    ),
    (
        "Settings above are remembered for each printer. Use the offset if labels print slightly off-center.",
        "Die obigen Einstellungen werden pro Drucker gespeichert. Nutzen Sie den Versatz, wenn Etiketten leicht verschoben drucken.",
    ),
    (
        "Shape stroke width in millimeters",
        "Konturstärke der Form in Millimetern",
    ),
    (
        "Shift-click to select multiple objects. Use Ctrl+C/V, Ctrl+D, Delete, Ctrl+Z/Y.",
        "Mit Umschalt+Klick mehrere Objekte auswählen. Nutzen Sie Strg+C/V, Strg+D, Entf, Strg+Z/Y.",
    ),
    ("Show grid", "Raster anzeigen"),
    ("Show value below bars", "Wert unter den Balken anzeigen"),
    ("Snap to grid", "Am Raster ausrichten"),
    (
        "Text · ${date} and ${serial} are dynamic",
        "Text · ${date} und ${serial} sind dynamisch",
    ),
    ("Thermal label", "Thermoetikett"),
    (
        "These dimensions control the output and stock preview. Match them to the printer media size above.",
        "Diese Maße steuern die Ausgabe und die Medienvorschau. Passen Sie sie an das oben gewählte Druckermedium an.",
    ),
    (
        "This row cannot be previewed. Printing will report the problem.",
        "Diese Zeile kann nicht in der Vorschau angezeigt werden. Beim Drucken wird das Problem gemeldet.",
    ),
    ("Undo (Ctrl+Z)", "Rückgängig (Strg+Z)"),
    (
        "Update the output width and height to match the selected printer stock",
        "Ausgabebreite und -höhe an das gewählte Druckermedium anpassen",
    ),
    ("Vertical", "Vertikal"),
    (
        "Vertical print offset in millimeters",
        "Vertikaler Druckversatz in Millimetern",
    ),
    ("View", "Ansicht"),
    (
        "View the next label (Alt+Right)",
        "Nächstes Etikett anzeigen (Alt+Right)",
    ),
    (
        "View the original document and adjust the crop",
        "Originaldokument ansehen und Zuschnitt anpassen",
    ),
    (
        "View the previous label (Alt+Left)",
        "Vorheriges Etikett anzeigen (Alt+Left)",
    ),
    ("WORKSPACE", "ARBEITSBEREICH"),
    ("Watch a folder", "Ordner überwachen"),
    ("Watch for new labels", "Auf neue Etiketten achten"),
    (
        "Your label has unsaved changes.",
        "Ihr Etikett hat ungespeicherte Änderungen.",
    ),
    ("Your label workspace", "Ihr Etikettenarbeitsplatz"),
    ("Home", "Start"),
    ("Label Designer", "Etikettendesigner"),
    ("Import & Convert", "Importieren"),
    (
        "Open your workspace and label templates",
        "Arbeitsbereich und Etikettenvorlagen öffnen",
    ),
    (
        "Create and edit a custom label",
        "Ein eigenes Etikett erstellen und bearbeiten",
    ),
    (
        "Import, crop, and prepare existing labels",
        "Bestehende Etiketten importieren, zuschneiden und vorbereiten",
    ),
    (
        "Configure printer, stock, and queue settings",
        "Drucker, Medien und Warteschlange konfigurieren",
    ),
    ("Create a label", "Etikett erstellen"),
    ("Build something of your own", "Gestalten Sie etwas Eigenes"),
    (
        "Add text, shapes, barcodes and QR codes to a precisely sized canvas.",
        "Fügen Sie Text, Formen, Barcodes und QR-Codes zu einer exakt bemessenen Zeichenfläche hinzu.",
    ),
    ("Create new label", "Neues Etikett erstellen"),
    ("Import & convert", "Importieren und konvertieren"),
    (
        "Get existing labels ready to print",
        "Bestehende Etiketten druckfertig machen",
    ),
    (
        "Open PDFs or images, remove instructions, review crops, then print in order.",
        "PDFs oder Bilder öffnen, Anleitungen entfernen, Zuschnitte prüfen und der Reihe nach drucken.",
    ),
    ("Open existing labels", "Bestehende Etiketten öffnen"),
    ("Project & source code", "Projekt und Quellcode"),
    (
        "Documentation, releases, and source",
        "Dokumentation, Releases und Quellcode",
    ),
    ("Report an issue", "Problem melden"),
    (
        "Share a bug or suggest an improvement",
        "Einen Fehler melden oder eine Verbesserung vorschlagen",
    ),
    ("Created by", "Erstellt von"),
    (
        "Free to use, modify, and share",
        "Frei nutzbar, veränderbar und teilbar",
    ),
    ("Thermal labels", "Thermoetiketten"),
    ("Linux app", "Linux-App"),
    ("macOS app", "macOS-App"),
    ("Check for updates", "Nach Updates suchen"),
    (
        "Once a day, look on GitHub for a newer version of ThermalPrint",
        "Einmal täglich auf GitHub nach einer neueren Version von ThermalPrint suchen",
    ),
    (
        "Version {version} is available",
        "Version {version} ist verfügbar",
    ),
    (
        "Open the download page for the new version",
        "Die Downloadseite der neuen Version öffnen",
    ),
    ("Open source", "Open Source"),
    ("Version copied", "Version kopiert"),
    (
        "Power tools for your desktop",
        "Leistungsstarke Werkzeuge für Ihren Desktop",
    ),
    ("Battery health for GNOME", "Akkugesundheit für GNOME"),
    ("Version", "Version"),
    ("Preparing", "Vorbereitung"),
    (
        "Wait for the current operation to finish.",
        "Warten Sie, bis der aktuelle Vorgang abgeschlossen ist.",
    ),
    ("Add a label", "Etikett hinzufügen"),
    (
        "Import a PDF or image to start preparing a print.",
        "Importieren Sie ein PDF oder Bild, um einen Druck vorzubereiten.",
    ),
    ("Adjust the layout", "Layout anpassen"),
    (
        "The label would be clipped. Use Fit within paper or change the output dimensions.",
        "Das Etikett würde abgeschnitten. Verwenden Sie „In Papier einpassen“ oder ändern Sie die Ausgabemaße.",
    ),
    ("Review the crop", "Zuschnitt prüfen"),
    (
        "Check the original crop and barcode edges, then confirm the review in Extract.",
        "Prüfen Sie den ursprünglichen Zuschnitt und die Barcode-Ränder und bestätigen Sie die Prüfung unter „Extrahieren“.",
    ),
    ("Preparing preview", "Vorschau wird erstellt"),
    (
        "The label preview is being generated.",
        "Die Etikettenvorschau wird erstellt.",
    ),
    ("Choose a printer", "Drucker wählen"),
    (
        "Select an available printer before printing. You can still export a prepared label.",
        "Wählen Sie vor dem Drucken einen verfügbaren Drucker. Ein vorbereitetes Etikett können Sie weiterhin exportieren.",
    ),
    ("Choose printer media", "Druckermedium wählen"),
    (
        "Select a supported media size that matches the loaded labels.",
        "Wählen Sie ein unterstütztes Medienformat, das zu den eingelegten Etiketten passt.",
    ),
    (
        "Label size differs from printer media",
        "Etikettengröße weicht vom Druckermedium ab",
    ),
    ("Ready to submit", "Bereit zum Senden"),
    ("Printer configured", "Drucker konfiguriert"),
    ("Verify the loaded stock", "Eingelegtes Medium prüfen"),
    (
        "The driver does not report dimensions for this media. Check that the loaded labels match the output size.",
        "Der Treiber meldet keine Maße für dieses Medium. Prüfen Sie, ob die eingelegten Etiketten der Ausgabegröße entsprechen.",
    ),
    (
        "Crop reviewed and output prepared. Check the loaded stock before printing.",
        "Zuschnitt geprüft und Ausgabe vorbereitet. Prüfen Sie vor dem Drucken das eingelegte Medium.",
    ),
    (
        "Media matches the output dimensions. Import or design a label to print.",
        "Das Medium entspricht den Ausgabemaßen. Importieren oder gestalten Sie ein Etikett zum Drucken.",
    ),
    ("Blank custom", "Leer"),
    ("Shipping 4 × 6", "Versand 4 × 6"),
    ("Return address", "Absender"),
    ("Product barcode", "Produkt-Barcode"),
    ("Inventory", "Inventar"),
    ("QR code", "QR-Code"),
    ("Asset tracking", "Anlagenverfolgung"),
    ("Shelf", "Regal"),
    ("Price tag", "Preisschild"),
    ("Name label", "Namensschild"),
    ("Fragile", "Zerbrechlich"),
    ("Help", "Hilfe"),
    ("Help & Manual", "Hilfe & Handbuch"),
    ("Tray icon restored", "Infobereichsymbol wiederhergestellt"),
    (
        "Open the user manual in your browser (F1)",
        "Benutzerhandbuch im Browser öffnen (F1)",
    ),
    ("Save as template…", "Als Vorlage speichern…"),
    (
        "Keep this design in your Templates menu, named after the label",
        "Dieses Design im Vorlagenmenü behalten, benannt nach der Etikette",
    ),
    ("Smart guides", "Intelligente Hilfslinien"),
    (
        "Snap to other objects' edges and centers while dragging",
        "Beim Ziehen an Kanten und Mitten anderer Objekte einrasten",
    ),
    ("Show printable area", "Druckbereich anzeigen"),
    (
        "Shade the border your printer cannot print on",
        "Den Rand abdunkeln, den dein Drucker nicht bedrucken kann",
    ),
    (
        "These objects reach into the printer's unprintable border and may be cut off:",
        "Diese Objekte reichen in den nicht bedruckbaren Rand des Druckers und können abgeschnitten werden:",
    ),
    ("Your templates", "Deine Vorlagen"),
    ("Remove this template", "Diese Vorlage entfernen"),
    ("Grid size", "Rastergröße"),
    ("Grid size in millimeters", "Rastergröße in Millimetern"),
    ("Align", "Ausrichten"),
    ("Distribute evenly", "Gleichmäßig verteilen"),
    ("Center on label", "Auf der Etikette zentrieren"),
    ("Lock all", "Alle sperren"),
    ("Unlock all", "Alle entsperren"),
    ("Rotate 90°", "90° drehen"),
    (
        "Turn the object a quarter turn clockwise",
        "Das Objekt eine Vierteldrehung im Uhrzeigersinn drehen",
    ),
    ("Flip horizontally", "Horizontal spiegeln"),
    ("Flip vertically", "Vertikal spiegeln"),
    ("Lock position and size", "Position und Größe sperren"),
    ("Italic", "Kursiv"),
    ("Inverse", "Invertiert"),
    (
        "White letters on a black box",
        "Weiße Buchstaben auf schwarzem Kasten",
    ),
    ("Wrap long lines", "Lange Zeilen umbrechen"),
    (
        "Shrink to fit the box",
        "Verkleinern, bis es in den Rahmen passt",
    ),
    ("Line spacing", "Zeilenabstand"),
    ("Line spacing multiplier", "Zeilenabstand-Faktor"),
    ("Text size", "Textgröße"),
    (
        "Readable text size in points",
        "Größe des lesbaren Textes in Punkt",
    ),
    ("Text above the bars", "Text über den Balken"),
    ("QR error correction level", "QR-Fehlerkorrekturstufe"),
    ("Contrast", "Kontrast"),
    ("Image contrast in percent", "Bildkontrast in Prozent"),
    ("Cut-off", "Schwellenwert"),
    (
        "Pixels darker than this print black",
        "Dunklere Pixel werden schwarz gedruckt",
    ),
    ("Invert black and white", "Schwarz und Weiß vertauschen"),
    ("Reset image adjustments", "Bildanpassungen zurücksetzen"),
    (
        "Spacing of the guide grid. Snapping moves in steps of a fifth of it.",
        "Abstand des Hilfsrasters. Das Einrasten erfolgt in Schritten von einem Fünftel.",
    ),
    (
        "A locked object cannot be moved, resized, rotated, or deleted from the canvas",
        "Ein gesperrtes Objekt kann auf der Fläche nicht verschoben, skaliert, gedreht oder gelöscht werden",
    ),
    (
        "Break lines at spaces so they fit the box width",
        "Zeilen an Leerzeichen umbrechen, damit sie in die Rahmenbreite passen",
    ),
    (
        "Make the text smaller until all of it fits inside the box",
        "Den Text verkleinern, bis er vollständig in den Rahmen passt",
    ),
    (
        "More error correction survives more damage but makes a denser code",
        "Mehr Fehlerkorrektur übersteht mehr Schäden, ergibt aber einen dichteren Code",
    ),
    (
        "How the image is reduced to black and white",
        "Wie das Bild auf Schwarzweiß reduziert wird",
    ),
    ("Align left", "Linksbündig ausrichten"),
    ("Align center", "Zentriert ausrichten"),
    ("Align right", "Rechtsbündig ausrichten"),
    ("Align top", "Oben ausrichten"),
    ("Align middle", "In der Mitte ausrichten"),
    ("Align bottom", "Unten ausrichten"),
    ("Distribute horizontally", "Horizontal verteilen"),
    ("Distribute vertically", "Vertikal verteilen"),
    (
        "Center horizontally on label",
        "Horizontal auf der Etikette zentrieren",
    ),
    (
        "Center vertically on label",
        "Vertikal auf der Etikette zentrieren",
    ),
    (
        "Lock all selected objects",
        "Alle ausgewählten Objekte sperren",
    ),
    (
        "Unlock all selected objects",
        "Alle ausgewählten Objekte entsperren",
    ),
    (
        "Return the image mode, contrast, and cut-off to their defaults",
        "Bildmodus, Kontrast und Schwellenwert auf die Standardwerte zurücksetzen",
    ),
    ("Website", "Website"),
    ("Wi-Fi", "WLAN"),
    ("Contact card", "Visitenkarte"),
    ("Email", "E-Mail"),
    ("Phone number", "Telefonnummer"),
    ("Build the content", "Inhalt erstellen"),
    ("Kind of QR content", "Art des QR-Inhalts"),
    ("Web address", "Webadresse"),
    ("Network name", "Netzwerkname"),
    ("Password", "Passwort"),
    ("WPA / WPA2", "WPA / WPA2"),
    ("WEP", "WEP"),
    ("No password", "Kein Passwort"),
    ("Hidden network", "Verstecktes Netzwerk"),
    ("Name", "Name"),
    ("Organization", "Organisation"),
    ("Phone", "Telefon"),
    ("Email address", "E-Mail-Adresse"),
    ("Address", "Adresse"),
    ("Subject", "Betreff"),
    ("Message", "Nachricht"),
    ("Use this content", "Diesen Inhalt verwenden"),
    (
        "Replace the QR content with what you entered",
        "Den QR-Inhalt durch Ihre Eingaben ersetzen",
    ),
    (
        "Unsaved changes from your last session were found:",
        "Nicht gespeicherte Änderungen aus deiner letzten Sitzung wurden gefunden:",
    ),
    ("Restore", "Wiederherstellen"),
    (
        "Reopen the design from your last session as an unsaved copy",
        "Das Design deiner letzten Sitzung als ungespeicherte Kopie öffnen",
    ),
    (
        "Delete the recovered copy",
        "Die wiederhergestellte Kopie löschen",
    ),
    ("Template gallery", "Vorlagengalerie"),
    ("Search", "Suchen"),
    ("Search templates", "Vorlagen suchen"),
    (
        "Nothing saved yet. Use File → Save as template… to add one.",
        "Noch nichts gespeichert. Mit Datei → Als Vorlage speichern… kannst du eine hinzufügen.",
    ),
    ("Print on a sheet", "Auf einem Bogen drucken"),
    ("Paper", "Papier"),
    ("Resolution", "Auflösung"),
    ("Columns", "Spalten"),
    ("Rows", "Zeilen"),
    ("Page margin", "Seitenrand"),
    ("Page margin in millimeters", "Seitenrand in Millimetern"),
    ("How many labels", "Wie viele Etiketten"),
    ("Number of labels", "Anzahl der Etiketten"),
    ("Fit as many as possible", "So viele wie möglich"),
    (
        "Choose the most columns and rows of this label size that fit the page",
        "Die meisten Spalten und Zeilen dieser Etikettengröße wählen, die auf die Seite passen",
    ),
    (
        "The selected printer does not list this paper. You can still save a PDF.",
        "Der gewählte Drucker führt dieses Papier nicht auf. Du kannst trotzdem ein PDF speichern.",
    ),
    ("Save as PDF", "Als PDF speichern"),
    (
        "Save the sheet as a PDF file",
        "Den Bogen als PDF-Datei speichern",
    ),
    ("Print sheet", "Bogen drucken"),
    (
        "Send the sheet to the selected printer",
        "Den Bogen an den gewählten Drucker senden",
    ),
    ("labels per page", "Etiketten pro Seite"),
    ("page", "Seite"),
    ("pages", "Seiten"),
    ("Print a number range", "Nummernbereich drucken"),
    (
        "Put ${serial} in text, barcode, or QR content. Use ${serial:4} for numbers padded with zeros, like 0007. Add a prefix by typing it before the number, for example INV-${serial:4}.",
        "Setze ${serial} in Text, Barcode oder QR-Inhalt. Mit ${serial:4} werden Zahlen mit Nullen aufgefüllt, etwa 0007. Ein Präfix schreibst du vor die Zahl, zum Beispiel INV-${serial:4}.",
    ),
    ("First number", "Erste Nummer"),
    ("Step", "Schrittweite"),
    ("Step between numbers", "Schrittweite zwischen den Nummern"),
    ("Serials", "Seriennummern"),
    (
        "This design has no ${serial} yet, so every label would be the same.",
        "Dieses Design enthält noch kein ${serial}, daher wären alle Etiketten gleich.",
    ),
    ("Print labels:", "Etiketten drucken:"),
    (
        "Every label is checked first; nothing prints if one has a problem.",
        "Jede Etikette wird zuerst geprüft; bei einem Problem wird nichts gedruckt.",
    ),
    ("Template gallery…", "Vorlagengalerie…"),
    (
        "Browse the built-in templates and your own with previews",
        "Die integrierten und eigenen Vorlagen mit Vorschau durchsuchen",
    ),
    ("Print on a sheet…", "Auf einem Bogen drucken…"),
    ("Print a number range…", "Nummernbereich drucken…"),
    (
        "Print labels numbered by ${serial} with a start, step, and count",
        "Etiketten nummeriert mit ${serial} drucken, mit Start, Schritt und Anzahl",
    ),
    ("Address book", "Adressbuch"),
    (
        "Nothing saved yet. Select a text object and choose Save to address book.",
        "Noch nichts gespeichert. Wähle ein Textobjekt und dann Im Adressbuch speichern.",
    ),
    ("Remove this address", "Diese Adresse entfernen"),
    ("Symbols", "Symbole"),
    ("Your logos", "Deine Logos"),
    ("Remove this logo", "Dieses Logo entfernen"),
    ("Symbols and logos", "Symbole und Logos"),
    (
        "Auto-length (continuous roll)",
        "Automatische Länge (Endlosrolle)",
    ),
    (
        "Print only as long as the content needs, plus a bottom margin. Use it with continuous label rolls.",
        "Nur so lang drucken, wie der Inhalt braucht, plus unterer Rand. Für Endlos-Etikettenrollen.",
    ),
    ("Bottom margin", "Unterer Rand"),
    (
        "Bottom margin in millimeters",
        "Unterer Rand in Millimetern",
    ),
    ("Printed length", "Gedruckte Länge"),
    ("Save to address book", "Im Adressbuch speichern"),
    (
        "Keep this text, named after its first line, in your address book",
        "Diesen Text, benannt nach der ersten Zeile, im Adressbuch behalten",
    ),
    ("Font", "Schrift"),
    (
        "This font is not installed on this computer, so the built-in font is used.",
        "Diese Schrift ist auf diesem Computer nicht installiert, daher wird die integrierte verwendet.",
    ),
    (
        "Add a font from a .ttf or .otf file",
        "Eine Schrift aus einer .ttf- oder .otf-Datei hinzufügen",
    ),
    ("Save as logo", "Als Logo speichern"),
    (
        "Keep this image under Symbols and logos so you can add it to any label",
        "Dieses Bild unter Symbole und Logos behalten, um es zu jeder Etikette hinzuzufügen",
    ),
    ("Prints as", "Wird gedruckt als"),
    ("SSCC helper", "SSCC-Hilfe"),
    (
        "An SSCC numbers one pallet or parcel: extension digit, your GS1 company prefix, and a serial reference. The check digit is added for you.",
        "Ein SSCC nummeriert eine Palette oder ein Paket: Erweiterungsziffer, dein GS1-Firmenpräfix und eine Seriennummer. Die Prüfziffer wird für dich ergänzt.",
    ),
    ("Extension digit", "Erweiterungsziffer"),
    ("Company prefix", "Firmenpräfix"),
    ("Serial reference", "Seriennummer"),
    ("Use this SSCC", "Diesen SSCC verwenden"),
    (
        "Replace the barcode content with (00) and the SSCC",
        "Den Barcode-Inhalt durch (00) und den SSCC ersetzen",
    ),
    (
        "The logistics barcode for pallets and cartons. Type GS1 data such as (01)09506000134352(10)LOT7.",
        "Der Logistik-Barcode für Paletten und Kartons. GS1-Daten wie (01)09506000134352(10)LOT7 eingeben.",
    ),
    (
        "A small square symbol for GS1 data such as (01)09506000134352(10)LOT7. Put a batch or serial last.",
        "Ein kleines quadratisches Symbol für GS1-Daten wie (01)09506000134352(10)LOT7. Charge oder Serie ans Ende setzen.",
    ),
    ("Rotate 90° when printing", "Beim Drucken um 90° drehen"),
    (
        "For wide content: design the label turned on its side so the text reads straight, and it is rotated 90° when it prints, to fit the label stock as loaded.",
        "Für breite Inhalte: Das Etikett seitlich gedreht gestalten, damit der Text gerade zu lesen ist. Beim Drucken wird es um 90° gedreht, passend für die eingelegten Etiketten.",
    ),
    (
        "Rotated 90° counterclockwise to print on",
        "Zum Drucken um 90° gegen den Uhrzeigersinn gedreht auf",
    ),
    (
        "Rotated 90° clockwise to print on",
        "Zum Drucken um 90° im Uhrzeigersinn gedreht auf",
    ),
    ("Rotate the other way", "Andersherum drehen"),
    (
        "Which way the design faces on the printed label. Check “As printed” beside the canvas.",
        "In welche Richtung das Design auf dem gedruckten Etikett zeigt. Sieh dir „Gedruckt“ neben der Arbeitsfläche an.",
    ),
    (
        "Not available with rotated printing.",
        "Beim gedrehten Drucken nicht verfügbar.",
    ),
    ("Rotated printing.", "Gedreht drucken."),
    (
        "You are designing the label on its side. When it prints, it is rotated 90° counterclockwise to fit",
        "Du gestaltest das Etikett seitlich. Beim Drucken wird es um 90° gegen den Uhrzeigersinn gedreht, passend für",
    ),
    (
        "You are designing the label on its side. When it prints, it is rotated 90° clockwise to fit",
        "Du gestaltest das Etikett seitlich. Beim Drucken wird es um 90° im Uhrzeigersinn gedreht, passend für",
    ),
    (
        "See “As printed” in the corner.",
        "Siehe „Gedruckt“ in der Ecke.",
    ),
    ("As printed", "Gedruckt"),
    (
        "Rotated printing: Print rotates it 90° to fit",
        "Gedreht drucken: Drucken dreht es um 90°, passend für",
    ),
    ("Default (DejaVu Sans)", "Standard (DejaVu Sans)"),
    (
        "Built in · prints the same everywhere",
        "Integriert · druckt überall gleich",
    ),
    ("Your fonts", "Deine Schriften"),
    ("On this computer", "Auf diesem Computer"),
    ("Search fonts", "Schriften suchen"),
    ("No fonts match.", "Keine Schrift passt."),
    (
        "This font has no bold style. Choose a bold font instead.",
        "Diese Schrift hat keinen Fettschnitt. Wähle stattdessen eine fette Schrift.",
    ),
    (
        "Another computer needs this font installed to print the label the same way.",
        "Ein anderer Computer braucht diese Schrift, um das Etikett genauso zu drucken.",
    ),
    (
        "Condensed (Noto Sans Condensed)",
        "Schmal (Noto Sans Condensed)",
    ),
    (
        "Monospace (DejaVu Sans Mono)",
        "Dicktengleich (DejaVu Sans Mono)",
    ),
    ("Serif (DejaVu Serif)", "Serifen (DejaVu Serif)"),
    (
        "Headline (Noto Sans Display ExtraCondensed Black)",
        "Schlagzeile (Noto Sans Display ExtraCondensed Black)",
    ),
    ("Rounded (Varela Round)", "Abgerundet (Varela Round)"),
    ("Choose a font", "Schrift wählen"),
    // Label footer
    ("Label footer", "Etikettenfußzeile"),
    (
        "The footer QR code was left out because there is not enough blank space at the bottom of this label for it. The message still prints.",
        "Der QR-Code der Fußzeile wurde weggelassen, weil unten auf diesem Etikett nicht genug freier Platz dafür ist. Die Nachricht wird trotzdem gedruckt.",
    ),
    ("Print a footer message", "Fußzeilennachricht drucken"),
    ("Footer message", "Fußzeilennachricht"),
    ("QR code link or text", "Link oder Text des QR-Codes"),
    ("Footer QR code content", "Inhalt des Fußzeilen-QR-Codes"),
    (
        "Enter a message to print the footer. The QR code prints only with a message.",
        "Geben Sie eine Nachricht ein, um die Fußzeile zu drucken. Der QR-Code wird nur mit einer Nachricht gedruckt.",
    ),
    (
        "Scan a test print with your phone before printing a batch.",
        "Scannen Sie einen Testdruck mit Ihrem Telefon, bevor Sie einen Stapel drucken.",
    ),
    ("Reset footer", "Fußzeile zurücksetzen"),
    (
        "The QR text is too long to encode. Shorten it.",
        "Der QR-Text ist zu lang zum Kodieren. Kürzen Sie ihn.",
    ),
    (
        "The footer QR code was left out because it would be large on this short label. The message still prints.",
        "Der QR-Code der Fußzeile wurde weggelassen, weil er auf diesem kurzen Etikett zu groß wäre. Die Nachricht wird trotzdem gedruckt.",
    ),
    // 0.15.0: designer footer, overlap warning, symbols
    (
        "Add a QR code before the message",
        "QR-Code vor der Nachricht hinzufügen",
    ),
    (
        "Turn the footer off and restore the default message, QR code link, and alignment",
        "Fußzeile ausschalten und Standardnachricht, QR-Code-Link und Ausrichtung wiederherstellen",
    ),
    (
        "The footer was left out: part of the design is in the blank space it needs at the bottom of the label. Move objects up, choose another alignment, or turn the footer off. The label size is unchanged.",
        "Die Fußzeile wurde weggelassen: Ein Teil des Designs liegt im freien Bereich, den sie unten auf dem Etikett braucht. Verschieben Sie Objekte nach oben, wählen Sie eine andere Ausrichtung oder schalten Sie die Fußzeile aus. Die Etikettengröße bleibt gleich.",
    ),
    (
        "The footer was left out: the label is too small for it inside the printable area.",
        "Die Fußzeile wurde weggelassen: Das Etikett ist im druckbaren Bereich zu klein dafür.",
    ),
    (
        "Adds a small message, and if you like a QR code, along the bottom of labels you design here when you print them. Imported shipping labels never get a footer.",
        "Fügt beim Drucken eine kleine Nachricht und auf Wunsch einen QR-Code unten auf den hier gestalteten Etiketten hinzu. Importierte Versandetiketten erhalten nie eine Fußzeile.",
    ),
    (
        "Choose where the whole footer sits along the bottom edge. Pick a side where your design leaves blank space.",
        "Wählen Sie, wo die ganze Fußzeile am unteren Rand sitzt. Nehmen Sie eine Seite, auf der Ihr Design Platz frei lässt.",
    ),
    (
        "The label size and printable area never change. If that spot is not blank or is outside the printable area, the QR code, or the whole footer, is left out and a note says why. Exports do not include the footer.",
        "Etikettengröße und druckbarer Bereich ändern sich nie. Ist diese Stelle nicht frei oder liegt sie außerhalb des druckbaren Bereichs, wird der QR-Code oder die ganze Fußzeile weggelassen, und ein Hinweis nennt den Grund. Exporte enthalten die Fußzeile nicht.",
    ),
    (
        "Put the whole footer, QR code included, at the bottom-left",
        "Die ganze Fußzeile samt QR-Code unten links platzieren",
    ),
    (
        "Put the whole footer, QR code included, at the bottom center",
        "Die ganze Fußzeile samt QR-Code unten mittig platzieren",
    ),
    (
        "Put the whole footer, QR code included, at the bottom-right",
        "Die ganze Fußzeile samt QR-Code unten rechts platzieren",
    ),
    (
        "The footer fits: the canvas shows it where it will print.",
        "Die Fußzeile passt: Die Arbeitsfläche zeigt sie dort, wo sie gedruckt wird.",
    ),
    ("Footer", "Fußzeile"),
    (
        "Show the label footer settings in the properties panel",
        "Einstellungen der Etikettenfußzeile im Eigenschaftenbereich anzeigen",
    ),
    (
        "Print is off while a barcode or QR code overlaps another object. Move or resize them so they no longer touch, and Print turns back on.",
        "Drucken ist aus, solange ein Barcode oder QR-Code ein anderes Objekt überlappt. Verschieben Sie sie oder ändern Sie die Größe, bis sie sich nicht mehr berühren, dann ist Drucken wieder verfügbar.",
    ),
    (
        "Overlap: these codes touch another object, so Print is off until they are apart. Move or resize them:",
        "Überlappung: Diese Codes berühren ein anderes Objekt, daher ist Drucken aus, bis sie getrennt sind. Verschieben oder Größe ändern:",
    ),
    ("This side up", "Diese Seite oben"),
    ("Keep dry", "Vor Nässe schützen"),
    ("Recycling", "Recycling"),
    ("Hazard", "Gefahr"),
    ("Do not stack", "Nicht stapeln"),
    ("Keep cool", "Kühl lagern"),
    ("Keep out of sunlight", "Vor Sonnenlicht schützen"),
    ("Package", "Paket"),
    // Interface reorganization
    (
        "Check every barcode and QR code for content, size, clear space, overlap, and clipping",
        "Jeden Barcode und QR-Code auf Inhalt, Größe, Ruhezone, Überlappung und Abschneiden prüfen",
    ),
    (
        "Choose a printer on the Printer tab first. Stock profiles belong to a printer.",
        "Wählen Sie zuerst auf dem Tab Drucker einen Drucker. Etikettenprofile gehören zu einem Drucker.",
    ),
    ("Compact layout", "Kompaktes Layout"),
    ("Hide other notes", "Weitere Hinweise ausblenden"),
    ("Label footer…", "Etikettenfußzeile…"),
    ("Label footer (on)…", "Etikettenfußzeile (an)…"),
    (
        "Labels you print are listed here, so you can open or reprint them.",
        "Gedruckte Etiketten erscheinen hier, damit Sie sie öffnen oder erneut drucken können.",
    ),
    ("More notes", "Weitere Hinweise"),
    (
        "Tighter spacing, so more fits on a small screen",
        "Engere Abstände, damit auf kleinen Bildschirmen mehr Platz ist",
    ),
    ("Zoom to 100%", "Auf 100 % zoomen"),
    ("Printer", "Drucker"),
    ("Automation", "Automatisierung"),
    (
        "Place copies of this label on one page of any paper size your printer supports, for an office printer or a sheet of sticky labels. ${serial} counts up from one label to the next.",
        "Platziert Kopien dieses Etiketts auf einer Seite in jedem Papierformat, das dein Drucker unterstützt, für einen Bürodrucker oder einen Bogen Klebeetiketten. ${serial} zählt von einem Etikett zum nächsten hoch.",
    ),
    ("Printer paper size", "Papierformat des Druckers"),
    ("Custom size", "Eigenes Format"),
    (
        "Place several labels on one page of any paper size",
        "Mehrere Etiketten auf einer Seite in beliebigem Papierformat platzieren",
    ),
    (
        "Choose the paper or labels loaded in the printer. Custom uses the output dimensions.",
        "Wähle das Papier oder die Etiketten, die im Drucker liegen. Eigene Maße verwendet die Ausgabegröße.",
    ),
    (
        "Choose a printer and paper size, check alignment, and save it all as a stock profile you can load later.",
        "Wähle Drucker und Papierformat, prüfe die Ausrichtung und speichere alles als Materialprofil, das du später laden kannst.",
    ),
    ("Use the paper size", "Papierformat übernehmen"),
    ("Choose printer", "Drucker wählen"),
    ("Looking for printers…", "Drucker werden gesucht…"),
    (
        "No printers found. Add a printer in your system settings, then refresh.",
        "Keine Drucker gefunden. Füge in den Systemeinstellungen einen Drucker hinzu und aktualisiere dann.",
    ),
    ("Choose a printer first.", "Wähle zuerst einen Drucker."),
    ("Paper or label size", "Papier- oder Etikettenformat"),
    ("Custom dimensions", "Eigene Maße"),
    (
        "This printer does not list its paper sizes. Configure them in its driver.",
        "Dieser Drucker nennt keine Papierformate. Richte sie in seinem Treiber ein.",
    ),
    ("Saves:", "Speichert:"),
    (
        "For example: 4 × 6 shipping labels",
        "Zum Beispiel: 4 × 6 Versandetiketten",
    ),
    ("Replace stock profile", "Materialprofil ersetzen"),
    ("Stock profile saved", "Materialprofil gespeichert"),
    (
        "A profile with this name already exists for this printer. Saving replaces it.",
        "Für diesen Drucker gibt es schon ein Profil mit diesem Namen. Speichern ersetzt es.",
    ),
    (
        "You have reached the limit of saved stock profiles. Delete one to add another.",
        "Du hast die Höchstzahl gespeicherter Materialprofile erreicht. Lösche eines, um ein weiteres hinzuzufügen.",
    ),
    (
        "A stock profile remembers a printer with its paper size, resolution, and alignment. Load one to switch to all of it at once.",
        "Ein Materialprofil merkt sich einen Drucker mit Papierformat, Auflösung und Ausrichtung. Lade eines, um alles auf einmal umzustellen.",
    ),
    (
        "No saved stock yet. Set up the printer and paper, then save them below.",
        "Noch kein Material gespeichert. Richte Drucker und Papier ein und speichere sie unten.",
    ),
    ("Load", "Laden"),
    (
        "This printer is not connected",
        "Dieser Drucker ist nicht verbunden",
    ),
    ("Delete stock profile?", "Materialprofil löschen?"),
    ("Stock profile deleted", "Materialprofil gelöscht"),
    (
        "Choose the printer you will print on.",
        "Wähle den Drucker, auf dem du drucken wirst.",
    ),
    (
        "Choose the size loaded in the printer. Label printers list their label sizes; office printers list every paper size they support, such as Letter, Legal, or A4.",
        "Wähle das eingelegte Format. Etikettendrucker zeigen ihre Etikettenformate; Bürodrucker jedes unterstützte Papierformat, etwa Letter, Legal oder A4.",
    ),
    (
        "Optional. Print one test page and compare its 1 mm border to the edges. If it is off, move it with the offsets.",
        "Optional. Drucke eine Testseite und vergleiche ihren 1-mm-Rand mit den Kanten. Liegt er daneben, verschiebe ihn mit den Versätzen.",
    ),
    (
        "Name this setup so you can switch back to it in one click from Label stock.",
        "Gib dieser Einrichtung einen Namen, um unter Etikettenmaterial mit einem Klick zu ihr zurückzukehren.",
    ),
    (
        "It is now the active profile. Switch profiles any time from Active profile at the top of Print Center.",
        "Es ist jetzt das aktive Profil. Wechsle Profile jederzeit über Aktives Profil oben im Druckcenter.",
    ),
    ("Finish", "Fertig"),
    ("Set up another", "Weiteres einrichten"),
    ("Active profile:", "Aktives Profil:"),
    ("Stock profile updated", "Materialprofil aktualisiert"),
    ("None", "Keines"),
    ("Changed since it was loaded", "Seit dem Laden geändert"),
    ("Update profile", "Profil aktualisieren"),
    ("Active", "Aktiv"),
    (
        "Save the current printer, paper, resolution, and alignment into this profile",
        "Aktuellen Drucker, Papier, Auflösung und Ausrichtung in diesem Profil speichern",
    ),
    (
        "Changed since it was loaded. Update profile saves the changes.",
        "Seit dem Laden geändert. Profil aktualisieren speichert die Änderungen.",
    ),
    ("Saved and active:", "Gespeichert und aktiv:"),
    (
        "Save the current setup as a new profile",
        "Aktuelle Einrichtung als neues Profil speichern",
    ),
    ("Unsaved", "Nicht gespeichert"),
    ("rotated printing", "gedrehter Druck"),
    ("{count} objects", "{count} Objekte"),
    ("1 copy", "1 Kopie"),
    ("{count} copies", "{count} Kopien"),
    ("Printer media: {media}", "Druckermedium: {media}"),
    ("Not selected", "Nicht ausgewählt"),
    (
        "Custom — matches output",
        "Benutzerdefiniert — entspricht der Ausgabe",
    ),
    (
        "{count} imported labels queued",
        "{count} importierte Etiketten in der Warteschlange",
    ),
    (
        "Print queue · {count} labels",
        "Druckwarteschlange · {count} Etiketten",
    ),
    ("Label {n} of {total}", "Etikett {n} von {total}"),
    ("Queued labels", "Etiketten in der Warteschlange"),
    (
        "Print all {count} labels in order",
        "Alle {count} Etiketten der Reihe nach drucken",
    ),
    ("Recently opened", "Zuletzt geöffnet"),
    ("of {total}", "von {total}"),
    (
        "Advanced layout & resolution",
        "Erweitertes Layout und Auflösung",
    ),
    (
        "Demo workspace · All sample labels are fictional",
        "Demo-Arbeitsbereich · Alle Beispieletiketten sind fiktiv",
    ),
    ("Automatic", "Automatisch"),
    ("Manual", "Manuell"),
    ("Full page", "Ganze Seite"),
    ("Preview", "Vorschau"),
    ("01  EXTRACT", "01  EXTRAHIEREN"),
    ("02  PAPER & LAYOUT", "02  PAPIER & LAYOUT"),
    ("03  PRINT & EXPORT", "03  DRUCKEN & EXPORTIEREN"),
    (
        "Automatically detect the label region",
        "Etikettenbereich automatisch erkennen",
    ),
    (
        "Manually adjust the crop on the original document",
        "Zuschnitt im Originaldokument manuell anpassen",
    ),
    (
        "Use the entire page without cropping",
        "Ganze Seite ohne Zuschnitt verwenden",
    ),
    (
        "Paper boundary · Final output uses the full-resolution render",
        "Papiergrenze · Die endgültige Ausgabe nutzt das Rendering in voller Auflösung",
    ),
    (
        "Original document · Green boundary is the crop · Crop before rotating",
        "Originaldokument · Der grüne Rahmen ist der Zuschnitt · Vor dem Drehen zuschneiden",
    ),
    (
        "Likely thermal label printer",
        "Wahrscheinlich ein Thermoetikettendrucker",
    ),
    (
        "Likely label printer · check media",
        "Wahrscheinlich ein Etikettendrucker · Medium prüfen",
    ),
    (
        "Supports label-sized media · verify printer type",
        "Unterstützt Etikettenformate · Druckertyp prüfen",
    ),
    (
        "Printer type unknown · check its driver and paper",
        "Druckertyp unbekannt · Treiber und Papier prüfen",
    ),
    ("Margins & image enhancement", "Ränder und Bildverbesserung"),
    (
        "Print through the printer driver",
        "Über den Druckertreiber drucken",
    ),
    (
        "Recommended. The printer's driver handles the label size and printing.",
        "Empfohlen. Der Druckertreiber übernimmt Etikettengröße und Druck.",
    ),
    ("Print using raw TSPL", "Mit Roh-TSPL drucken"),
    (
        "Raw TSPL: verify printer compatibility and loaded label size.",
        "Roh-TSPL: Druckerkompatibilität und eingelegte Etikettengröße prüfen.",
    ),
    (
        "For TSPL printers such as many 4 × 6 shipping printers. Requires a raw CUPS queue. The printer keeps its own gap calibration.",
        "Für TSPL-Drucker wie viele 4 × 6-Versanddrucker. Erfordert eine rohe CUPS-Warteschlange. Der Drucker behält seine eigene Lückenkalibrierung.",
    ),
    (
        "For TSPL printers such as many 4 × 6 shipping printers. Requires a printer that accepts RAW jobs. The printer keeps its own gap calibration.",
        "Für TSPL-Drucker wie viele 4 × 6-Versanddrucker. Erfordert einen Drucker, der RAW-Aufträge annimmt. Der Drucker behält seine eigene Lückenkalibrierung.",
    ),
    (
        "Sample design · editable text, barcode, and QR code",
        "Beispielentwurf · bearbeitbarer Text, Barcode und QR-Code",
    ),
    // 0.20.0: status and error messages, printing terms, and sample labels
    (
        "Could not create the settings folder",
        "Der Einstellungsordner konnte nicht erstellt werden",
    ),
    (
        "Could not save the address book",
        "Das Adressbuch konnte nicht gespeichert werden",
    ),
    (
        "An address needs a name and some text",
        "Eine Adresse braucht einen Namen und Text",
    ),
    (
        "The name can have {MAX_NAME} characters and the address {MAX_ADDRESS}",
        "Der Name darf {MAX_NAME} Zeichen haben und die Adresse {MAX_ADDRESS}",
    ),
    (
        "The address book is full ({MAX_ENTRIES}). Remove an entry first",
        "Das Adressbuch ist voll ({MAX_ENTRIES}). Entfernen Sie zuerst einen Eintrag",
    ),
    (
        "No settings folder is available",
        "Kein Einstellungsordner verfügbar",
    ),
    (
        "has several pages, so it was not printed automatically. Review it in the queue.",
        "hat mehrere Seiten und wurde daher nicht automatisch gedruckt. Prüfen Sie es in der Warteschlange.",
    ),
    (
        "needs a review, so it was not printed automatically. Check the crop in the queue.",
        "muss geprüft werden und wurde daher nicht automatisch gedruckt. Prüfen Sie den Zuschnitt in der Warteschlange.",
    ),
    (
        "No application settings folder",
        "Kein Einstellungsordner der Anwendung",
    ),
    (
        "The desktop does not provide a status tray. Enable a StatusNotifier/AppIndicator extension.",
        "Der Desktop bietet keinen Infobereich. Aktivieren Sie eine StatusNotifier-/AppIndicator-Erweiterung.",
    ),
    (
        "ThermalPrint · automatic printing off",
        "ThermalPrint · automatisches Drucken aus",
    ),
    (
        "ThermalPrint · automatic printing paused",
        "ThermalPrint · automatisches Drucken pausiert",
    ),
    (
        "ThermalPrint · watching for labels",
        "ThermalPrint · wartet auf Etiketten",
    ),
    (
        "No desktop configuration folder",
        "Kein Konfigurationsordner des Desktops",
    ),
    (
        "Startup is disabled in Windows. Enable ThermalPrint in Settings → Apps → Startup.",
        "Der Autostart ist in Windows deaktiviert. Aktivieren Sie ThermalPrint unter Einstellungen → Apps → Autostart.",
    ),
    (
        "Cannot open startup settings: {code}",
        "Autostart-Einstellungen können nicht geöffnet werden: {code}",
    ),
    (
        "Cannot update startup settings: {result}",
        "Autostart-Einstellungen können nicht geändert werden: {result}",
    ),
    (
        "The file is larger than {value} MB",
        "Die Datei ist größer als {value} MB",
    ),
    (
        "Could not read the header row",
        "Die Kopfzeile konnte nicht gelesen werden",
    ),
    (
        "The first row must name the columns",
        "Die erste Zeile muss die Spalten benennen",
    ),
    (
        "More than {MAX_COLUMNS} columns",
        "Mehr als {MAX_COLUMNS} Spalten",
    ),
    (
        "Column {value} has no name",
        "Spalte {value} hat keinen Namen",
    ),
    (
        "Two columns are named \"{header}\"",
        "Zwei Spalten heißen „{header}“",
    ),
    (
        "Could not read a data row",
        "Eine Datenzeile konnte nicht gelesen werden",
    ),
    (
        "More than {MAX_ROWS} rows. Split the file into smaller batches",
        "Mehr als {MAX_ROWS} Zeilen. Teilen Sie die Datei in kleinere Stapel auf",
    ),
    (
        "The file has a header but no data rows",
        "Die Datei hat eine Kopfzeile, aber keine Datenzeilen",
    ),
    ("Row", "Zeile"),
    (
        "Invalid alignment-test geometry",
        "Ungültige Geometrie des Ausrichtungstests",
    ),
    (
        "The alignment test is too large at {dpi} DPI. Choose a lower resolution",
        "Der Ausrichtungstest ist bei {dpi} DPI zu groß. Wählen Sie eine niedrigere Auflösung",
    ),
    (
        "The printer's unprintable margins leave no room for an alignment pattern",
        "Die nicht bedruckbaren Ränder des Druckers lassen keinen Platz für ein Ausrichtungsmuster",
    ),
    (
        "The printer's unprintable margins leave no room for the alignment cross",
        "Die nicht bedruckbaren Ränder des Druckers lassen keinen Platz für das Ausrichtungskreuz",
    ),
    ("Invalid line spacing", "Ungültiger Zeilenabstand"),
    ("Invalid image contrast", "Ungültiger Bildkontrast"),
    (
        "Invalid barcode text size",
        "Ungültige Textgröße des Barcodes",
    ),
    ("Invalid font name", "Ungültiger Schriftname"),
    ("QR logo is too large", "Das QR-Logo ist zu groß"),
    ("Invalid QR logo size", "Ungültige Größe des QR-Logos"),
    ("Text", "Text"),
    ("Barcode", "Barcode"),
    ("Rectangle", "Rechteck"),
    ("Ellipse", "Ellipse"),
    ("Line", "Linie"),
    ("Horizontal divider", "Horizontale Trennlinie"),
    ("Vertical divider", "Vertikale Trennlinie"),
    ("Image", "Bild"),
    ("Untitled label", "Unbenanntes Etikett"),
    (
        "Unsupported .thermalprint version {version}",
        "Nicht unterstützte .thermalprint-Version {version}",
    ),
    (
        "Design exceeds document limits",
        "Das Design überschreitet die Dokumentgrenzen",
    ),
    ("Invalid label dimensions", "Ungültige Etikettenmaße"),
    ("Invalid grid size", "Ungültige Rastergröße"),
    ("Invalid bottom margin", "Ungültiger unterer Rand"),
    ("Invalid design object", "Ungültiges Designobjekt"),
    ("Invalid text object", "Ungültiges Textobjekt"),
    ("Barcode data is too long", "Die Barcode-Daten sind zu lang"),
    ("Invalid line width", "Ungültige Linienstärke"),
    (
        "Embedded image exceeds the 9 MB limit",
        "Das eingebettete Bild überschreitet das Limit von 9 MB",
    ),
    (
        "Design file exceeds 16 MB",
        "Die Designdatei ist größer als 16 MB",
    ),
    (
        "CUSTOM SHIPPING LABEL · NOT POSTAGE",
        "EIGENES VERSANDETIKETT · KEIN PORTO",
    ),
    (
        "FROM\nYour name\nStreet address\nCity, region ZIP",
        "VON\nIhr Name\nStraße und Hausnummer\nPLZ und Ort",
    ),
    (
        "SHIP TO\nRecipient name\nStreet address\nCity, region ZIP",
        "AN\nName des Empfängers\nStraße und Hausnummer\nPLZ und Ort",
    ),
    (
        "Add your own reference or QR code. This label is not carrier postage.",
        "Eigene Referenz oder QR-Code ergänzen. Dieses Etikett ist kein Porto.",
    ),
    (
        "Your name\nStreet address\nCity, region ZIP",
        "Ihr Name\nStraße und Hausnummer\nPLZ und Ort",
    ),
    ("PRODUCT NAME", "PRODUKTNAME"),
    ("INVENTORY ITEM", "LAGERARTIKEL"),
    ("ASSET NAME", "GERÄTENAME"),
    ("AISLE A · BIN 01", "GANG A · FACH 01"),
    ("$9.99", "9,99 €"),
    ("YOUR NAME", "IHR NAME"),
    ("CABLE A-01", "KABEL A-01"),
    ("PRODUCT", "PRODUKT"),
    ("FRAGILE\nHANDLE WITH CARE", "ZERBRECHLICH\nVORSICHT"),
    ("Barcode data is empty", "Die Barcode-Daten sind leer"),
    (
        "Code 128 currently accepts printable ASCII",
        "Code 128 unterstützt derzeit druckbare ASCII-Zeichen",
    ),
    (
        "UPC-A requires 11 or 12 digits",
        "UPC-A benötigt 11 oder 12 Ziffern",
    ),
    (
        "EAN-8 requires 7 digits, or 8 including the check digit",
        "EAN-8 benötigt 7 Ziffern oder 8 mit Prüfziffer",
    ),
    (
        "ITF requires an even number of digits",
        "ITF benötigt eine gerade Anzahl von Ziffern",
    ),
    (
        "Codabar must start and end with A, B, C, or D and use digits or - $ : / . + between",
        "Codabar muss mit A, B, C oder D beginnen und enden und dazwischen Ziffern oder - $ : / . + verwenden",
    ),
    (
        "Data Matrix is a 2D symbol",
        "Data Matrix ist ein 2D-Symbol",
    ),
    (
        "Data Matrix data cannot be encoded: {e}",
        "Data-Matrix-Daten können nicht codiert werden: {e}",
    ),
    (
        "Data Matrix is too small; enlarge the object or use shorter data",
        "Data Matrix ist zu klein; vergrößern Sie das Objekt oder verwenden Sie weniger Daten",
    ),
    (
        "Barcode is too narrow at {dpi} DPI. Widen it or use a shorter value.",
        "Der Barcode ist bei {dpi} DPI zu schmal. Verbreitern Sie ihn oder verwenden Sie einen kürzeren Wert.",
    ),
    (
        "The image is larger than 9 MB",
        "Das Bild ist größer als 9 MB",
    ),
    (
        "The image could not be read",
        "Das Bild konnte nicht gelesen werden",
    ),
    (
        "The logo is too detailed; use a simpler image",
        "Das Logo ist zu detailreich; verwenden Sie ein einfacheres Bild",
    ),
    (
        "QR data cannot be encoded",
        "QR-Daten können nicht codiert werden",
    ),
    (
        "QR code is too small; enlarge the object",
        "Der QR-Code ist zu klein; vergrößern Sie das Objekt",
    ),
    (
        "QR code is too small for a logo; enlarge the object or remove the logo",
        "Der QR-Code ist zu klein für ein Logo; vergrößern Sie das Objekt oder entfernen Sie das Logo",
    ),
    (
        "The QR logo could not be read",
        "Das QR-Logo konnte nicht gelesen werden",
    ),
    ("Image exceeds 9 MB", "Das Bild überschreitet 9 MB"),
    (
        "Object exceeds render limit",
        "Das Objekt überschreitet die Rendergrenze",
    ),
    (
        "Rotated object exceeds render limit",
        "Das gedrehte Objekt überschreitet die Rendergrenze",
    ),
    (
        "This design has no barcodes or QR codes.",
        "Dieses Design enthält keine Barcodes oder QR-Codes.",
    ),
    (
        "A code or other object extends beyond the label. Move it inside the paper.",
        "Ein Code oder anderes Objekt ragt über das Etikett hinaus. Verschieben Sie es auf das Papier.",
    ),
    (
        "{count} code(s) passed content, size, and clear-space checks at {dpi} DPI. Check a physical print with your scanner.",
        "{count} Code(s) haben Inhalt, Größe und Ruhezone bei {dpi} DPI bestanden. Prüfen Sie einen Ausdruck mit Ihrem Scanner.",
    ),
    (
        "{value} #{id} overlaps another object. Move the objects apart to preserve the code and its clear space.",
        "{value} #{id} überlappt ein anderes Objekt. Schieben Sie die Objekte auseinander, um Code und Ruhezone zu erhalten.",
    ),
    (
        "Choose 203, 300, or 600 DPI",
        "Wählen Sie 203, 300 oder 600 DPI",
    ),
    (
        "The label is too large at {dpi} DPI. Choose a lower resolution",
        "Das Etikett ist bei {dpi} DPI zu groß. Wählen Sie eine niedrigere Auflösung",
    ),
    (
        "{value} #{id} extends past paper edge",
        "{value} #{id} ragt über den Papierrand hinaus",
    ),
    (
        "Create a label or choose a template",
        "Etikett erstellen oder Vorlage wählen",
    ),
    (
        "Label matched to the stock profile: {width} × {length} mm",
        "Etikett an das Materialprofil angepasst: {width} × {length} mm",
    ),
    (
        "Locked objects cannot be deleted. Unlock them first.",
        "Gesperrte Objekte können nicht gelöscht werden. Entsperren Sie sie zuerst.",
    ),
    ("Saved {value}", "{value} gespeichert"),
    ("Save failed: {error}", "Speichern fehlgeschlagen: {error}"),
    ("ThermalPrint design", "ThermalPrint-Design"),
    ("Template replaced", "Vorlage ersetzt"),
    ("Saved as a template", "Als Vorlage gespeichert"),
    (
        "Could not save the template: {error}",
        "Die Vorlage konnte nicht gespeichert werden: {error}",
    ),
    (
        "Could not open the template: {error}",
        "Die Vorlage konnte nicht geöffnet werden: {error}",
    ),
    (
        "Design restored · save to keep it",
        "Design wiederhergestellt · zum Behalten speichern",
    ),
    (
        "Template opened · save to keep your label",
        "Vorlage geöffnet · speichern, um Ihr Etikett zu behalten",
    ),
    (
        "Past label opened as a copy · save to keep it",
        "Früheres Etikett als Kopie geöffnet · zum Behalten speichern",
    ),
    ("Design opened", "Design geöffnet"),
    (
        "Cannot open design: {error}",
        "Design kann nicht geöffnet werden: {error}",
    ),
    (
        "Operation failed unexpectedly",
        "Der Vorgang ist unerwartet fehlgeschlagen",
    ),
    ("Exporting design…", "Design wird exportiert…"),
    ("Exported {value}", "{value} exportiert"),
    (
        "Choose a printer in Print Center",
        "Wählen Sie im Druckcenter einen Drucker",
    ),
    (
        "Submitting design to CUPS…",
        "Design wird an CUPS gesendet…",
    ),
    (
        "Submitting design to Windows…",
        "Design wird an Windows gesendet…",
    ),
    ("Template removed", "Vorlage entfernt"),
    ("Preparing sheet…", "Bogen wird vorbereitet…"),
    (
        "Saved {count} sheet(s) as PDF",
        "{count} Bogen als PDF gespeichert",
    ),
    (
        "Stopped at sheet {value} of {count}: {e}",
        "Bei Bogen {value} von {count} angehalten: {e}",
    ),
    (
        "Submitted {count} sheet(s). Use Job status to check the queue.",
        "{count} Bogen gesendet. Prüfen Sie die Warteschlange mit Auftragsstatus.",
    ),
    ("Printing number range…", "Nummernbereich wird gedruckt…"),
    (
        "{file} · {count} rows · {count2} columns",
        "{file} · {count} Zeilen · {count2} Spalten",
    ),
    (
        "This design has no ${column} placeholders yet. Type them into a text, barcode, or QR object, for example ${Name}.",
        "Dieses Design hat noch keine ${column}-Platzhalter. Geben Sie sie in ein Text-, Barcode- oder QR-Objekt ein, zum Beispiel ${Name}.",
    ),
    (
        "The design uses ${{name}} but the file has no column with that name.",
        "Das Design verwendet ${{name}}, aber die Datei hat keine Spalte mit diesem Namen.",
    ),
    (
        "Columns not used: {value}",
        "Nicht verwendete Spalten: {value}",
    ),
    ("of {count}", "von {count}"),
    (
        "Print {count} labels{suffix}",
        "{count} Etiketten drucken{suffix}",
    ),
    (" × {copies} copies", " × {copies} Kopien"),
    ("Printing batch…", "Stapel wird gedruckt…"),
    ("batch of", "Stapel mit"),
    (
        "Nothing was printed. {value}",
        "Nichts wurde gedruckt. {value}",
    ),
    (
        "Stopped at {noun} {index} of {total}: {error}",
        "Angehalten bei {noun} {index} von {total}: {error}",
    ),
    (
        "Submitted {total} labels. Use Job status to check the queue.",
        "{total} Etiketten gesendet. Prüfen Sie die Warteschlange mit Auftragsstatus.",
    ),
    ("Design preview: {e}", "Designvorschau: {e}"),
    ("PDF document", "PDF-Dokument"),
    ("PNG image", "PNG-Bild"),
    ("SVG vector", "SVG-Vektorgrafik"),
    ("ZPL label", "ZPL-Etikett"),
    ("TSPL label", "TSPL-Etikett"),
    (
        "Requires a ZPL-compatible printer that accepts RAW jobs.",
        "Erfordert einen ZPL-kompatiblen Drucker, der RAW-Aufträge annimmt.",
    ),
    (
        "This label is the printer stock turned on its side. Keep designing it this way and rotate it 90° when it prints. Ctrl+Z undoes this change.",
        "Dieses Etikett ist das quer gedrehte Druckermaterial. Gestalten Sie es weiter so und drehen Sie es beim Drucken um 90°. Strg+Z macht die Änderung rückgängig.",
    ),
    (
        "Rotated printing: the label is rotated 90° when it prints",
        "Gedreht drucken: Das Etikett wird beim Drucken um 90° gedreht",
    ),
    (
        "Label matched to printer media: {width} × {height} mm",
        "Etikett an das Druckermedium angepasst: {width} × {height} mm",
    ),
    ("Address removed", "Adresse entfernt"),
    (
        "Saved {name} to the address book",
        "{name} im Adressbuch gespeichert",
    ),
    (
        "Could not save the address: {error}",
        "Die Adresse konnte nicht gespeichert werden: {error}",
    ),
    (
        "Could not read the logo: {error}",
        "Das Logo konnte nicht gelesen werden: {error}",
    ),
    ("Logo removed", "Logo entfernt"),
    (
        "Logo added to the QR code · the code now uses High error correction",
        "Logo zum QR-Code hinzugefügt · jetzt mit hoher Fehlerkorrektur",
    ),
    (
        "Could not use that logo: {error}",
        "Dieses Logo konnte nicht verwendet werden: {error}",
    ),
    (
        "Saved to your logos · find it under Symbols and logos",
        "In Ihren Logos gespeichert · unter Symbole und Logos",
    ),
    (
        "Could not save the logo: {error}",
        "Das Logo konnte nicht gespeichert werden: {error}",
    ),
    ("Your text", "Ihr Text"),
    (
        "Name\nStreet address\nCity, region ZIP",
        "Name\nStraße und Hausnummer\nPLZ und Ort",
    ),
    (
        "Image could not be read or exceeds 9 MB",
        "Das Bild konnte nicht gelesen werden oder ist größer als 9 MB",
    ),
    ("Select an object", "Objekt auswählen"),
    ("{count} objects selected", "{count} Objekte ausgewählt"),
    ("Auto", "Auto"),
    ("Font {name} added", "Schrift {name} hinzugefügt"),
    ("Original", "Original"),
    ("Black and white", "Schwarzweiß"),
    ("Dithered", "Gerastert"),
    (
        "Draw the picture as it is and let the printer convert it",
        "Zeichnet das Bild unverändert und überlässt die Umwandlung dem Drucker",
    ),
    (
        "Every pixel becomes black or white. Good for logos and line art",
        "Jedes Pixel wird schwarz oder weiß. Gut für Logos und Strichzeichnungen",
    ),
    (
        "Shading made of black dots. Good for photos",
        "Schattierung aus schwarzen Punkten. Gut für Fotos",
    ),
    (
        "Check digit {digit} is added when printed",
        "Prüfziffer {digit} wird beim Drucken ergänzt",
    ),
    ("The check digit is correct", "Die Prüfziffer ist richtig"),
    (
        "Wrong check digit: it should be {digit}",
        "Falsche Prüfziffer: Sie sollte {digit} sein",
    ),
    (
        "A compact barcode for letters, digits, and product references.",
        "Ein kompakter Barcode für Buchstaben, Ziffern und Produktreferenzen.",
    ),
    (
        "A barcode for uppercase letters, digits, and a limited set of symbols.",
        "Ein Barcode für Großbuchstaben, Ziffern und wenige Sonderzeichen.",
    ),
    (
        "A denser alternative to Code 39 for letters, digits, and symbols.",
        "Eine dichtere Alternative zu Code 39 für Buchstaben, Ziffern und Symbole.",
    ),
    (
        "A short retail barcode for small packages. Enter 7 digits, or 8 with the check digit.",
        "Ein kurzer Handelsbarcode für kleine Packungen. Geben Sie 7 Ziffern ein oder 8 mit Prüfziffer.",
    ),
    (
        "Digits only, in pairs. Common on shipping cartons.",
        "Nur Ziffern, paarweise. Üblich auf Versandkartons.",
    ),
    (
        "Digits and a few symbols, framed by A–D. Used in libraries and blood banks.",
        "Ziffern und einige Symbole, eingerahmt von A–D. Genutzt in Bibliotheken und Blutbanken.",
    ),
    (
        "A small square 2D symbol for tiny parts and labels. Keep the object roughly square.",
        "Ein kleines quadratisches 2D-Symbol für winzige Teile und Etiketten. Halten Sie das Objekt ungefähr quadratisch.",
    ),
    (
        "No clear content found. Full page preserved; choose a crop manually.",
        "Kein eindeutiger Inhalt gefunden. Die ganze Seite bleibt erhalten; schneiden Sie manuell zu.",
    ),
    (
        "Whitespace trimmed with a safety buffer. Check all edges and barcode quiet zones before printing.",
        "Leerraum mit Sicherheitsabstand abgeschnitten. Prüfen Sie vor dem Drucken alle Kanten und die Ruhezonen der Barcodes.",
    ),
    (
        "Likely shipping label selected; separate instructions are excluded from the processed preview and print. Check every edge and barcode quiet zone before confirming.",
        "Wahrscheinliches Versandetikett ausgewählt; separate Anleitungen sind in Vorschau und Druck ausgeschlossen. Prüfen Sie vor der Bestätigung alle Kanten und Ruhezonen.",
    ),
    (
        "Separate content groups found. Full page preserved. Select a candidate and confirm that all shipping information and barcode quiet zones remain.",
        "Getrennte Inhaltsbereiche gefunden. Die ganze Seite bleibt erhalten. Wählen Sie einen Bereich und bestätigen Sie, dass alle Versanddaten und Ruhezonen erhalten bleiben.",
    ),
    (
        "Document exceeds the 256 MB import limit",
        "Das Dokument überschreitet das Importlimit von 256 MB",
    ),
    (
        "Cannot render PDF. Encrypted or damaged PDFs may need to be re-exported",
        "PDF kann nicht dargestellt werden. Verschlüsselte oder beschädigte PDFs müssen eventuell neu exportiert werden",
    ),
    (
        "Cannot render PDF. Install libpdfium.so or Poppler utilities (pdfinfo and pdftoppm). Encrypted or damaged PDFs may need to be re-exported.",
        "PDF kann nicht dargestellt werden. Installieren Sie libpdfium.so oder die Poppler-Werkzeuge (pdfinfo und pdftoppm). Verschlüsselte oder beschädigte PDFs müssen eventuell neu exportiert werden.",
    ),
    (
        "Unsupported or damaged image",
        "Nicht unterstütztes oder beschädigtes Bild",
    ),
    (
        "Image exceeds the 45 megapixel limit",
        "Das Bild überschreitet das Limit von 45 Megapixeln",
    ),
    (
        "Missing application directory",
        "Anwendungsverzeichnis fehlt",
    ),
    (
        "Could not load PDFium",
        "PDFium konnte nicht geladen werden",
    ),
    (
        "Page is outside the document",
        "Die Seite liegt außerhalb des Dokuments",
    ),
    (
        "PDF page exceeds the 45 megapixel render limit",
        "Die PDF-Seite überschreitet das Renderlimit von 45 Megapixeln",
    ),
    ("PDF has no page count", "Das PDF hat keine Seitenanzahl"),
    ("Missing PDF page dimensions", "PDF-Seitenmaße fehlen"),
    (
        "PDF page exceeds the render limit",
        "Die PDF-Seite überschreitet das Renderlimit",
    ),
    (
        "PDF render failed: {value}",
        "PDF-Darstellung fehlgeschlagen: {value}",
    ),
    ("Label exceeds 50 MB", "Das Etikett ist größer als 50 MB"),
    (
        "Cannot read automatic print reservations",
        "Reservierungen für den automatischen Druck können nicht gelesen werden",
    ),
    ("No reservation folder", "Kein Reservierungsordner"),
    (
        "This label was already submitted or needs review after an interrupted print. Review it and use Print manually if another copy is wanted.",
        "Dieses Etikett wurde bereits gesendet oder muss nach einem unterbrochenen Druck geprüft werden. Prüfen Sie es und drucken Sie manuell, wenn Sie eine weitere Kopie möchten.",
    ),
    (
        "Automatic print history is full. Review and clear duplicate protection in Print Center.",
        "Der Verlauf des automatischen Drucks ist voll. Prüfen und löschen Sie den Duplikatschutz im Druckcenter.",
    ),
    (
        "Automatic print history is full",
        "Der Verlauf des automatischen Drucks ist voll",
    ),
    (
        "Resolve clipping before exporting",
        "Beheben Sie das Abschneiden vor dem Export",
    ),
    (
        "Choose a .pdf, .png, or .svg filename",
        "Wählen Sie einen Dateinamen mit .pdf, .png oder .svg",
    ),
    (
        "Choose a .ttf or .otf font file",
        "Wählen Sie eine .ttf- oder .otf-Schriftdatei",
    ),
    (
        "The font file could not be read",
        "Die Schriftdatei konnte nicht gelesen werden",
    ),
    (
        "The font file is larger than 20 MB",
        "Die Schriftdatei ist größer als 20 MB",
    ),
    (
        "This is not a usable font: {e}",
        "Diese Schrift ist nicht verwendbar: {e}",
    ),
    (
        "The font file name is not usable",
        "Der Name der Schriftdatei ist nicht verwendbar",
    ),
    (
        "Could not create the fonts folder",
        "Der Schriftenordner konnte nicht erstellt werden",
    ),
    (
        "You already have {MAX_FONTS} fonts. Remove one first",
        "Sie haben bereits {MAX_FONTS} Schriften. Entfernen Sie zuerst eine",
    ),
    (
        "Could not store the font",
        "Die Schrift konnte nicht gespeichert werden",
    ),
    (
        "({ai}) is not a supported GS1 identifier",
        "({ai}) ist keine unterstützte GS1-Kennung",
    ),
    (
        "({ai}) must be digits only",
        "({ai}) darf nur Ziffern enthalten",
    ),
    (
        "({ai}) needs {len} digits{value}",
        "({ai}) benötigt {len} Ziffern{value}",
    ),
    (
        ", or {value} without the check digit",
        ", oder {value} ohne Prüfziffer",
    ),
    (
        "({ai}) has a wrong check digit",
        "({ai}) hat eine falsche Prüfziffer",
    ),
    (
        "({ai}) must be a date as YYMMDD",
        "({ai}) muss ein Datum im Format JJMMTT sein",
    ),
    (
        "({ai}) needs 1 to {max} digits",
        "({ai}) benötigt 1 bis {max} Ziffern",
    ),
    (
        "({ai}) needs 1 to {max} characters",
        "({ai}) benötigt 1 bis {max} Zeichen",
    ),
    (
        "({ai}) accepts letters, digits, and symbols but no spaces or brackets",
        "({ai}) akzeptiert Buchstaben, Ziffern und Symbole, aber keine Leerzeichen oder Klammern",
    ),
    (
        "Enter GS1 data such as (01)09506000134352(10)LOT7",
        "Geben Sie GS1-Daten wie (01)09506000134352(10)LOT7 ein",
    ),
    (
        "GS1 data must look like (01)09506000134352(10)LOT7",
        "GS1-Daten müssen so aussehen: (01)09506000134352(10)LOT7",
    ),
    (
        "A bracket is not closed",
        "Eine Klammer ist nicht geschlossen",
    ),
    ("({ai}) appears twice", "({ai}) kommt zweimal vor"),
    (
        "In a GS1 Data Matrix, put the variable-length field (such as batch or serial) last",
        "Setzen Sie in einem GS1 Data Matrix das Feld variabler Länge (z. B. Charge oder Seriennummer) ans Ende",
    ),
    (
        "The extension digit is 0 to 9",
        "Die Erweiterungsziffer ist 0 bis 9",
    ),
    (
        "The company prefix is 6 to 12 digits",
        "Das Unternehmenspräfix hat 6 bis 12 Ziffern",
    ),
    (
        "The serial reference is digits only",
        "Die Serienreferenz besteht nur aus Ziffern",
    ),
    (
        "The serial reference can have at most {room} digits with this prefix",
        "Die Serienreferenz darf mit diesem Präfix höchstens {room} Ziffern haben",
    ),
    ("About {term}", "Über {term}"),
    ("A little printing clarity", "Klarheit rund ums Drucken"),
    (
        "Plain-language explanations, all in one place.",
        "Verständliche Erklärungen, alle an einem Ort.",
    ),
    (
        "Search terms or explanations…",
        "Begriffe oder Erklärungen suchen…",
    ),
    ("Show all printing terms", "Alle Druckbegriffe anzeigen"),
    ("No matching terms", "Keine passenden Begriffe"),
    (
        "Try a word such as printer, image, or barcode, or clear the search.",
        "Versuchen Sie ein Wort wie Drucker, Bild oder Barcode oder leeren Sie die Suche.",
    ),
    ("Open in your browser: {url}", "Im Browser öffnen: {url}"),
    ("Imported label", "Importiertes Etikett"),
    (
        "History path has no folder",
        "Der Verlaufspfad hat keinen Ordner",
    ),
    ("No history folder", "Kein Verlaufsordner"),
    (
        "Printer media dimensions are invalid",
        "Die Maße des Druckermediums sind ungültig",
    ),
    (
        "The output is too large at {dpi} DPI. Choose a lower resolution",
        "Die Ausgabe ist bei {dpi} DPI zu groß. Wählen Sie eine niedrigere Auflösung",
    ),
    (
        "Invalid paper or scaling settings",
        "Ungültige Papier- oder Skalierungseinstellungen",
    ),
    (
        "Margins leave no printable area",
        "Die Ränder lassen keinen Druckbereich übrig",
    ),
    (
        "{width_mm} mm too wide and {height_mm} mm too tall",
        "{width_mm} mm zu breit und {height_mm} mm zu hoch",
    ),
    ("{width_mm} mm too wide", "{width_mm} mm zu breit"),
    ("{height_mm} mm too tall", "{height_mm} mm zu hoch"),
    (
        "Content is reduced to {value}% of its source size. Small text and barcode modules may become unreadable.",
        "Der Inhalt wird auf {value}% der Originalgröße verkleinert. Kleiner Text und Barcodemodule können unlesbar werden.",
    ),
    (
        "Source pixels are enlarged. Increasing resolution cannot recover missing barcode detail.",
        "Die Quellpixel werden vergrößert. Eine höhere Auflösung stellt fehlende Barcodedetails nicht wieder her.",
    ),
    (
        "Image physical size is estimated at 300 DPI. Verify dimensions when using Actual size.",
        "Die physische Bildgröße wird mit 300 DPI geschätzt. Prüfen Sie die Maße bei Verwendung von Originalgröße.",
    ),
    (
        "Black-and-white thresholding is enabled. Inspect fine bars before printing.",
        "Schwarzweiß-Schwellenwert ist aktiv. Prüfen Sie vor dem Drucken die feinen Balken.",
    ),
    ("Open Windows printer", "Windows-Drucker öffnen"),
    ("Query Windows printer", "Windows-Drucker abfragen"),
    (
        "Read Windows printer information",
        "Windows-Druckerinformationen lesen",
    ),
    ("Enumerate Windows printers", "Windows-Drucker auflisten"),
    (
        "Printer driver did not return print settings",
        "Der Treiber hat keine Druckeinstellungen geliefert",
    ),
    (
        "Could not load printer settings",
        "Druckereinstellungen konnten nicht geladen werden",
    ),
    (
        "Select a size advertised by the Windows printer",
        "Wählen Sie ein vom Windows-Drucker angebotenes Format",
    ),
    (
        "Selected printer resolution is no longer supported",
        "Die gewählte Auflösung wird nicht mehr unterstützt",
    ),
    ("Invalid printer resolution", "Ungültige Druckerauflösung"),
    (
        "Printer driver rejected the print settings",
        "Der Treiber hat die Druckeinstellungen abgelehnt",
    ),
    (
        "Create Windows printer device context",
        "Windows-Druckergerätekontext erstellen",
    ),
    (
        "Printer driver did not report a usable resolution",
        "Der Treiber hat keine nutzbare Auflösung gemeldet",
    ),
    (
        "Selected media is {width_mm} × {height_mm} mm, but the Windows driver configured {actual_w} × {actual_h} mm. Check the selected label size and driver paper setting.",
        "Das gewählte Medium misst {width_mm} × {height_mm} mm, der Windows-Treiber hat jedoch {actual_w} × {actual_h} mm eingestellt. Prüfen Sie Etikettenformat und Papiereinstellung im Treiber.",
    ),
    (
        "Windows printer driver returned invalid printable-area metrics",
        "Der Windows-Treiber lieferte ungültige Werte zum Druckbereich",
    ),
    (
        "Printer driver changed the requested resolution",
        "Der Treiber hat die angeforderte Auflösung geändert",
    ),
    (
        "Printer selection has changed. Refresh printers and try again.",
        "Die Druckerauswahl hat sich geändert. Aktualisieren Sie die Drucker und versuchen Sie es erneut.",
    ),
    (
        "Copies must be between 1 and 999",
        "Die Kopienzahl muss zwischen 1 und 999 liegen",
    ),
    (
        "Printing blocked: content would be clipped",
        "Druck blockiert: Inhalt würde abgeschnitten",
    ),
    (
        "Printing blocked: content extends {value} mm beyond printable width and {value2} mm beyond printable height (left {value3}, right {value4}, top {value5}, bottom {value6}). Reduce scale, move content inward, or choose media with a larger printable area.",
        "Druck blockiert: Der Inhalt überschreitet die druckbare Breite um {value} mm und die druckbare Höhe um {value2} mm (links {value3}, rechts {value4}, oben {value5}, unten {value6}). Verkleinern Sie die Skalierung, verschieben Sie den Inhalt nach innen oder wählen Sie ein Medium mit größerem Druckbereich.",
    ),
    ("Start Windows print job", "Windows-Druckauftrag starten"),
    ("Start label page", "Etikettenseite beginnen"),
    (
        "Send label raster to printer driver",
        "Etikettenraster an den Druckertreiber senden",
    ),
    ("Finish label page", "Etikettenseite abschließen"),
    ("Submit Windows print job", "Windows-Druckauftrag senden"),
    (
        "Job {id} submitted to the Windows print queue",
        "Auftrag {id} an die Windows-Druckwarteschlange gesendet",
    ),
    ("Offline", "Offline"),
    ("Paused", "Angehalten"),
    ("Out of paper", "Kein Papier"),
    ("Paper jam", "Papierstau"),
    ("Printer error", "Druckerfehler"),
    ("Available", "Verfügbar"),
    (
        "{printer}: {state}\nPending jobs: {cJobs}",
        "{printer}: {state}\nAusstehende Aufträge: {cJobs}",
    ),
    (
        "Start raw {name} print job",
        "Roh-{name}-Druckauftrag starten",
    ),
    ("Start raw {name} label", "Roh-{name}-Etikett beginnen"),
    ("Write raw {name} label", "Roh-{name}-Etikett schreiben"),
    (
        "Printer accepted only {written} of {len} {name} bytes",
        "Der Drucker hat nur {written} von {len} {name}-Bytes angenommen",
    ),
    ("Finish raw {name} label", "Roh-{name}-Etikett abschließen"),
    ("Submit raw {name} job", "Roh-{name}-Auftrag senden"),
    (
        "{copies} {name} copies submitted in job {id}",
        "{copies} {name}-Kopien in Auftrag {id} gesendet",
    ),
    (
        "Output is {width} × {height} mm; printer media is {w} × {h} mm. Choose matching media or change the output dimensions.",
        "Die Ausgabe misst {width} × {height} mm, das Druckermedium {w} × {h} mm. Wählen Sie ein passendes Medium oder ändern Sie die Ausgabemaße.",
    ),
    ("Select media", "Medium wählen"),
    (
        "Custom — match output dimensions",
        "Benutzerdefiniert — wie Ausgabemaße",
    ),
    (
        "{code} — driver-defined size",
        "{code} — vom Treiber festgelegte Größe",
    ),
    (
        "The selected printer does not support custom media",
        "Der gewählte Drucker unterstützt keine eigenen Formate",
    ),
    (
        "Custom media dimensions are invalid",
        "Die Maße des eigenen Formats sind ungültig",
    ),
    (
        "The printer did not report dimensions for the selected media",
        "Der Drucker hat keine Maße für das gewählte Medium gemeldet",
    ),
    (
        "{program} failed. Check that CUPS is running and its client utilities are installed.",
        "{program} ist fehlgeschlagen. Prüfen Sie, ob CUPS läuft und die Client-Werkzeuge installiert sind.",
    ),
    (
        "Printing is not connected. In a terminal run: sudo snap connect thermalprint:cups cups:cups (install the cups Snap first if needed)",
        "Drucken ist nicht verbunden. Führen Sie in einem Terminal aus: sudo snap connect thermalprint:cups cups:cups (bei Bedarf zuerst den cups-Snap installieren)",
    ),
    (
        "This printer queue is paused or offline in CUPS",
        "Diese Druckerwarteschlange ist in CUPS angehalten oder offline",
    ),
    (
        "This printer did not answer. It may be off or disconnected",
        "Dieser Drucker hat nicht geantwortet. Er ist möglicherweise aus oder getrennt",
    ),
    (
        "Select an advertised printer media size. If the driver exposes no media, configure a label queue in CUPS first.",
        "Wählen Sie ein vom Drucker angebotenes Format. Bietet der Treiber keines an, richten Sie zuerst eine Etikettenwarteschlange in CUPS ein.",
    ),
    (
        "CUPS did not accept the job",
        "CUPS hat den Auftrag nicht angenommen",
    ),
    (
        "CUPS rejected the job: {value}",
        "CUPS hat den Auftrag abgelehnt: {value}",
    ),
    ("Job submitted to CUPS", "Auftrag an CUPS gesendet"),
    (
        "No pending jobs. This does not confirm physical delivery.",
        "Keine ausstehenden Aufträge. Das bestätigt nicht den tatsächlichen Ausdruck.",
    ),
    (
        "Printer selection changed",
        "Die Druckerauswahl hat sich geändert",
    ),
    (
        "CUPS rejected raw {name}: {value}",
        "CUPS hat Roh-{name} abgelehnt: {value}",
    ),
    (
        "{copies} {name} copies submitted. Last job: {last}",
        "{copies} {name}-Kopien gesendet. Letzter Auftrag: {last}",
    ),
    (
        "Could not start {program}",
        "{program} konnte nicht gestartet werden",
    ),
    (
        "{program} did not answer within {value} seconds",
        "{program} hat innerhalb von {value} Sekunden nicht geantwortet",
    ),
    (
        "Enter a phone number with digits only, such as +1 555 0100",
        "Geben Sie eine Telefonnummer nur mit Ziffern ein, z. B. +1 555 0100",
    ),
    (
        "Enter a web address without spaces",
        "Geben Sie eine Webadresse ohne Leerzeichen ein",
    ),
    (
        "Only http and https addresses are supported",
        "Nur http- und https-Adressen werden unterstützt",
    ),
    ("Enter the network name", "Geben Sie den Netzwerknamen ein"),
    (
        "Enter the password, or choose an open network",
        "Geben Sie das Passwort ein oder wählen Sie ein offenes Netzwerk",
    ),
    (
        "Enter a name for the contact card",
        "Geben Sie einen Namen für die Kontaktkarte ein",
    ),
    (
        "The email address does not look right",
        "Die E-Mail-Adresse sieht nicht richtig aus",
    ),
    (
        "Enter a valid email address",
        "Geben Sie eine gültige E-Mail-Adresse ein",
    ),
    (
        "Could not create the recovery folder",
        "Der Wiederherstellungsordner konnte nicht erstellt werden",
    ),
    (
        "Could not store the recovery copy",
        "Die Wiederherstellungskopie konnte nicht gespeichert werden",
    ),
    (
        "The sheet settings are not valid numbers",
        "Die Bogeneinstellungen sind keine gültigen Zahlen",
    ),
    (
        "The paper size is not valid",
        "Das Papierformat ist ungültig",
    ),
    (
        "Use 1 to 50 columns and rows",
        "Verwenden Sie 1 bis 50 Spalten und Zeilen",
    ),
    (
        "{columns}×{rows} labels of {label_w} × {label_h} mm do not fit on a {pw} × {ph} mm page with these margins",
        "{columns}×{rows} Etiketten mit {label_w} × {label_h} mm passen mit diesen Rändern nicht auf eine Seite mit {pw} × {ph} mm",
    ),
    (
        "There are no labels to place",
        "Es gibt keine Etiketten zum Platzieren",
    ),
    (
        "Every label on a sheet must have the same size",
        "Alle Etiketten eines Bogens müssen gleich groß sein",
    ),
    (
        "The sheet is too large at {dpi} DPI. Choose a lower resolution",
        "Der Bogen ist bei {dpi} DPI zu groß. Wählen Sie eine niedrigere Auflösung",
    ),
    (
        "Could not create the logos folder",
        "Der Logo-Ordner konnte nicht erstellt werden",
    ),
    (
        "You already have {MAX_LOGOS} saved logos. Remove one first",
        "Sie haben bereits {MAX_LOGOS} gespeicherte Logos. Entfernen Sie zuerst eines",
    ),
    (
        "That file is not one of your logos",
        "Diese Datei ist keines Ihrer Logos",
    ),
    (
        "Could not remove the logo",
        "Das Logo konnte nicht entfernt werden",
    ),
    (
        "Resolve clipping before TSPL output",
        "Beheben Sie das Abschneiden vor der TSPL-Ausgabe",
    ),
    (
        "Design and prepare thermal labels for Windows 11.",
        "Thermoetiketten für Windows 11 gestalten und vorbereiten.",
    ),
    (
        "Copy ThermalPrint version information",
        "ThermalPrint-Versionsinformationen kopieren",
    ),
    (
        "{title}. {subtitle}. Opens in your browser",
        "{title}. {subtitle}. Wird im Browser geöffnet",
    ),
    (
        "Label with an object near the edge",
        "Etikett mit Objekt nahe am Rand",
    ),
    ("TOO CLOSE TO THE EDGE", "ZU NAH AM RAND"),
    ("Label with a safe margin", "Etikett mit Sicherheitsrand"),
    ("NEAR THE EDGE", "NAH AM RAND"),
    ("Photo label", "Fotoetikett"),
    ("Scan to track", "Zur Verfolgung scannen"),
    ("Demo thermal printer", "Demo-Thermodrucker"),
    ("Office inkjet", "Büro-Tintendrucker"),
    ("Square 4 × 4", "Quadratisch 4 × 4"),
    ("Legal paper", "Legal-Papier"),
    (
        "Demo thermal printer · example queue",
        "Demo-Thermodrucker · Beispielwarteschlange",
    ),
    ("Northline · shipping label", "Northline · Versandetikett"),
    (
        "SMALL BATCH GOODS / ORDER TP-1048",
        "KLEINSERIEN / BESTELLUNG TP-1048",
    ),
    (
        "FROM\nNorthline Studio\n42 Demo Lane\nExample City, CA 00000",
        "VON\nNorthline Studio\nMusterweg 42\n00000 Beispielstadt",
    ),
    ("SHIP TO", "EMPFÄNGER"),
    (
        "Alex Morgan\n123 Example Street\nSample City, CA 00000",
        "Alex Becker\nBeispielstraße 123\n00000 Musterstadt",
    ),
    ("DEMO LABEL / NOT POSTAGE", "MUSTERETIKETT / KEIN PORTO"),
    ("Fragile carton", "Zerbrechlicher Karton"),
    (
        "Handle with care · this side up · order TP-1048",
        "Vorsicht · diese Seite oben · Bestellung TP-1048",
    ),
    ("Customer label", "Kundenetikett"),
    ("Ship to: ${Name}", "An: ${Name}"),
    ("Shelf tag", "Regaletikett"),
    ("Close window", "Fenster schließen"),
    ("Restore window", "Fenster wiederherstellen"),
    ("Maximize window", "Fenster maximieren"),
    ("Minimize window", "Fenster minimieren"),
    (
        "Background printing needs a tray icon: {error}",
        "Für den Hintergrunddruck ist ein Symbol im Infobereich nötig: {error}",
    ),
    (
        "The desktop status tray is not ready.",
        "Der Infobereich des Desktops ist nicht bereit.",
    ),
    (
        "Cannot create a tray icon. Enable your desktop's tray support and try again: {error}",
        "Symbol im Infobereich kann nicht erstellt werden. Aktivieren Sie die Unterstützung des Desktops und versuchen Sie es erneut: {error}",
    ),
    (
        "Cannot disable startup: {error}",
        "Autostart kann nicht deaktiviert werden: {error}",
    ),
    (
        "Cannot update startup: {error}",
        "Autostart kann nicht geändert werden: {error}",
    ),
    ("Duplicate protection cleared", "Duplikatschutz gelöscht"),
    ("Driver code: {m}", "Treibercode: {m}"),
    (
        "{printer} · {copies} copies · {width_mm} × {height_mm} mm · {dpi} DPI · {media}",
        "{printer} · {copies} Kopien · {width_mm} × {height_mm} mm · {dpi} DPI · {media}",
    ),
    (
        "The recorded printer is unavailable. Open the label and choose a printer.",
        "Der gespeicherte Drucker ist nicht verfügbar. Öffnen Sie das Etikett und wählen Sie einen Drucker.",
    ),
    ("Reprinting label…", "Etikett wird erneut gedruckt…"),
    (
        "Open this saved design for review before sending raw {value} again.",
        "Öffnen und prüfen Sie dieses gespeicherte Design, bevor Sie Roh-{value} erneut senden.",
    ),
    (
        "Saved design is unavailable",
        "Das gespeicherte Design ist nicht verfügbar",
    ),
    (
        "The saved design changed. Open it for review before printing.",
        "Das gespeicherte Design wurde geändert. Öffnen und prüfen Sie es vor dem Drucken.",
    ),
    (
        "Source label is unavailable",
        "Das Quelletikett ist nicht verfügbar",
    ),
    (
        "The source label changed. Open it for review before printing.",
        "Das Quelletikett wurde geändert. Öffnen und prüfen Sie es vor dem Drucken.",
    ),
    (
        "Ready · Your documents stay on this computer",
        "Bereit · Ihre Dokumente bleiben auf diesem Computer",
    ),
    (
        "Processing failed unexpectedly. Try another document.",
        "Die Verarbeitung ist unerwartet fehlgeschlagen. Versuchen Sie ein anderes Dokument.",
    ),
    (
        "Could not read the printer list",
        "Die Druckerliste konnte nicht gelesen werden",
    ),
    (
        "Rendering document at 300 DPI…",
        "Dokument wird mit 300 DPI dargestellt…",
    ),
    ("Choose shipping labels…", "Versandetiketten wählen…"),
    ("Labels", "Etiketten"),
    (
        "Watch folder is off · {error}",
        "Überwachter Ordner ist aus · {error}",
    ),
    (
        "The watch folder is readable again",
        "Der überwachte Ordner ist wieder lesbar",
    ),
    (
        "{while_closed} label(s) saved while ThermalPrint was closed were added from the watch folder and will print automatically. Press Cancel or Pause auto-print to stop them.",
        "{while_closed} bei geschlossenem ThermalPrint gespeicherte Etikett(en) wurden aus dem überwachten Ordner hinzugefügt und werden automatisch gedruckt. Mit Abbrechen oder Auto-Druck pausieren stoppen Sie sie.",
    ),
    (
        "{while_closed} label(s) saved while ThermalPrint was closed were added from the watch folder.",
        "{while_closed} bei geschlossenem ThermalPrint gespeicherte Etikett(en) wurden aus dem überwachten Ordner hinzugefügt.",
    ),
    (
        "{count} new label(s) from the watch folder are waiting in Import & Convert",
        "{count} neue Etikett(en) aus dem überwachten Ordner warten unter Importieren & Konvertieren",
    ),
    (
        "Cannot read the watch folder, still trying · {error}",
        "Überwachter Ordner nicht lesbar, neuer Versuch läuft · {error}",
    ),
    ("Select printer media", "Druckermedium wählen"),
    (
        "Review every queued label before printing all",
        "Prüfen Sie jedes Etikett in der Warteschlange, bevor Sie alle drucken",
    ),
    (
        "Submitting labels to CUPS in order…",
        "Etiketten werden der Reihe nach an CUPS gesendet…",
    ),
    (
        "Submitting labels to Windows in order…",
        "Etiketten werden der Reihe nach an Windows gesendet…",
    ),
    (
        "All labels submitted to CUPS in order",
        "Alle Etiketten wurden der Reihe nach an CUPS gesendet",
    ),
    (
        "All labels submitted to Windows in order",
        "Alle Etiketten wurden der Reihe nach an Windows gesendet",
    ),
    (
        "{count} label(s) failed and stayed in the queue · first, label {value}: {e}",
        "{count} Etikett(en) fehlgeschlagen und noch in der Warteschlange · zuerst Etikett {value}: {e}",
    ),
    (
        "Stopped at label {value}: {e}",
        "Bei Etikett {value} angehalten: {e}",
    ),
    ("Preparing label…", "Etikett wird vorbereitet…"),
    (
        "Printer switched to {name} for labels from the watch folder",
        "Drucker für Etiketten aus dem überwachten Ordner auf {name} umgestellt",
    ),
    (
        "Label {value} of {count} ready for review",
        "Etikett {value} von {count} bereit zur Prüfung",
    ),
    (
        "Printed automatically · {name} · {detail}",
        "Automatisch gedruckt · {name} · {detail}",
    ),
    (
        "Printed automatically: {name}",
        "Automatisch gedruckt: {name}",
    ),
    (
        "Adjust layout to resolve clipping",
        "Layout anpassen, damit nichts abgeschnitten wird",
    ),
    (
        "Label ready · Inspect barcode detail before printing",
        "Etikett bereit · Barcodedetails vor dem Drucken prüfen",
    ),
    (
        "Could not list printers: {e}",
        "Drucker konnten nicht aufgelistet werden: {e}",
    ),
    (
        "No printers found. Add a label printer in your system settings; export is available.",
        "Keine Drucker gefunden. Fügen Sie in den Systemeinstellungen einen Etikettendrucker hinzu; Export ist möglich.",
    ),
    ("CUPS printers refreshed", "CUPS-Drucker aktualisiert"),
    ("Windows printers refreshed", "Windows-Drucker aktualisiert"),
    (
        "{detail} · {submitted}/{total} submitted",
        "{detail} · {submitted}/{total} gesendet",
    ),
    ("Ready", "Bereit"),
    (
        "Could not save preferences: {e}",
        "Einstellungen konnten nicht gespeichert werden: {e}",
    ),
    ("Select a CUPS printer", "CUPS-Drucker wählen"),
    ("Select a Windows printer", "Windows-Drucker wählen"),
    ("Submitting to CUPS…", "Wird an CUPS gesendet…"),
    ("Submitting to Windows…", "Wird an Windows gesendet…"),
    (
        "Submitted · {submitted}. Use Job status to check the queue.",
        "Gesendet · {submitted}. Prüfen Sie die Warteschlange mit Auftragsstatus.",
    ),
    (
        "Cannot update print history: {error}",
        "Druckverlauf kann nicht aktualisiert werden: {error}",
    ),
    (
        "Printed, but could not move a label to Processed · {e}",
        "Gedruckt, aber ein Etikett konnte nicht nach Processed verschoben werden · {e}",
    ),
    (
        "{count} label(s) moved to {value}",
        "{count} Etikett(en) nach {value} verschoben",
    ),
    ("no printer is selected", "kein Drucker ausgewählt"),
    (
        "the selected printer is not available",
        "der ausgewählte Drucker ist nicht verfügbar",
    ),
    (
        "no printer media is selected",
        "kein Druckermedium ausgewählt",
    ),
    (
        "Automatic printing is paused, so {name} was not printed.",
        "Automatisches Drucken ist pausiert, daher wurde {name} nicht gedruckt.",
    ),
    (
        "{name} was not printed automatically · {reason}",
        "{name} wurde nicht automatisch gedruckt · {reason}",
    ),
    (
        "Cannot check duplicate labels: {e}",
        "Doppelte Etiketten können nicht geprüft werden: {e}",
    ),
    (
        "{name} matches a label already submitted or awaiting review. Use Print manually for another copy.",
        "{name} entspricht einem bereits gesendeten oder zu prüfenden Etikett. Drucken Sie manuell für eine weitere Kopie.",
    ),
    (
        "Automatic printing is limited to {per_minute} labels per minute; the rest are waiting.",
        "Der automatische Druck ist auf {per_minute} Etiketten pro Minute begrenzt; die übrigen warten.",
    ),
    (
        "Printing {name} automatically…",
        "{name} wird automatisch gedruckt…",
    ),
    (
        "The label changed during its countdown. Review it before printing.",
        "Das Etikett wurde während des Countdowns geändert. Prüfen Sie es vor dem Drucken.",
    ),
    (
        "Automatic printing paused · {reason}",
        "Automatisches Drucken pausiert · {reason}",
    ),
    (
        "Automatic printing is paused · {reason}",
        "Automatisches Drucken ist pausiert · {reason}",
    ),
    (
        "Automatic printing is paused. {waiting} waiting label(s) stay in the queue.",
        "Automatisches Drucken ist pausiert. {waiting} wartende(s) Etikett(en) bleiben in der Warteschlange.",
    ),
    (
        "Automatic printing is paused.",
        "Automatisches Drucken ist pausiert.",
    ),
    (
        "Automatic printing resumed.",
        "Automatisches Drucken fortgesetzt.",
    ),
    (
        "Nothing to undo: the files were already moved or replaced",
        "Nichts rückgängig zu machen: Die Dateien wurden bereits verschoben oder ersetzt",
    ),
    (
        "{count} label(s) moved back to the watch folder and added to the queue",
        "{count} Etikett(en) zurück in den überwachten Ordner verschoben und in die Warteschlange aufgenommen",
    ),
    (
        "Submitting alignment test…",
        "Ausrichtungstest wird gesendet…",
    ),
    (
        "Alignment test submitted · {value}",
        "Ausrichtungstest gesendet · {value}",
    ),
    ("Exporting label…", "Etikett wird exportiert…"),
    (
        "{count} label(s) were still in the queue when you last closed the app.",
        "{count} Etikett(en) waren beim letzten Schließen der App noch in der Warteschlange.",
    ),
    (
        "That label is no longer available. Add the file again with Add labels…",
        "Dieses Etikett ist nicht mehr verfügbar. Fügen Sie die Datei erneut hinzu mit Etiketten hinzufügen…",
    ),
    (
        "Open a past label to review it. Nothing prints until you press Print.",
        "Öffnen Sie ein früheres Etikett zur Prüfung. Nichts wird gedruckt, bis Sie Drucken wählen.",
    ),
    ("Driver default", "Treiberstandard"),
    (
        "Check Windows print queue status",
        "Status der Windows-Warteschlange prüfen",
    ),
    ("Checking CUPS queue…", "CUPS-Warteschlange wird geprüft…"),
    (
        "Checking Windows print queue…",
        "Windows-Warteschlange wird geprüft…",
    ),
    (
        "Windows accepted the job. Check the printed label and scan its barcode.",
        "Windows hat den Auftrag angenommen. Prüfen Sie das gedruckte Etikett und scannen Sie den Barcode.",
    ),
    (
        "Label {value} of {count}: {name}",
        "Etikett {value} von {count}: {name}",
    ),
    ("Review", "Prüfen"),
    ("Region {value}", "Bereich {value}"),
    (
        "Queue all {count} detected regions",
        "Alle {count} erkannten Bereiche einreihen",
    ),
    (
        "Review each detected region before printing all",
        "Prüfen Sie jeden erkannten Bereich, bevor Sie alle drucken",
    ),
    (
        "Refresh available Windows printers",
        "Verfügbare Windows-Drucker aktualisieren",
    ),
    (
        "{value}: {copies} × {width_mm} × {height_mm} mm · {printer} · {dpi} dpi",
        "{value}: {copies} × {width_mm} × {height_mm} mm · {printer} · {dpi} dpi",
    ),
    (
        "Check jobs submitted to the selected Windows printer",
        "An den gewählten Windows-Drucker gesendete Aufträge prüfen",
    ),
    (
        "Automatic print cancelled. The label stays in the queue.",
        "Automatischer Druck abgebrochen. Das Etikett bleibt in der Warteschlange.",
    ),
    (
        "Could not create the templates folder",
        "Der Vorlagenordner konnte nicht erstellt werden",
    ),
    (
        "You already have {MAX_TEMPLATES} templates. Remove one first",
        "Sie haben bereits {MAX_TEMPLATES} Vorlagen. Entfernen Sie zuerst eine",
    ),
    (
        "That file is not one of your templates",
        "Diese Datei ist keine Ihrer Vorlagen",
    ),
    (
        "Could not remove the template",
        "Die Vorlage konnte nicht entfernt werden",
    ),
    ("Cannot read {value}", "{value} kann nicht gelesen werden"),
    (
        "Cannot create {value}",
        "{value} kann nicht erstellt werden",
    ),
    (
        "Cannot move {value} to {value2}",
        "{value} kann nicht nach {value2} verschoben werden",
    ),
    (
        "Cannot move {value} back to {value2}",
        "{value} kann nicht zurück nach {value2} verschoben werden",
    ),
    (
        "The Snap can read your home folder only. For folders on other drives, run: sudo snap connect thermalprint:removable-media",
        "Der Snap kann nur Ihren persönlichen Ordner lesen. Für Ordner auf anderen Laufwerken führen Sie aus: sudo snap connect thermalprint:removable-media",
    ),
    (
        "The Snap cannot read hidden folders. Choose a folder such as Downloads.",
        "Der Snap kann keine versteckten Ordner lesen. Wählen Sie einen Ordner wie Downloads.",
    ),
    ("{value} is not a folder", "{value} ist kein Ordner"),
    (
        "Resolve clipping before ZPL output",
        "Beheben Sie das Abschneiden vor der ZPL-Ausgabe",
    ),
    ("Start with an empty canvas", "Mit leerer Fläche beginnen"),
    (
        "Custom shipment address layout",
        "Eigenes Versandadresslayout",
    ),
    ("Compact sender details", "Kompakte Absenderangaben"),
    ("Product name and Code 128", "Produktname und Code 128"),
    ("Item and stock code", "Artikel und Lagercode"),
    ("Scannable URL or text", "Scanbare URL oder Text"),
    ("Asset name and code", "Gerätename und Code"),
    ("Large location text", "Großer Standorttext"),
    ("Product and price", "Produkt und Preis"),
    ("Large centered name", "Großer zentrierter Name"),
    ("Handling warning", "Handhabungshinweis"),
    (
        "Windows manages printers, drivers, and queued jobs. After submitting a job, check the physical output.",
        "Windows verwaltet Drucker, Treiber und Druckaufträge. Prüfen Sie nach dem Senden den tatsächlichen Ausdruck.",
    ),
    (
        "Common UNIX Printing System: the printing service on Linux and macOS. It manages printers, drivers, and queued jobs. Accepted by CUPS means the job was submitted, not that paper has printed.",
        "Common UNIX Printing System: der Druckdienst von Linux und macOS. Er verwaltet Drucker, Treiber und Warteschlangen. Von CUPS angenommen heißt, dass der Auftrag gesendet wurde, nicht dass gedruckt wurde.",
    ),
    (
        "Dots per inch: the resolution used to render or print a label. Match your printer’s supported resolution for sharp text and barcodes.",
        "Punkte pro Zoll: die Auflösung, mit der ein Etikett berechnet oder gedruckt wird. Passen Sie sie an Ihren Drucker an, damit Text und Barcodes scharf sind.",
    ),
    (
        "Portable Document Format: a document format that preserves page size and layout, useful for sharing and printing labels.",
        "Portable Document Format: ein Dokumentformat, das Seitengröße und Layout bewahrt, praktisch zum Weitergeben und Drucken von Etiketten.",
    ),
    (
        "Portable Network Graphics: a lossless image format that preserves sharp text and barcode edges.",
        "Portable Network Graphics: ein verlustfreies Bildformat, das Text- und Barcodekanten scharf hält.",
    ),
    (
        "Scalable Vector Graphics: an image format that keeps shapes and text sharp when resized.",
        "Scalable Vector Graphics: ein Bildformat, bei dem Formen und Text auch beim Skalieren scharf bleiben.",
    ),
    (
        "Zebra Programming Language: printer commands for compatible label printers. Raw ZPL bypasses normal driver processing and requires a compatible printer and queue.",
        "Zebra Programming Language: Druckerbefehle für kompatible Etikettendrucker. Roh-ZPL umgeht die normale Treiberverarbeitung und braucht einen passenden Drucker samt Warteschlange.",
    ),
    (
        "Quick Response code: a square barcode that can store a web address or text and be scanned with a phone or compatible scanner.",
        "Quick-Response-Code: ein quadratischer Code, der eine Webadresse oder Text speichert und mit Smartphone oder Scanner gelesen wird.",
    ),
    (
        "European Article Number: a retail product barcode standard. EAN-13 uses 13 digits, including a check digit.",
        "European Article Number: ein Barcodestandard für Handelsware. EAN-13 hat 13 Ziffern einschließlich Prüfziffer.",
    ),
    (
        "Universal Product Code: a retail product barcode standard. UPC-A uses 12 digits, including a check digit.",
        "Universal Product Code: ein Barcodestandard für Handelsware. UPC-A hat 12 Ziffern einschließlich Prüfziffer.",
    ),
    (
        "Stock keeping unit: your own identifier for a product or inventory item.",
        "Stock Keeping Unit: Ihre eigene Kennung für ein Produkt oder einen Lagerartikel.",
    ),
    (
        "A compressed photo format. Compression can blur barcode edges; prefer PDF or PNG when available.",
        "Ein komprimiertes Fotoformat. Die Kompression kann Barcodekanten verwischen; nutzen Sie möglichst PDF oder PNG.",
    ),
    (
        "Tagged Image File Format: an image format often used for scanned documents.",
        "Tagged Image File Format: ein Bildformat, das oft für gescannte Dokumente genutzt wird.",
    ),
    (
        "Bitmap: a raster image format that stores an image as pixels.",
        "Bitmap: ein Rasterbildformat, das ein Bild als Pixel speichert.",
    ),
    (
        "An image format that supports compressed pictures. Lossy compression can soften fine barcode detail.",
        "Ein Bildformat mit Kompression. Verlustbehaftete Kompression kann feine Barcodedetails weichzeichnen.",
    ),
    ("Windows print queue", "Windows-Druckwarteschlange"),
    ("Printers & quality", "Drucker und Qualität"),
    ("Documents & images", "Dokumente und Bilder"),
    ("Barcodes & inventory", "Barcodes und Lager"),
    ("Add Rectangle", "Rechteck hinzufügen"),
    ("Add Ellipse", "Ellipse hinzufügen"),
    ("Add Line", "Linie hinzufügen"),
    (
        "Add Horizontal divider",
        "Horizontale Trennlinie hinzufügen",
    ),
    ("Add Vertical divider", "Vertikale Trennlinie hinzufügen"),
    ("Add text", "Text hinzufügen"),
    ("Add address", "Adresse hinzufügen"),
    ("Add Code 128", "Code 128 hinzufügen"),
    ("Add QR code", "QR-Code hinzufügen"),
    ("Add image / logo...", "Bild oder Logo hinzufügen..."),
    ("Choose a label template", "Etikettenvorlage wählen"),
    ("numbers", "Nummern"),
    ("row", "Zeile"),
    ("label", "Etikett"),
    (
        "Content is {exceeds} for the printable area. Printing is blocked. Use Fit, rotate, reduce scale, or choose larger paper.",
        "Der Inhalt passt nicht in den Druckbereich: {exceeds}. Drucken ist blockiert. Nutzen Sie Einpassen, drehen, verkleinern Sie oder wählen Sie größeres Papier.",
    ),
    ("Printed with ThermalPrint", "Gedruckt mit ThermalPrint"),
    ("Round label (die cut)", "Rundes Etikett (Stanzform)"),
    (
        "Round stickers such as 2 in circle thermal labels: the label is the largest circle inside the canvas, the canvas becomes square, and everything outside the circle prints white.",
        "Runde Aufkleber wie 2-Zoll-Rundetiketten für Thermodrucker: Das Etikett ist der größte Kreis innerhalb der Arbeitsfläche, die Arbeitsfläche wird quadratisch, und alles außerhalb des Kreises wird weiß gedruckt.",
    ),
    (
        "Round label: the circle is the printed area",
        "Rundes Etikett: Der Kreis ist die Druckfläche",
    ),
    (
        "These objects reach outside the round label and will print white:",
        "Diese Objekte reichen über das runde Etikett hinaus und werden weiß gedruckt:",
    ),
    ("Diameter", "Durchmesser"),
    (
        "Label diameter in millimeters",
        "Etikettendurchmesser in Millimetern",
    ),
    ("Common sizes", "Gängige Größen"),
    ("Round 2 in", "Rund 2 Zoll"),
    (
        "Round product sticker with a QR code",
        "Rundes Produktetikett mit QR-Code",
    ),
    ("Curve text along an arc", "Text im Bogen krümmen"),
    (
        "Set the letters on a circle, as on the rim of a round label",
        "Setzt die Buchstaben auf einen Kreis, wie am Rand eines runden Etiketts",
    ),
    ("Radius", "Radius"),
    ("Radius in millimeters", "Radius in Millimetern"),
    ("From", "Von"),
    ("Start angle in degrees", "Startwinkel in Grad"),
    ("To", "Bis"),
    ("End angle in degrees", "Endwinkel in Grad"),
    (
        "Angles run clockwise from the top. The text is centered between From and To and shrinks if it does not fit.",
        "Winkel laufen im Uhrzeigersinn von oben. Der Text wird zwischen Von und Bis zentriert und verkleinert, wenn er nicht passt.",
    ),
    ("Invalid curve radius", "Ungültiger Kurvenradius"),
    ("Invalid curve angle", "Ungültiger Kurvenwinkel"),
    (
        "The curve needs an arc of at least 1 degree",
        "Die Kurve braucht einen Bogen von mindestens 1 Grad",
    ),
    (
        "The curve radius is too small to print at this resolution",
        "Der Kurvenradius ist zu klein, um in dieser Auflösung zu drucken",
    ),
    ("Round rim text", "Text am Rand"),
    (
        "Round sticker with lettering along the rim",
        "Rundes Etikett mit Schrift am Rand",
    ),
    (
        "Alignment, wrapping, shrink to fit, and italic do not apply to curved text.",
        "Ausrichtung, Umbruch, Verkleinern und Kursiv gelten für gebogenen Text nicht.",
    ),
    (
        "Copies of this label to print",
        "Kopien dieses Etiketts zum Drucken",
    ),
    (
        "How many copies of this label to print. Labels printed automatically always print one copy.",
        "Wie viele Kopien dieses Etiketts gedruckt werden. Automatisch gedruckte Etiketten drucken immer eine Kopie.",
    ),
    ("Labels & design", "Etiketten & Gestaltung"),
    ("Curved text", "Gebogener Text"),
    (
        "Text set on a circle: a radius and start and end angles place the letters along an arc, as around the rim of a round label.",
        "Text auf einem Kreis: Radius sowie Start- und Endwinkel legen die Buchstaben auf einen Bogen, wie am Rand eines runden Etiketts.",
    ),
    (
        "Batch print from a spreadsheet",
        "Stapeldruck aus einer Tabelle",
    ),
    (
        "Batch print from a spreadsheet…",
        "Stapeldruck aus einer Tabelle…",
    ),
    ("Choose spreadsheet…", "Tabelle wählen…"),
    ("Spreadsheets", "Tabellen"),
    ("Sheet", "Blatt"),
    (
        "Open an Excel or LibreOffice workbook, or a CSV file. The first row names the columns. Column names are not case-sensitive; ${serial} counts up from the design's serial number.",
        "Öffnen Sie eine Excel- oder LibreOffice-Arbeitsmappe oder eine CSV-Datei. Die erste Zeile benennt die Spalten. Groß- und Kleinschreibung der Spaltennamen spielt keine Rolle; ${serial} zählt ab der Seriennummer des Designs hoch.",
    ),
    (
        "The workbook has no worksheets",
        "Die Arbeitsmappe hat keine Tabellenblätter",
    ),
    (
        "This is not an Excel or LibreOffice workbook, or it is damaged or protected with a password",
        "Dies ist keine Excel- oder LibreOffice-Arbeitsmappe, oder sie ist beschädigt oder mit einem Passwort geschützt",
    ),
    (
        "Could not read the sheet {sheet}: {error}",
        "Das Blatt {sheet} konnte nicht gelesen werden: {error}",
    ),
    (
        "Continue numbering after each print",
        "Nummerierung nach jedem Druck fortsetzen",
    ),
    (
        "After printing, ${serial} moves past the last number printed, so the next print starts where this one ended. A saved design is updated by itself when it has no other changes.",
        "Nach dem Druck rückt ${serial} hinter die zuletzt gedruckte Nummer, sodass der nächste Druck dort beginnt, wo dieser endete. Ein gespeichertes Design wird automatisch aktualisiert, wenn es keine anderen Änderungen hat.",
    ),
    (
        "Afterwards the design continues at {value}.",
        "Danach geht das Design bei {value} weiter.",
    ),
    (
        "Next serial number: {value}",
        "Nächste Seriennummer: {value}",
    ),
    ("Gap between columns", "Abstand zwischen Spalten"),
    (
        "Gap between columns in millimeters",
        "Abstand zwischen Spalten in Millimetern",
    ),
    ("Gap between rows", "Abstand zwischen Zeilen"),
    (
        "Gap between rows in millimeters",
        "Abstand zwischen Zeilen in Millimetern",
    ),
    ("Find by product number…", "Nach Produktnummer suchen…"),
    (
        "For example 30252, DK-1201, or 5160",
        "Zum Beispiel 30252, DK-1201 oder 5160",
    ),
    ("Search label stock", "Etikettenmaterial suchen"),
    (
        "No stock matches. Type the size into Width and Height instead.",
        "Kein Etikettenmaterial passt. Geben Sie die Größe stattdessen bei Breite und Höhe ein.",
    ),
    (
        "Set the label size from the product number on the box of DYMO, Brother, Avery, and common thermal labels",
        "Etikettengröße anhand der Produktnummer auf der Verpackung von DYMO-, Brother-, Avery- und gängigen Thermoetiketten festlegen",
    ),
    (
        "Label size set for {stock}: {size}",
        "Etikettengröße für {stock} eingestellt: {size}",
    ),
    (
        "{stock}: {count} labels on a sheet. Use Print on a sheet to print them.",
        "{stock}: {count} Etiketten pro Bogen. Drucken Sie sie mit „Auf einem Bogen drucken“.",
    ),
    ("Large address", "Große Adresse"),
    ("Shipping", "Versand"),
    ("Multi-purpose", "Mehrzweck"),
    ("File folder", "Aktenordner"),
    ("Name badge", "Namensschild"),
    ("Square", "Quadratisch"),
    ("Round", "Rund"),
    ("Continuous roll", "Endlosrolle"),
    ("Barcode and product", "Barcode und Produkt"),
    ("Full sheet", "Ganzer Bogen"),
    (
        "The ZPL file is larger than 16 MB",
        "Die ZPL-Datei ist größer als 16 MB",
    ),
    (
        "The ZPL file has no labels",
        "Die ZPL-Datei enthält keine Etiketten",
    ),
    (
        "The ZPL file uses the graphic {name}, which it never stores",
        "Die ZPL-Datei verwendet die Grafik {name}, die sie nirgends speichert",
    ),
    (
        "This ZPL label uses a barcode type ThermalPrint cannot draw yet (^{name}). Print it from the carrier's PDF instead.",
        "Dieses ZPL-Etikett verwendet einen Barcodetyp, den ThermalPrint noch nicht zeichnen kann (^{name}). Drucken Sie es stattdessen aus dem PDF des Versanddienstleisters.",
    ),
    (
        "This ZPL file uses stored formats (^DF and ^XF), which ThermalPrint cannot open. Save the label from the carrier as a finished label instead.",
        "Diese ZPL-Datei verwendet gespeicherte Formate (^DF und ^XF), die ThermalPrint nicht öffnen kann. Speichern Sie das Etikett beim Versanddienstleister stattdessen als fertiges Etikett.",
    ),
    (
        "A barcode in the ZPL file cannot be drawn: {error}",
        "Ein Barcode in der ZPL-Datei kann nicht gezeichnet werden: {error}",
    ),
    (
        "A graphic in the ZPL file has no size",
        "Eine Grafik in der ZPL-Datei hat keine Größe",
    ),
    (
        "A graphic in the ZPL file is damaged",
        "Eine Grafik in der ZPL-Datei ist beschädigt",
    ),
    (
        "A MaxiCode in the ZPL file is missing its postal code, country, or service class",
        "Einem MaxiCode in der ZPL-Datei fehlen Postleitzahl, Land oder Serviceklasse",
    ),
    (
        "MaxiCode cannot encode the character {value}",
        "MaxiCode kann das Zeichen {value} nicht codieren",
    ),
    (
        "MaxiCode country and service class have three digits",
        "Land und Serviceklasse im MaxiCode haben drei Ziffern",
    ),
    (
        "MaxiCode modes 2 and 3 need a postal code, country, and service class",
        "Die MaxiCode-Modi 2 und 3 brauchen Postleitzahl, Land und Serviceklasse",
    ),
    (
        "The MaxiCode message is too long for one symbol",
        "Die MaxiCode-Nachricht ist für ein Symbol zu lang",
    ),
    (
        "The MaxiCode postal code has a character it cannot carry",
        "Die MaxiCode-Postleitzahl enthält ein Zeichen, das sie nicht tragen kann",
    ),
    ("Arrange", "Anordnen"),
    ("Content", "Inhalt"),
    ("Flip", "Spiegeln"),
    ("More below", "Weiter unten"),
    ("No printer", "Kein Drucker"),
    ("Open…", "Öffnen…"),
    ("Position and size", "Position und Größe"),
    ("Print all options", "Optionen für Alle drucken"),
    ("Print this label", "Dieses Etikett drucken"),
    ("Tools", "Werkzeuge"),
    ("Horizontally", "Horizontal"),
    ("Vertically", "Vertikal"),
    ("Hide this note", "Diesen Hinweis ausblenden"),
    (
        "A message can carry up to 10 files.",
        "Eine Nachricht kann bis zu 10 Dateien enthalten.",
    ),
    ("AI assistant", "KI-Assistent"),
    (
        "AI changes reverted. Ctrl+Z brings them back.",
        "KI-Änderungen zurückgenommen. Strg+Z stellt sie wieder her.",
    ),
    ("AI settings", "KI-Einstellungen"),
    ("API key", "API-Schlüssel"),
    (
        "Add a QR code for https://example.com in the bottom right corner",
        "Füge unten rechts einen QR-Code für https://example.com hinzu",
    ),
    ("Add another AI", "Weitere KI hinzufügen"),
    ("Advanced", "Erweitert"),
    (
        "An AI app on this computer",
        "Eine KI-App auf diesem Computer",
    ),
    (
        "Attach files: pictures, PDFs, text, CSV, spreadsheets or ZPL. You can also drop files on the window.",
        "Dateien anhängen: Bilder, PDFs, Text, CSV, Tabellen oder ZPL. Du kannst Dateien auch ins Fenster ziehen.",
    ),
    (
        "Center everything and make the title bold",
        "Zentriere alles und setze den Titel fett",
    ),
    ("Changing the label…", "Etikett wird geändert…"),
    ("Choose what you use", "Wähle, was du verwendest"),
    ("Choose your AI app", "Wähle deine KI-App"),
    (
        "Claude Code, Codex, Antigravity CLI or GitHub Copilot, already signed in",
        "Claude Code, Codex, Antigravity CLI oder GitHub Copilot, bereits angemeldet",
    ),
    ("Close the AI assistant", "KI-Assistent schließen"),
    ("Command", "Befehl"),
    ("Connect your own AI", "Verbinde deine eigene KI"),
    ("Connect {name}", "{name} verbinden"),
    ("Connect", "Verbinden"),
    (
        "Connected to {name}. The AI assistant is ready.",
        "Mit {name} verbunden. Der KI-Assistent ist bereit.",
    ),
    (
        "Connected, but there are no models yet. Download a model in your AI program, then press Connect again.",
        "Verbunden, aber es gibt noch keine Modelle. Lade in deinem KI-Programm ein Modell herunter und klicke erneut auf Verbinden.",
    ),
    (
        "Connected, but your account doesn't offer the model \"{model}\". Open Advanced and choose a model from the list.",
        "Verbunden, aber dein Konto bietet das Modell \"{model}\" nicht an. Öffne Erweitert und wähle ein Modell aus der Liste.",
    ),
    ("Connecting…", "Verbindung wird hergestellt…"),
    ("Copy this reply", "Diese Antwort kopieren"),
    ("Copy", "Kopieren"),
    ("Cut", "Ausschneiden"),
    ("Paste", "Einfügen"),
    (
        "Describe a label in your own words and your AI makes it here. Use the AI service you already pay for: Claude, OpenAI, Gemini, Grok, a local model, or an AI command line tool. Set one up and test its connection to turn on the chat.",
        "Beschreibe ein Etikett mit deinen eigenen Worten, und deine KI erstellt es hier. Nutze den KI-Dienst, für den du schon bezahlst: Claude, OpenAI, Gemini, Grok, ein lokales Modell oder ein KI-Befehlszeilenwerkzeug. Richte einen ein und teste die Verbindung, um den Chat einzuschalten.",
    ),
    (
        "Describe a label or a change… (Enter sends, Shift+Enter adds a line)",
        "Beschreibe ein Etikett oder eine Änderung… (Eingabe sendet, Umschalt+Eingabe fügt eine Zeile ein)",
    ),
    ("Don't print", "Nicht drucken"),
    (
        "Done. The changes are on the label.",
        "Fertig. Die Änderungen sind auf dem Etikett.",
    ),
    ("Done.", "Fertig."),
    ("Files for the AI", "Dateien für die KI"),
    (
        "Found {tool}. The AI assistant is ready.",
        "{tool} gefunden. Der KI-Assistent ist bereit.",
    ),
    ("From Anthropic", "Von Anthropic"),
    ("From Google", "Von Google"),
    ("From xAI", "Von xAI"),
    (
        "GPT models, including Codex models",
        "GPT-Modelle, auch Codex-Modelle",
    ),
    ("Get your key", "Hol dir deinen Schlüssel"),
    (
        "Local AI or another service",
        "Lokale KI oder anderer Dienst",
    ),
    (
        "Local AI runs on this computer for free; start Ollama or LM Studio and download a model that supports tools first. For other services, enter their address under Advanced.",
        "Lokale KI läuft kostenlos auf diesem Computer; starte zuerst Ollama oder LM Studio und lade ein Modell herunter, das Werkzeuge unterstützt. Für andere Dienste gib ihre Adresse unter Erweitert ein.",
    ),
    ("Looking things up…", "Informationen werden gesucht…"),
    (
        "Make a 2 × 1 inch label with the product name and a Code 128 barcode for SKU-1042",
        "Erstelle ein Etikett mit 2 × 1 Zoll mit dem Produktnamen und einem Code-128-Barcode für SKU-1042",
    ),
    (
        "Make sure it is installed and signed in",
        "Stelle sicher, dass sie installiert und angemeldet ist",
    ),
    ("Message to the AI", "Nachricht an die KI"),
    ("Model", "Modell"),
    ("New chat", "Neuer Chat"),
    (
        "Ollama, LM Studio, OpenRouter and others",
        "Ollama, LM Studio, OpenRouter und andere",
    ),
    (
        "Open a terminal, start the app once and sign in with your account. ThermalPrint then uses it with your subscription, with no API key.",
        "Öffne ein Terminal, starte die App einmal und melde dich mit deinem Konto an. Danach nutzt ThermalPrint sie mit deinem Abo, ohne API-Schlüssel.",
    ),
    (
        "Open the {name} key page",
        "Schlüsselseite von {name} öffnen",
    ),
    ("Paste your key first.", "Füge zuerst deinen Schlüssel ein."),
    ("Paste your key here", "Schlüssel hier einfügen"),
    ("Paste your key", "Füge deinen Schlüssel ein"),
    (
        "Paste your key, if the service needs one",
        "Füge deinen Schlüssel ein, falls der Dienst einen braucht",
    ),
    (
        "Pick the AI you want to use. An AI on this computer can be free; the others use your own account. You can add more later.",
        "Wähle die KI, die du verwenden möchtest. Eine KI auf diesem Computer kann kostenlos sein; die anderen nutzen dein eigenes Konto. Weitere kannst du später hinzufügen.",
    ),
    ("Reading the label…", "Etikett wird gelesen…"),
    ("Remove key", "Schlüssel entfernen"),
    ("Remove this AI", "Diese KI entfernen"),
    ("Remove this file", "Diese Datei entfernen"),
    (
        "Requests go to {provider} under your own account and costs.",
        "Anfragen gehen an {provider}, über dein eigenes Konto und auf deine Kosten.",
    ),
    (
        "Return the label to how it was before the AI's first change in this chat. Your own edits since then are undone too; Ctrl+Z brings everything back.",
        "Setzt das Etikett auf den Stand vor der ersten KI-Änderung in diesem Chat zurück. Deine eigenen Änderungen seitdem werden ebenfalls rückgängig gemacht; Strg+Z stellt alles wieder her.",
    ),
    ("Revert all AI changes", "Alle KI-Änderungen zurücknehmen"),
    ("Saved key {key}", "Gespeicherter Schlüssel {key}"),
    ("Send", "Senden"),
    (
        "Sent {copies} copies to the printer",
        "{copies} Kopien an den Drucker gesendet",
    ),
    ("Set up an AI service…", "KI-Dienst einrichten…"),
    (
        "Sign in, create a key, and copy it.",
        "Melde dich an, erstelle einen Schlüssel und kopiere ihn.",
    ),
    (
        "Stop the AI. Changes already made stay on the label.",
        "KI anhalten. Bereits vorgenommene Änderungen bleiben auf dem Etikett.",
    ),
    ("Stop", "Anhalten"),
    ("Stopped.", "Angehalten."),
    (
        "The AI wants to print {copies} copies on {printer}.",
        "Die KI möchte {copies} Kopien auf {printer} drucken.",
    ),
    (
        "The chat turns on once an AI service passes Test connection",
        "Der Chat wird aktiv, sobald ein KI-Dienst den Verbindungstest besteht",
    ),
    (
        "ThermalPrint couldn't reach {address}. Make sure the AI program is running, then try again.",
        "ThermalPrint konnte {address} nicht erreichen. Stelle sicher, dass das KI-Programm läuft, und versuche es erneut.",
    ),
    (
        "ThermalPrint couldn't reach {name}. Check your internet connection and try again.",
        "ThermalPrint konnte {name} nicht erreichen. Prüfe deine Internetverbindung und versuche es erneut.",
    ),
    (
        "ThermalPrint couldn't start {name}. Install it, open it once in a terminal to sign in, then press Connect again.",
        "ThermalPrint konnte {name} nicht starten. Installiere es, öffne es einmal in einem Terminal, um dich anzumelden, und klicke dann erneut auf Verbinden.",
    ),
    (
        "ThermalPrint couldn't find {name}. Install it, or give its full path in AI settings, then try again.",
        "ThermalPrint konnte {name} nicht finden. Installiere es oder gib in den KI-Einstellungen den vollständigen Pfad an und versuche es dann erneut.",
    ),
    (
        "You're not signed in to {name}. Press Sign in, finish signing in in the window that opens, then press Connect again.",
        "Du bist bei {name} nicht angemeldet. Klicke auf Anmelden, schließe die Anmeldung im sich öffnenden Fenster ab und klicke dann erneut auf Verbinden.",
    ),
    (
        "ThermalPrint sends the request on standard input. {mcp_config} is a file that connects ThermalPrint's MCP server, {thermalprint} is the ThermalPrint command and {label} is the label file.",
        "ThermalPrint sendet die Anfrage über die Standardeingabe. {mcp_config} ist eine Datei, die den MCP-Server von ThermalPrint verbindet, {thermalprint} ist der ThermalPrint-Befehl und {label} die Etikettendatei.",
    ),
    ("Thinking…", "Denkt nach…"),
    (
        "This computer has no password store ThermalPrint can use, so the key is kept only until ThermalPrint closes.",
        "Dieser Computer hat keinen Passwortspeicher, den ThermalPrint nutzen kann, daher wird der Schlüssel nur bis zum Schließen von ThermalPrint behalten.",
    ),
    (
        "This key isn't allowed to use {name} yet. Check the key's permissions or billing on the {name} website.",
        "Dieser Schlüssel darf {name} noch nicht nutzen. Prüfe die Berechtigungen des Schlüssels oder die Abrechnung auf der Website von {name}.",
    ),
    (
        "This key isn't valid. Copy it again from the {name} website and paste it here.",
        "Dieser Schlüssel ist ungültig. Kopiere ihn erneut von der Website von {name} und füge ihn hier ein.",
    ),
    (
        "This model can't read one of the attached files. Remove the attachment, or choose a model that reads pictures and PDFs. ({name}: {message})",
        "Dieses Modell kann eine der angehängten Dateien nicht lesen. Entferne den Anhang oder wähle ein Modell, das Bilder und PDFs liest. ({name}: {message})",
    ),
    ("Try asking:", "Probiere zum Beispiel:"),
    ("Updated the label", "Etikett aktualisiert"),
    (
        "Use this AI in the assistant",
        "Diese KI im Assistenten verwenden",
    ),
    (
        "Waiting for you to confirm printing…",
        "Warte auf deine Bestätigung zum Drucken…",
    ),
    ("Which AI do you use?", "Welche KI verwendest du?"),
    ("Writing…", "Schreibt…"),
    ("Your AI services", "Deine KI-Dienste"),
    (
        "Your requests and the label go straight from this computer to the AI you choose, under your own account, and that service bills you for what you use. Nothing goes to ThermalPrint. Keys are kept in your system's password store.",
        "Deine Anfragen und das Etikett gehen direkt von diesem Computer an die gewählte KI, über dein eigenes Konto, und dieser Dienst berechnet dir, was du nutzt. Nichts geht an ThermalPrint. Schlüssel werden im Passwortspeicher deines Systems aufbewahrt.",
    ),
    (
        "Your {name} account is out of credit or busy right now. Check your plan on the {name} website, or wait a minute and try again.",
        "Dein {name}-Konto hat kein Guthaben mehr oder ist gerade ausgelastet. Prüfe deinen Tarif auf der Website von {name} oder warte eine Minute und versuche es erneut.",
    ),
    ("command line", "Befehlszeile"),
    ("used by the assistant", "vom Assistenten verwendet"),
    ("{name} answered: {message}", "{name} antwortete: {message}"),
    (
        "{name} doesn't offer the model \"{model}\". Choose another model under Advanced.",
        "{name} bietet das Modell \"{model}\" nicht an. Wähle unter Erweitert ein anderes Modell.",
    ),
    (
        "{name} is having trouble right now. Try again in a few minutes.",
        "{name} hat gerade Probleme. Versuche es in ein paar Minuten erneut.",
    ),
    ("✓ Connected and ready.", "✓ Verbunden und bereit."),
    (
        "✓ The assistant uses this AI.",
        "✓ Der Assistent verwendet diese KI.",
    ),
    ("Claude (Anthropic)", "Claude (Anthropic)"),
    (
        "OpenAI (GPT, Codex models)",
        "OpenAI (GPT- und Codex-Modelle)",
    ),
    ("Gemini (Google)", "Gemini (Google)"),
    ("Grok (xAI)", "Grok (xAI)"),
    ("OpenAI-compatible or local", "OpenAI-kompatibel oder lokal"),
    ("AI command line tool", "KI-Befehlszeilenwerkzeug"),
    (
        "Enter the command that runs the AI tool.",
        "Gib den Befehl ein, der das KI-Werkzeug startet.",
    ),
    ("Choose a model.", "Wähle ein Modell."),
    ("Add your API key.", "Füge deinen API-Schlüssel hinzu."),
    ("Picture", "Bild"),
    ("PDF", "PDF"),
    ("Ask AI", "KI fragen"),
    (
        "Open the AI assistant: describe a label in your own words and your own AI makes it",
        "KI-Assistent öffnen: Beschreibe ein Etikett mit deinen Worten, und deine eigene KI erstellt es",
    ),
    (
        "The microphone did not respond.",
        "Das Mikrofon hat nicht reagiert.",
    ),
    (
        "The recording is too short. Speak a little longer before pressing Done.",
        "Die Aufnahme ist zu kurz. Sprich etwas länger, bevor du auf Fertig klickst.",
    ),
    (
        "No sound was recorded. Check that ThermalPrint may use the microphone in System Settings → Privacy & Security → Microphone, and that the right microphone is chosen in System Settings → Sound.",
        "Es wurde kein Ton aufgenommen. Prüfe, ob ThermalPrint das Mikrofon unter Systemeinstellungen → Datenschutz & Sicherheit → Mikrofon verwenden darf und ob unter Systemeinstellungen → Ton das richtige Mikrofon ausgewählt ist.",
    ),
    (
        "No sound was recorded. Check that ThermalPrint may use the microphone in Settings → Privacy & security → Microphone, and that the right microphone is chosen in Settings → System → Sound.",
        "Es wurde kein Ton aufgenommen. Prüfe, ob ThermalPrint das Mikrofon unter Einstellungen → Datenschutz und Sicherheit → Mikrofon verwenden darf und ob unter Einstellungen → System → Sound das richtige Mikrofon ausgewählt ist.",
    ),
    (
        "No sound was recorded. Check that the microphone is on and chosen as the input in your system's sound settings.",
        "Es wurde kein Ton aufgenommen. Prüfe, ob das Mikrofon eingeschaltet und in den Toneinstellungen deines Systems als Eingang ausgewählt ist.",
    ),
    (
        "No words were recognized. Try again a little closer to the microphone.",
        "Es wurden keine Wörter erkannt. Versuche es etwas näher am Mikrofon noch einmal.",
    ),
    (
        "No microphone was found. Connect one, or choose it as the input in your system's sound settings.",
        "Es wurde kein Mikrofon gefunden. Schließe eines an oder wähle es in den Toneinstellungen deines Systems als Eingang aus.",
    ),
    (
        "The microphone could not be opened.",
        "Das Mikrofon konnte nicht geöffnet werden.",
    ),
    (
        "The sound system could not be reached. Voice typing needs PipeWire or PulseAudio, which most Linux desktops use. In the Snap, also run: sudo snap connect thermalprint:audio-record",
        "Das Soundsystem ist nicht erreichbar. Spracheingabe braucht PipeWire oder PulseAudio, die die meisten Linux-Desktops verwenden. Im Snap führe außerdem aus: sudo snap connect thermalprint:audio-record",
    ),
    ("■ Done {time}", "■ Fertig {time}"),
    (
        "Stop recording and write down what you said. Escape throws the recording away.",
        "Aufnahme beenden und das Gesagte aufschreiben. Escape verwirft die Aufnahme.",
    ),
    (
        "Writing down what you said…",
        "Das Gesagte wird aufgeschrieben…",
    ),
    (
        "Dictate your message instead of typing it. What you say is sent to {name} to turn it into text, and you can check it before sending.",
        "Diktiere deine Nachricht, statt sie zu tippen. Was du sagst, geht an {name}, um es in Text umzuwandeln, und du kannst es vor dem Senden prüfen.",
    ),
    ("Speech model", "Sprachmodell"),
    (
        "For voice typing: the model that turns speech into text. Leave it empty for OpenAI's default; for other services, enter one they offer to turn voice typing on.",
        "Für die Spracheingabe: das Modell, das Sprache in Text umwandelt. Leer lassen für den Standard von OpenAI; bei anderen Diensten eines eintragen, das sie anbieten, um die Spracheingabe einzuschalten.",
    ),
    (
        "Changed the label settings",
        "Etiketteinstellungen geändert",
    ),
    (
        "Started a new label: {name} ({size})",
        "Neues Etikett: {name} ({size})",
    ),
    ("Added {names}", "Hinzugefügt: {names}"),
    ("Changed {names}", "Geändert: {names}"),
    ("Removed {names}", "Entfernt: {names}"),
    ("Moved {names}", "Verschoben: {names}"),
    ("Aligned {names}", "Ausgerichtet: {names}"),
    ("Spaced out {names}", "Gleichmäßig verteilt: {names}"),
    ("FRAGILE · HANDLE WITH CARE", "ZERBRECHLICH · VORSICHT"),
    (
        "Make the order number bold, and turn the bottom line into a FRAGILE warning in a box.",
        "Setze die Bestellnummer fett und mach aus der unteren Zeile einen ZERBRECHLICH-Hinweis in einem Kasten.",
    ),
    (
        "Done. The order line is bold, and the bottom line now reads FRAGILE · HANDLE WITH CARE in 11 pt bold, inside a box across the label. The barcode and the address didn't move. Want me to print one?",
        "Erledigt. Die Bestellzeile ist fett, und unten steht jetzt ZERBRECHLICH · VORSICHT in 11 pt fett, in einem Kasten über die ganze Breite. Barcode und Adresse sind unverändert. Soll ich eines drucken?",
    ),
    ("Print 3 copies", "Drucke 3 Kopien"),
    ("Sign in…", "Anmelden…"),
    (
        "Opens a terminal window that signs you in to this AI app",
        "Öffnet ein Terminalfenster, in dem du dich bei dieser KI-App anmeldest",
    ),
    (
        "Finish signing in in the window that opened, then press Connect.",
        "Schließe die Anmeldung im geöffneten Fenster ab und drücke dann Verbinden.",
    ),
    ("Sign in to {name}", "Bei {name} anmelden"),
    (
        "You're not signed in to {name}. Press Sign in, finish signing in in the window that opens, then send your message again.",
        "Du bist bei {name} nicht angemeldet. Drücke Anmelden, schließe die Anmeldung im geöffneten Fenster ab und sende deine Nachricht erneut.",
    ),
    (
        "{name} can't use ThermalPrint's tools because your organization's Copilot policy turns off MCP servers. Ask your GitHub organization's admin to allow MCP servers in Copilot, or use another AI.",
        "{name} kann die Werkzeuge von ThermalPrint nicht nutzen, weil die Copilot-Richtlinie deiner Organisation MCP-Server abschaltet. Bitte den Administrator deiner GitHub-Organisation, MCP-Server in Copilot zu erlauben, oder nutze eine andere KI.",
    ),
    (
        "GitHub said your account can't use {name}. Check that your GitHub account has a Copilot plan. If Copilot comes from your work or school, ask the organization's admin to turn on Copilot CLI.",
        "GitHub meldet, dass dein Konto {name} nicht nutzen darf. Prüfe, ob dein GitHub-Konto einen Copilot-Plan hat. Wenn du Copilot über deine Arbeit oder Schule bekommst, bitte den Administrator der Organisation, Copilot CLI einzuschalten.",
    ),
    (
        "{name} doesn't accept classic GitHub tokens (ghp_…). Remove the COPILOT_GITHUB_TOKEN setting from your computer, or replace it with a fine-grained token that has the Copilot Requests permission, then press Sign in.",
        "{name} akzeptiert keine klassischen GitHub-Tokens (ghp_…). Entferne die Einstellung COPILOT_GITHUB_TOKEN von deinem Computer oder ersetze sie durch ein feingranulares Token mit der Berechtigung Copilot Requests und drücke dann Anmelden.",
    ),
    (
        "{name} is installed as the Snap package \"{snap}\", which is sealed off from the rest of the computer, so it can't reach ThermalPrint. Install GitHub's own Copilot CLI instead (in a terminal: npm install -g @github/copilot), then try again.",
        "{name} ist als Snap-Paket \"{snap}\" installiert, das vom Rest des Computers abgeschottet ist und ThermalPrint daher nicht erreicht. Installiere stattdessen die Copilot CLI von GitHub (im Terminal: npm install -g @github/copilot) und versuche es dann erneut.",
    ),
    (
        "{name} is installed as the Snap package \"{snap}\", which is sealed off from the rest of the computer, so it can't reach ThermalPrint. Install {name} another way, such as with its own installer or npm, then try again.",
        "{name} ist als Snap-Paket \"{snap}\" installiert, das vom Rest des Computers abgeschottet ist und ThermalPrint daher nicht erreicht. Installiere {name} auf andere Weise, etwa mit dem eigenen Installer oder npm, und versuche es dann erneut.",
    ),
    (
        "Your {name} plan has used up this month's requests. Wait for it to reset, raise the limit in your GitHub Copilot settings, or use another AI.",
        "Dein {name}-Plan hat die Anfragen für diesen Monat aufgebraucht. Warte, bis er zurückgesetzt wird, erhöhe das Limit in deinen GitHub-Copilot-Einstellungen oder nutze eine andere KI.",
    ),
    (
        "Google no longer lets personal Google accounts use Gemini CLI, so signing in again won't help. Switch to Antigravity CLI, Google's replacement, under An AI app on this computer, or use the Gemini card in AI settings with a key from Google AI Studio.",
        "Google erlaubt Gemini CLI nicht mehr mit privaten Google-Konten, daher hilft erneutes Anmelden nicht. Wechsle unter Eine KI-App auf diesem Computer zu Antigravity CLI, dem Nachfolger von Google, oder nutze die Gemini-Karte in den KI-Einstellungen mit einem Schlüssel aus Google AI Studio.",
    ),
    ("Hide labels", "Namen ausblenden"),
    (
        "Hide the button labels",
        "Die Namen der Schaltflächen ausblenden",
    ),
    (
        "Show the button labels",
        "Die Namen der Schaltflächen anzeigen",
    ),
    ("The app's own default", "Standard der App"),
    ("{model} (recommended)", "{model} (empfohlen)"),
    (
        "Leave it on the app's default, or pick a model your plan includes.",
        "Lass den Standard der App oder wähle ein Modell, das dein Abo enthält.",
    ),
    (
        "The recommended model is chosen for you. After Connect, the list shows every model your account offers.",
        "Das empfohlene Modell ist schon ausgewählt. Nach Verbinden zeigt die Liste alle Modelle deines Kontos.",
    ),
    (
        "The list shows every model your account offers. Changing it needs Connect again.",
        "Die Liste zeigt alle Modelle deines Kontos. Nach einer Änderung drücke erneut Verbinden.",
    ),
    (
        "The download was cancelled.",
        "Der Download wurde abgebrochen.",
    ),
    (
        "The downloaded speech model is damaged. Please try again.",
        "Das heruntergeladene Sprachmodell ist beschädigt. Versuch es bitte noch einmal.",
    ),
    (
        "The speech model isn't downloaded yet.",
        "Das Sprachmodell ist noch nicht heruntergeladen.",
    ),
    (
        "Could not reach the download server: {error}",
        "Der Download-Server ist nicht erreichbar: {error}",
    ),
    (
        "The download server answered with error {status}.",
        "Der Download-Server meldete Fehler {status}.",
    ),
    (
        "Downloading the speech model. Recording starts when it's ready.",
        "Das Sprachmodell wird heruntergeladen. Die Aufnahme beginnt, sobald es fertig ist.",
    ),
    (
        "Dictate your message instead of typing it. Speech is recognized on this computer, so it works with every AI and what you say never leaves this computer. You can check the text before sending.",
        "Diktiere deine Nachricht, statt sie zu tippen. Die Sprache wird auf diesem Computer erkannt: Das funktioniert mit jeder KI, und was du sagst, verlässt den Computer nie. Du kannst den Text vor dem Senden prüfen.",
    ),
    ("Turn on voice typing", "Spracheingabe einschalten"),
    ("Not now", "Nicht jetzt"),
    ("Voice typing", "Spracheingabe"),
    (
        "On this computer (free, private)",
        "Auf diesem Computer (kostenlos, privat)",
    ),
    ("With a connected AI", "Mit einer verbundenen KI"),
    (
        "Connect OpenAI, Gemini or Grok, or an OpenAI-compatible service with a speech model, to use its speech service instead.",
        "Verbinde OpenAI, Gemini oder Grok oder einen OpenAI-kompatiblen Dienst mit Sprachmodell, um dessen Spracherkennung zu nutzen.",
    ),
    (
        "What you say is sent to that service to turn it into text, under your account.",
        "Was du sagst, wird an diesen Dienst gesendet und dort mit deinem Konto in Text umgewandelt.",
    ),
    ("Delete the model", "Modell löschen"),
    (
        "Frees the space. It is downloaded again the next time you dictate.",
        "Gibt den Speicherplatz frei. Es wird beim nächsten Diktieren erneut heruntergeladen.",
    ),
    (
        "Speech is recognized right on this computer: it's free, works with every AI and what you say never leaves this computer. It needs a one-time download of a speech model ({size} MB).",
        "Die Sprache wird direkt auf diesem Computer erkannt: kostenlos, mit jeder KI, und was du sagst, verlässt den Computer nie. Dafür wird einmalig ein Sprachmodell heruntergeladen ({size} MB).",
    ),
    ("Download ({size} MB)", "Herunterladen ({size} MB)"),
    ("Use {name} instead", "Stattdessen {name} verwenden"),
    ("With {name}", "Mit {name}"),
    (
        "✓ The speech model is on this computer ({size} MB). It works with every AI, and nothing you say leaves this computer.",
        "✓ Das Sprachmodell ist auf diesem Computer ({size} MB). Es funktioniert mit jeder KI, und nichts, was du sagst, verlässt den Computer.",
    ),
    ("Other model…", "Anderes Modell…"),
    ("Model name", "Modellname"),
    (
        "The first time you press the microphone button, ThermalPrint offers to download its speech model ({size} MB, once). After that, it works with every AI, offline, and nothing you say leaves this computer.",
        "Beim ersten Druck auf die Mikrofontaste bietet ThermalPrint an, sein Sprachmodell herunterzuladen ({size} MB, einmalig). Danach funktioniert es mit jeder KI, offline, und nichts, was du sagst, verlässt diesen Computer.",
    ),
    (
        "\"With a connected AI\" needs OpenAI, Gemini or Grok: Claude and AI apps on this computer can't turn speech into text.",
        "„Mit einer verbundenen KI“ braucht OpenAI, Gemini oder Grok: Claude und KI-Apps auf diesem Computer können Sprache nicht in Text umwandeln.",
    ),
    ("Add one…", "Einen hinzufügen…"),
    (
        "Close window · ThermalPrint keeps running in the tray",
        "Fenster schließen · ThermalPrint läuft im Infobereich weiter",
    ),
    (
        "Keep ThermalPrint running?",
        "ThermalPrint weiterlaufen lassen?",
    ),
    ("Keep running in the tray", "Im Infobereich weiterlaufen"),
    ("Quit ThermalPrint", "ThermalPrint beenden"),
    (
        "Background printing is on, so closing the window keeps ThermalPrint running in the tray to print labels that arrive in the watch folder.",
        "Das Drucken im Hintergrund ist an. Wenn du das Fenster schließt, läuft ThermalPrint im Infobereich weiter und druckt Etiketten, die im überwachten Ordner ankommen.",
    ),
    (
        "To quit later, choose Quit in the tray menu or in the main menu. You can turn background printing off in Import & Convert, on the Automation tab.",
        "Zum Beenden wähle später Beenden im Menü des Infobereichs oder im Hauptmenü. Das Drucken im Hintergrund schaltest du unter Importieren auf dem Tab Automatisierung aus.",
    ),
    (
        "Your {name} sign-in has run out. Open AI settings and press Connect next to {name}.",
        "Deine Anmeldung bei {name} ist abgelaufen. Öffne die KI-Einstellungen und klicke neben {name} auf Verbinden.",
    ),
    ("Added a picture", "Bild hinzugefügt"),
    (
        "Connecting your services…",
        "Deine Dienste werden verbunden…",
    ),
    ("Adding the picture…", "Bild wird hinzugefügt…"),
    ("Your AI", "Deine KI"),
    ("Connected services", "Verbundene Dienste"),
    ("Using {service}…", "{service} wird verwendet…"),
    (
        "Let the AI use your other apps while it works on labels, with every AI you set up. It uses a service only when you ask for it.",
        "Lass die KI beim Gestalten von Etiketten deine anderen Apps nutzen, mit jeder eingerichteten KI. Sie nutzt einen Dienst nur, wenn du sie darum bittest.",
    ),
    ("Signing in…", "Anmeldung läuft…"),
    ("✓ Connected", "✓ Verbunden"),
    ("Connected, turned off", "Verbunden, ausgeschaltet"),
    ("Not connected", "Nicht verbunden"),
    ("Remove this service", "Diesen Dienst entfernen"),
    ("Sign out", "Abmelden"),
    (
        "Forget the sign-in on this computer",
        "Anmeldung auf diesem Computer vergessen",
    ),
    ("Use with AI", "Mit KI verwenden"),
    ("Sign in in your browser", "Im Browser anmelden"),
    (
        "Finish signing in in your browser, then come back here.",
        "Schließe die Anmeldung im Browser ab und kehre dann hierher zurück.",
    ),
    ("Open the page again", "Seite erneut öffnen"),
    ("Add a service", "Dienst hinzufügen"),
    (
        "Services are reached straight from this computer, under your own account, and only while they're connected. Sign-ins are kept in your system's password store.",
        "Dienste werden direkt von diesem Computer aus mit deinem eigenen Konto erreicht, und nur solange sie verbunden sind. Anmeldungen werden im Passwortspeicher deines Systems aufbewahrt.",
    ),
    (
        "Any service that offers an MCP server on the web. Its website gives the address, which often ends in /mcp.",
        "Jeder Dienst, der einen MCP-Server im Web anbietet. Seine Website nennt die Adresse, die oft auf /mcp endet.",
    ),
    ("Such as My Shop", "Zum Beispiel Mein Shop"),
    ("Key (optional)", "Schlüssel (optional)"),
    (
        "Only if the service gave you one",
        "Nur, wenn der Dienst dir einen gegeben hat",
    ),
    ("Add and connect", "Hinzufügen und verbinden"),
    (
        "Enter the server's address, starting with https://",
        "Gib die Adresse des Servers ein, beginnend mit https://",
    ),
    (
        "✓ {name} is connected. Ask the AI to use it, such as \"put my {name} logo on this label\".",
        "✓ {name} ist verbunden. Bitte die KI, es zu nutzen, etwa: \"setz mein {name}-Logo auf dieses Etikett\".",
    ),
    (
        "✓ {name} is connected with your key.",
        "✓ {name} ist mit deinem Schlüssel verbunden.",
    ),
    (
        "Find your Canva designs and put them on labels, or let the AI make new designs in your Canva account.",
        "Finde deine Canva-Designs und setze sie auf Etiketten, oder lass die KI neue Designs in deinem Canva-Konto erstellen.",
    ),
    (
        "Compare shipping rates, buy USPS, UPS, FedEx and other carrier labels, track packages, and print the labels on your thermal printer at 4 x 6 in. The AI asks before it buys a label.",
        "Vergleiche Versandtarife, kaufe Etiketten von USPS, UPS, FedEx und anderen Versanddiensten, verfolge Pakete und drucke die Etiketten im Format 4 x 6 in auf deinem Thermodrucker. Die KI fragt, bevor sie ein Etikett kauft.",
    ),
    (
        "Read your store's orders and products to make packing slips, shipping, product, price and barcode labels. The AI only reads your store; it never changes it.",
        "Liest die Bestellungen und Produkte deines Shops für Lieferscheine sowie Versand-, Produkt-, Preis- und Barcode-Etiketten. Die KI liest deinen Shop nur und ändert nie etwas.",
    ),
    (
        "Read the items, prices, SKUs and stock in your Square catalog to make price tags, shelf labels and barcode stickers. The AI only reads your account; it never changes it.",
        "Liest Artikel, Preise, SKUs und Bestand aus deinem Square-Katalog für Preisschilder, Regaletiketten und Barcode-Aufkleber. Die KI liest dein Konto nur und ändert nie etwas.",
    ),
    (
        "Fill batch labels from the rows of your Airtable bases, such as addresses, inventory, asset tags or name badges.",
        "Fülle Serienetiketten mit den Zeilen deiner Airtable-Bases, etwa Adressen, Inventar, Inventarschilder oder Namensschilder.",
    ),
    ("Free account works", "Kostenloses Konto genügt"),
    (
        "Free account works; you pay only for the labels you buy",
        "Kostenloses Konto genügt; du zahlst nur die Etiketten, die du kaufst",
    ),
    (
        "Connecting is free; you need a Shopify store (its free trial works)",
        "Verbinden ist kostenlos; du brauchst einen Shopify-Shop (die kostenlose Testphase genügt)",
    ),
    (
        "ThermalPrint is free. If a service needs a paid plan, you pay the service, never ThermalPrint.",
        "ThermalPrint ist kostenlos. Braucht ein Dienst einen bezahlten Tarif, bezahlst du den Dienst, nie ThermalPrint.",
    ),
    (
        "Enter your store and its app's keys",
        "Gib deinen Shop und die Schlüssel seiner App ein",
    ),
    (
        "Shopify asks for a small app of your own, made once in your store. It's free and takes about five minutes:",
        "Shopify braucht eine kleine eigene App, einmal in deinem Shop angelegt. Sie ist kostenlos und dauert etwa fünf Minuten:",
    ),
    (
        "1. Open the Shopify Dev Dashboard (dev.shopify.com) with your store's account and create an app named ThermalPrint.",
        "1. Öffne das Shopify Dev Dashboard (dev.shopify.com) mit dem Konto deines Shops und erstelle eine App namens ThermalPrint.",
    ),
    (
        "2. Create a version of the app with the scopes read_orders and read_products, and release it.",
        "2. Erstelle eine Version der App mit den Berechtigungen read_orders und read_products und veröffentliche sie.",
    ),
    (
        "3. On the app's overview page, press Install app and choose your store.",
        "3. Drücke auf der Übersichtsseite der App auf Install app und wähle deinen Shop.",
    ),
    (
        "4. Copy the Client ID and Client secret from the app's Settings and paste them here.",
        "4. Kopiere Client ID und Client secret aus den Einstellungen (Settings) der App und füge sie hier ein.",
    ),
    ("Open the Dev Dashboard", "Dev Dashboard öffnen"),
    ("Step-by-step guide", "Schritt-für-Schritt-Anleitung"),
    ("Store", "Shop"),
    ("Client ID", "Client ID"),
    ("Client secret", "Client secret"),
    (
        "Or an Admin API access token (shpat_…)",
        "Oder ein Admin-API-Zugriffstoken (shpat_…)",
    ),
    (
        "The AI wants to print {copies} copies of a label from a connected service on {printer}.",
        "Die KI möchte {copies} Exemplare eines Etiketts aus einem verbundenen Dienst auf {printer} drucken.",
    ),
];
const FR: &[(&str, &str)] = &[
    ("Check label", "Vérifier l’étiquette"),
    (
        "Compare barcodes in the original and prepared label",
        "Comparer les codes-barres de l’original et de l’étiquette préparée",
    ),
    ("Checking barcodes…", "Vérification des codes-barres…"),
    (
        "{matched} matched, {missing} missing or unreadable. Check the crop and label size.",
        "Correspondances : {matched}. Manquants ou illisibles : {missing}. Vérifiez le recadrage et la taille de l’étiquette.",
    ),
    (
        "Matching barcode values ({count}). Scan a test print to confirm.",
        "Valeurs de codes-barres correspondantes ({count}). Scannez une impression de test pour confirmer.",
    ),
    (
        "No barcode could be read in the original. The label could not be verified.",
        "Aucun code-barres n’a pu être lu dans l’original. L’étiquette n’a pas pu être vérifiée.",
    ),
    ("Show code locations", "Afficher l’emplacement des codes"),
    (
        "Label Check could not finish. Try again.",
        "La vérification de l’étiquette n’a pas abouti. Réessayez.",
    ),
    ("Assist Crop", "Recadrage assisté"),
    (
        "Use local text recognition to suggest a shipping label region",
        "Utiliser la reconnaissance de texte locale pour proposer une zone d’étiquette d’expédition",
    ),
    (
        "Looking for shipping label text…",
        "Recherche du texte de l’étiquette d’expédition…",
    ),
    (
        "The blue outline on the original page shows the suggested crop.",
        "Le contour bleu sur la page d’origine indique le recadrage proposé.",
    ),
    ("Use suggested crop", "Utiliser le recadrage proposé"),
    ("Dismiss suggestion", "Ignorer la suggestion"),
    (
        "No clear shipping label found. Choose a region or adjust the crop manually.",
        "Aucune étiquette d’expédition clairement identifiable. Choisissez une zone ou ajustez le recadrage manuellement.",
    ),
    (
        "Install Tesseract with English language data and make it available on PATH to use Assist Crop.",
        "Installez Tesseract avec les données pour l’anglais et ajoutez-le au PATH pour utiliser le recadrage assisté.",
    ),
    (
        "Tesseract could not read the page. Check that its English language data is installed.",
        "Tesseract n’a pas pu lire la page. Vérifiez que les données pour l’anglais sont installées.",
    ),
    (
        "Could not read the OCR result.",
        "Impossible de lire le résultat de la reconnaissance de texte.",
    ),
    ("No matches", "Aucun résultat"),
    ("Open ThermalPrint", "Ouvrir ThermalPrint"),
    ("Check barcodes", "Vérifier les codes"),
    ("Background printing", "Impression en arrière-plan"),
    (
        "Keep running when the window is closed",
        "Continuer après la fermeture de la fenêtre",
    ),
    (
        "The tray menu opens ThermalPrint, pauses automatic printing, or quits. Your computer must be awake.",
        "Le menu de notification permet d’ouvrir ThermalPrint, de suspendre l’impression automatique ou de quitter. L’ordinateur doit rester éveillé.",
    ),
    ("Start at login", "Démarrer à la connexion"),
    (
        "Automatic printing checks file contents to prevent repeat prints, even after a file is renamed.",
        "L’impression automatique vérifie le contenu pour éviter les doublons, même après un changement de nom.",
    ),
    (
        "Clear duplicate protection…",
        "Réinitialiser la protection contre les doublons…",
    ),
    (
        "Clear duplicate protection?",
        "Réinitialiser la protection contre les doublons ?",
    ),
    (
        "Previously printed files can print automatically again if they arrive in the watch folder.",
        "Les fichiers déjà imprimés pourront être réimprimés automatiquement s’ils arrivent dans le dossier surveillé.",
    ),
    (
        "Clear duplicate protection",
        "Réinitialiser la protection contre les doublons",
    ),
    (
        "Printer setup assistant",
        "Assistant de configuration de l’imprimante",
    ),
    (
        "Set up printer and label stock",
        "Configurer l’imprimante et les étiquettes",
    ),
    ("Next", "Suivant"),
    ("Print one test label", "Imprimer une étiquette de test"),
    ("Close assistant", "Fermer l’assistant"),
    ("Saved label stock", "Supports d’étiquettes enregistrés"),
    ("Stock profile name", "Nom du profil de support"),
    ("Save stock profile", "Enregistrer le profil de support"),
    ("Reprint…", "Réimprimer…"),
    (
        "Review and reprint with the recorded settings",
        "Vérifier et réimprimer avec les paramètres enregistrés",
    ),
    ("Reprint label?", "Réimprimer l’étiquette ?"),
    (
        "This sends another print job using the recorded settings.",
        "Cela envoie une nouvelle tâche avec les paramètres enregistrés.",
    ),
    ("Reprint", "Réimprimer"),
    ("Cable flag", "Étiquette de câble"),
    (
        "Matching cable IDs on both sides of a fold",
        "Même identifiant de câble des deux côtés du pli",
    ),
    ("Price and barcode", "Prix et code-barres"),
    (
        "Product, price, and scannable stock code",
        "Produit, prix et code article lisible",
    ),
    ("Shelf barcode", "Code-barres de rayon"),
    (
        "Shelf location with a stock barcode",
        "Emplacement de rayon avec code article",
    ),
    ("Small product QR", "Petit QR code produit"),
    (
        "Compact product details and QR code",
        "Informations produit compactes et QR code",
    ),
    ("Printing", "Impression de"),
    (
        "Print labels automatically?",
        "Imprimer les étiquettes automatiquement ?",
    ),
    (
        "Every label that lands in the watch folder will print by itself, without you pressing Print. A folder used only for labels is safest.",
        "Chaque étiquette qui arrive dans le dossier surveillé s'imprimera toute seule, sans que vous appuyiez sur Imprimer. Un dossier réservé aux étiquettes est le plus sûr.",
    ),
    (
        "This looks like your Downloads folder: an invoice or any other PDF saved there could print too. A separate folder just for labels is safer.",
        "Cela ressemble à votre dossier Téléchargements : une facture ou tout autre PDF enregistré là pourrait aussi s'imprimer. Un dossier séparé réservé aux étiquettes est plus sûr.",
    ),
    (
        "Only single-page labels whose crop needs no review print. Each one waits 5 seconds with a Cancel button, and Pause stops everything.",
        "Seules les étiquettes d'une page dont le recadrage ne demande aucune vérification s'impriment. Chacune attend 5 secondes avec un bouton Annuler, et Pause arrête tout.",
    ),
    ("Turn on", "Activer"),
    ("auto-print paused", "impression auto en pause"),
    ("auto-print on", "impression auto activée"),
    ("Resume auto-print", "Reprendre l'impression auto"),
    ("Pause auto-print", "Mettre l'impression auto en pause"),
    (
        "Stop or restart printing labels by themselves. Waiting labels stay in the queue.",
        "Arrête ou relance l'impression automatique des étiquettes. Les étiquettes en attente restent dans la file.",
    ),
    (
        "Print labels automatically",
        "Imprimer les étiquettes automatiquement",
    ),
    (
        "Print labels that land in this folder by themselves. Only single-page labels whose crop needs no review print; the rest wait in the queue. Off until you turn it on.",
        "Imprime toutes seules les étiquettes qui arrivent dans ce dossier. Seules les étiquettes d'une page dont le recadrage ne demande aucune vérification s'impriment ; les autres attendent dans la file. Désactivé tant que vous ne l'activez pas.",
    ),
    ("Only files named", "Seulement les fichiers nommés"),
    (
        "Leave empty to print every label. Use * for any letters and ? for one letter; separate several names with commas.",
        "Laissez vide pour imprimer toutes les étiquettes. Utilisez * pour n'importe quelles lettres et ? pour une lettre ; séparez plusieurs noms par des virgules.",
    ),
    (
        "File names that print automatically",
        "Noms de fichiers imprimés automatiquement",
    ),
    ("Most per minute", "Maximum par minute"),
    (
        "A burst of files cannot print more labels than this in one minute; the rest wait.",
        "Une rafale de fichiers ne peut pas imprimer plus d'étiquettes que ce nombre en une minute ; les autres attendent.",
    ),
    (
        "Most labels printed automatically per minute",
        "Nombre maximal d'étiquettes imprimées automatiquement par minute",
    ),
    ("Safe margin", "Marge de sécurité"),
    (
        "Keep content this far from the label's edge. It is shaded on the canvas and objects inside it are flagged, even when the printer's driver reports no unprintable border. It is remembered for each printer.",
        "Gardez le contenu à cette distance du bord de l'étiquette. La zone est grisée sur le canevas et les objets qui s'y trouvent sont signalés, même si le pilote de l'imprimante ne signale aucun bord non imprimable. Elle est mémorisée pour chaque imprimante.",
    ),
    (
        "Safe margin in millimeters",
        "Marge de sécurité en millimètres",
    ),
    (
        "These objects reach into the unprintable border or your safe margin and may be cut off:",
        "Ces objets atteignent le bord non imprimable ou votre marge de sécurité et peuvent être coupés :",
    ),
    (
        "Choose a printer in Print Center to see its unprintable border, or set a safe margin in the View menu.",
        "Choisissez une imprimante dans le Centre d'impression pour voir son bord non imprimable, ou définissez une marge de sécurité dans le menu Affichage.",
    ),
    (
        "Select printer media in Print Center to see its unprintable border, or set a safe margin in the View menu.",
        "Choisissez le support dans le Centre d'impression pour voir son bord non imprimable, ou définissez une marge de sécurité dans le menu Affichage.",
    ),
    (
        "Choose media that matches this label's size to see the printer's unprintable border, or set a safe margin in the View menu.",
        "Choisissez un support qui correspond à la taille de cette étiquette pour voir le bord non imprimable de l'imprimante, ou définissez une marge de sécurité dans le menu Affichage.",
    ),
    (
        "The printer's driver reports no unprintable border for this media. Set a safe margin in the View menu to keep content away from the edge.",
        "Le pilote de l'imprimante ne signale aucun bord non imprimable pour ce support. Définissez une marge de sécurité dans le menu Affichage pour garder le contenu loin du bord.",
    ),
    (
        "Keeps designs this far from the label's edge. Use it when your printer cuts off the edges but its driver reports no unprintable border. It is remembered for each printer.",
        "Garde les modèles à cette distance du bord de l'étiquette. À utiliser quand votre imprimante coupe les bords alors que son pilote ne signale aucun bord non imprimable. Mémorisée pour chaque imprimante.",
    ),
    ("Logo in the center", "Logo au centre"),
    (
        "A logo hides part of the code. ThermalPrint keeps it small enough, and uses the highest error correction, so phones can still scan it.",
        "Un logo masque une partie du code. ThermalPrint le garde assez petit et utilise la correction d'erreurs maximale, pour que les téléphones puissent toujours le scanner.",
    ),
    ("Add logo…", "Ajouter un logo…"),
    ("Change logo…", "Changer le logo…"),
    ("Remove logo", "Retirer le logo"),
    ("Choose a saved logo", "Choisir un logo enregistré"),
    ("Logo size", "Taille du logo"),
    (
        "The share of the code's width that is cleared for the logo",
        "La part de la largeur du code libérée pour le logo",
    ),
    (
        "Largest size that scans reliably:",
        "Taille maximale qui se scanne de façon fiable :",
    ),
    (
        "Error correction is set to High while a logo is used.",
        "La correction d'erreurs est réglée sur Élevée tant qu'un logo est utilisé.",
    ),
    (
        "The code is small for a logo. Make it at least this wide:",
        "Le code est petit pour un logo. Donnez-lui au moins cette largeur :",
    ),
    ("No printer selected", "Aucune imprimante sélectionnée"),
    (
        "No recent documents yet. Labels you open will appear here.",
        "Aucun document récent pour l'instant. Les étiquettes que vous ouvrez apparaîtront ici.",
    ),
    ("Reviewed", "Vérifiée"),
    (
        "Print this label (Ctrl+P)",
        "Imprimer cette étiquette (Ctrl+P)",
    ),
    ("Add a label first", "Ajoutez d'abord une étiquette"),
    (
        "The preview is still being prepared",
        "L'aperçu est encore en préparation",
    ),
    (
        "The label would be clipped. Adjust the layout",
        "L'étiquette serait coupée. Ajustez la mise en page",
    ),
    (
        "Tick Reviewed once you have checked the crop",
        "Cochez Vérifiée une fois le recadrage contrôlé",
    ),
    (
        "Wait for the current operation to finish",
        "Attendez la fin de l'opération en cours",
    ),
    ("Undo", "Annuler"),
    ("Dismiss", "Fermer"),
    ("Watching", "Surveillance de"),
    ("Hide this", "Masquer"),
    ("Turn watching back on", "Réactiver la surveillance"),
    ("Recent messages", "Messages récents"),
    ("Show recent messages", "Afficher les messages récents"),
    ("Add from Processed…", "Ajouter depuis Processed…"),
    (
        "Keep going if a label fails",
        "Continuer si une étiquette échoue",
    ),
    ("Open Import & Convert", "Ouvrir Importer et convertir"),
    ("Messages", "Messages"),
    ("Will print", "Impression prévue"),
    (
        "Labels added from now on count as reviewed, so Print all does not wait for you to check each crop. Turn this on only for labels whose layout you trust.",
        "Les étiquettes ajoutées à partir de maintenant comptent comme vérifiées, donc Tout imprimer n'attend pas la vérification de chaque recadrage. À activer uniquement pour des étiquettes dont vous connaissez la mise en page.",
    ),
    (
        "Choose labels from the Processed folder to print them again",
        "Choisissez des étiquettes du dossier Processed pour les réimprimer",
    ),
    (
        "Print all skips a label that fails and continues with the rest. Failed labels stay in the queue.",
        "Tout imprimer ignore une étiquette en échec et continue avec les autres. Les étiquettes en échec restent dans la file.",
    ),
    ("Nothing yet", "Rien pour l'instant"),
    ("Current printer", "Imprimante actuelle"),
    (
        "Printer for watched labels",
        "Imprimante pour les étiquettes surveillées",
    ),
    (
        "Skip review for automatic crops",
        "Ignorer la vérification des recadrages automatiques",
    ),
    ("Get ready to print", "Préparez-vous à imprimer"),
    (
        "Choose your label printer in Import & Convert",
        "Choisissez votre imprimante d'étiquettes dans Importer et convertir",
    ),
    (
        "Add your label printer in your system settings, then reopen the app",
        "Ajoutez votre imprimante d'étiquettes dans les réglages du système, puis rouvrez l'application",
    ),
    (
        "Choose the label size your printer has loaded",
        "Choisissez la taille d'étiquette chargée dans votre imprimante",
    ),
    (
        "Optional: watch a folder such as Downloads so new labels appear by themselves",
        "Facultatif : surveillez un dossier comme Téléchargements pour que les nouvelles étiquettes apparaissent d'elles-mêmes",
    ),
    ("Restore your last queue?", "Restaurer la dernière file ?"),
    (
        "Move printed labels to a Processed folder",
        "Déplacer les étiquettes imprimées vers un dossier Processed",
    ),
    (
        "After printing, labels from the watch folder are removed from the queue and moved into a Processed folder inside it. Labels added from elsewhere are not moved.",
        "Après l'impression, les étiquettes du dossier surveillé sont retirées de la file et déplacées dans un dossier Processed à l'intérieur. Les étiquettes ajoutées depuis ailleurs ne sont pas déplacées.",
    ),
    (
        "Name processed labels by date and recipient",
        "Nommer les étiquettes traitées par date et destinataire",
    ),
    (
        "Moved labels are renamed to the print date and the ship-to name, such as 2026-12-14_Jane_Doe.pdf. Spaces in the name become underscores. A label whose name cannot be read keeps its own file name.",
        "Les étiquettes déplacées sont renommées avec la date d'impression et le nom du destinataire, par exemple 2026-12-14_Jane_Doe.pdf. Les espaces du nom deviennent des tirets bas. Une étiquette dont le nom ne peut pas être lu garde son nom de fichier.",
    ),
    ("About ThermalPrint", "À propos de ThermalPrint"),
    ("Add labels…", "Ajouter des étiquettes…"),
    ("Advanced driver resolution", "Résolution avancée du pilote"),
    ("Copies", "Copies"),
    ("Height", "Hauteur"),
    ("Width", "Largeur"),
    ("W", "L"),
    ("H", "H"),
    (
        "Import PDF or image labels (Ctrl+O)",
        "Importer des étiquettes PDF ou image (Ctrl+O)",
    ),
    ("Printing service: CUPS", "Service d'impression : CUPS"),
    (
        "Refresh available CUPS printers",
        "Actualiser les imprimantes CUPS disponibles",
    ),
    ("Rendering DPI", "DPI de rendu"),
    ("Save", "Enregistrer"),
    ("Serial variable", "Variable de série"),
    (
        "Swap label width and height",
        "Intervertir la largeur et la hauteur de l'étiquette",
    ),
    ("Swap portrait / landscape", "Basculer portrait / paysage"),
    ("Templates", "Modèles"),
    ("Zoom in", "Zoom avant"),
    ("Zoom out", "Zoom arrière"),
    (
        "A successful submission means CUPS accepted the job; check physical output and barcode readability.",
        "Un envoi réussi signifie que CUPS a accepté le travail ; vérifiez l'impression et la lisibilité du code-barres.",
    ),
    ("Actual size", "Taille réelle"),
    (
        "Add new PDF and image labels automatically when they appear in a folder, such as Downloads. Files already there when you turn this on are ignored; labels saved while ThermalPrint is closed are added when it opens.",
        "Ajouter automatiquement les nouvelles étiquettes PDF et image dès qu'elles apparaissent dans un dossier, comme Téléchargements. Les fichiers déjà présents à l'activation sont ignorés ; les étiquettes enregistrées quand ThermalPrint est fermé sont ajoutées à son ouverture.",
    ),
    ("Alignment", "Alignement"),
    ("Back", "Retour"),
    ("Backward", "Vers l'arrière"),
    ("Barcode or QR code content", "Contenu du code-barres ou QR"),
    (
        "Black-and-white threshold (advanced)",
        "Seuil noir et blanc (avancé)",
    ),
    ("Bold", "Gras"),
    ("Cancel", "Annuler"),
    ("Center", "Centre"),
    ("Check CUPS job status", "Vérifier l'état des travaux CUPS"),
    (
        "Check jobs submitted to the selected CUPS printer",
        "Vérifie les travaux envoyés à l'imprimante CUPS sélectionnée",
    ),
    (
        "Check jobs submitted to the selected printer",
        "Vérifie les travaux envoyés à l'imprimante sélectionnée",
    ),
    (
        "Check the original crop, then confirm it in the left panel.",
        "Vérifiez le recadrage d'origine, puis confirmez-le dans le panneau de gauche.",
    ),
    (
        "Choose a printer in Print Center first.",
        "Choisissez d'abord une imprimante dans le Centre d'impression.",
    ),
    (
        "Choose a printer in Print Center to print this design. Export is available without a printer.",
        "Choisissez une imprimante dans le Centre d'impression pour imprimer ce modèle. L'export reste possible sans imprimante.",
    ),
    ("Choose folder…", "Choisir un dossier…"),
    ("Clear", "Retirer"),
    ("Clear history", "Effacer l'historique"),
    ("Close", "Fermer"),
    (
        "Copy version information",
        "Copier les informations de version",
    ),
    ("Credits and license", "Crédits et licence"),
    ("Custom scale", "Échelle personnalisée"),
    (
        "Default processing preserves tones. Thresholding can damage fine barcode detail.",
        "Le traitement par défaut préserve les tons. Le seuillage peut abîmer les détails fins du code-barres.",
    ),
    ("Delete", "Supprimer"),
    (
        "Delete all selected objects",
        "Supprimer tous les objets sélectionnés",
    ),
    ("Delete selected", "Supprimer la sélection"),
    (
        "Delete selected objects",
        "Supprimer les objets sélectionnés",
    ),
    (
        "Design a custom label or prepare a downloaded shipping label.",
        "Concevez votre propre étiquette ou préparez une étiquette d'expédition téléchargée.",
    ),
    (
        "Design and prepare thermal labels for Linux.",
        "Concevez et préparez des étiquettes thermiques pour Linux.",
    ),
    (
        "Design and prepare thermal labels for macOS.",
        "Concevez et préparez des étiquettes thermiques pour macOS.",
    ),
    ("Discard", "Abandonner"),
    (
        "Drag to draw. Drag inside to move; drag a corner to resize. Crop coordinates refer to the original page.",
        "Faites glisser pour dessiner. Glissez à l'intérieur pour déplacer, un coin pour redimensionner. Les coordonnées du recadrage se rapportent à la page d'origine.",
    ),
    (
        "Drag to move · square to resize · circle to rotate · Shift: 15°",
        "Glisser pour déplacer · carré pour redimensionner · cercle pour pivoter · Maj : 15°",
    ),
    (
        "Drag to rotate freely. Hold Shift to snap to 15°.",
        "Faites glisser pour pivoter librement. Maintenez Maj pour aimanter à 15°.",
    ),
    (
        "Driver default resolution",
        "Résolution par défaut du pilote",
    ),
    (
        "Drop PDFs or images to build a print queue",
        "Déposez des PDF ou des images pour créer une file d'impression",
    ),
    (
        "Drop a downloaded label anywhere.",
        "Déposez une étiquette téléchargée n'importe où.",
    ),
    ("Duplicate", "Dupliquer"),
    (
        "Duplicate selected objects (Ctrl+D)",
        "Dupliquer les objets sélectionnés (Ctrl+D)",
    ),
    (
        "Embedded image. Resize with W/H or the canvas handle.",
        "Image intégrée. Redimensionnez avec L/H ou la poignée du canevas.",
    ),
    (
        "Enter your real product code or reference",
        "Saisissez votre vrai code produit ou votre référence",
    ),
    (
        "Every row is checked first; nothing prints if a row has a problem.",
        "Chaque ligne est d'abord vérifiée ; rien ne s'imprime si une ligne pose problème.",
    ),
    ("Explore ThermalPrint", "Découvrir ThermalPrint"),
    ("Export", "Exporter"),
    (
        "Export the prepared label as PDF",
        "Exporter l'étiquette préparée en PDF",
    ),
    (
        "Export the prepared label as PNG",
        "Exporter l'étiquette préparée en PNG",
    ),
    ("File", "Fichier"),
    ("Filled", "Rempli"),
    (
        "Fit label to canvas and reset panning",
        "Ajuster l'étiquette au canevas et réinitialiser le déplacement",
    ),
    (
        "Fit label to the preview area",
        "Ajuster l'étiquette à la zone d'aperçu",
    ),
    ("Fit within paper", "Adapter au papier"),
    ("Focus canvas", "Focus sur le canevas"),
    ("Font size in points", "Taille de police en points"),
    ("Forward", "Vers l'avant"),
    (
        "From any marketplace or carrier. No account needed.",
        "De n'importe quelle place de marché ou transporteur. Aucun compte requis.",
    ),
    (
        "Hide navigation and properties to expand the canvas",
        "Masquer la navigation et les propriétés pour agrandir le canevas",
    ),
    ("Horizontal", "Horizontal"),
    (
        "Horizontal print offset in millimeters",
        "Décalage horizontal d'impression en millimètres",
    ),
    (
        "I checked the crop and barcode edges",
        "J'ai vérifié le recadrage et les bords du code-barres",
    ),
    (
        "If the loaded paper matches the printer media, match the output below. Otherwise select media that matches the label size you want.",
        "Si le papier chargé correspond au support de l'imprimante, adaptez la sortie ci-dessous. Sinon, choisissez un support correspondant à la taille d'étiquette souhaitée.",
    ),
    (
        "If the loaded paper matches the printer media, use the button below. To keep the current label size, choose matching media in Print Center instead.",
        "Si le papier chargé correspond au support de l'imprimante, utilisez le bouton ci-dessous. Pour conserver la taille actuelle de l'étiquette, choisissez plutôt un support correspondant dans le Centre d'impression.",
    ),
    ("Job status", "État du travail"),
    ("Label", "Étiquette"),
    (
        "Label height in millimeters",
        "Hauteur de l'étiquette en millimètres",
    ),
    ("Label name", "Nom de l'étiquette"),
    (
        "Label setup (no selection)",
        "Réglages de l'étiquette (aucune sélection)",
    ),
    ("Label stock", "Support d'étiquettes"),
    (
        "Label width in millimeters",
        "Largeur de l'étiquette en millimètres",
    ),
    ("Labels, ready to go.", "Étiquettes prêtes à l'emploi."),
    ("Left", "Gauche"),
    ("MIT License", "Licence MIT"),
    ("Main menu", "Menu principal"),
    (
        "Match label to printer media",
        "Adapter l'étiquette au support de l'imprimante",
    ),
    (
        "Match output to printer media",
        "Adapter la sortie au support de l'imprimante",
    ),
    ("More from the author", "Du même auteur"),
    (
        "Move label earlier in the print queue",
        "Déplacer l'étiquette plus tôt dans la file d'impression",
    ),
    (
        "Move label later in the print queue",
        "Déplacer l'étiquette plus tard dans la file d'impression",
    ),
    (
        "Move object one layer backward",
        "Reculer l'objet d'un plan",
    ),
    ("Move object one layer forward", "Avancer l'objet d'un plan"),
    ("New label", "Nouvelle étiquette"),
    ("No folder chosen", "Aucun dossier choisi"),
    (
        "No printer selected. Export is available without a printer.",
        "Aucune imprimante sélectionnée. L'export reste possible sans imprimante.",
    ),
    ("Object", "Objet"),
    (
        "Object height in millimeters",
        "Hauteur de l'objet en millimètres",
    ),
    (
        "Object horizontal position in millimeters",
        "Position horizontale de l'objet en millimètres",
    ),
    ("Object text", "Texte de l'objet"),
    (
        "Object vertical position in millimeters",
        "Position verticale de l'objet en millimètres",
    ),
    (
        "Object width in millimeters",
        "Largeur de l'objet en millimètres",
    ),
    ("Open", "Ouvrir"),
    (
        "Open a saved label design",
        "Ouvrir un modèle d'étiquette enregistré",
    ),
    ("Open import queue", "Ouvrir la file d'importation"),
    (
        "Open imported labels for review",
        "Ouvrir les étiquettes importées pour les vérifier",
    ),
    (
        "Open this label for review",
        "Ouvrir cette étiquette pour la vérifier",
    ),
    ("Original / crop", "Original / recadrage"),
    (
        "Output label proportions",
        "Proportions de l'étiquette de sortie",
    ),
    ("Output label size", "Taille de l'étiquette de sortie"),
    ("Output settings", "Réglages de sortie"),
    ("Page", "Page"),
    ("Prepare your label", "Préparez votre étiquette"),
    ("Preview row", "Aperçu de la ligne"),
    ("Preview row number", "Numéro de ligne de l'aperçu"),
    (
        "Preview the final label as it will print",
        "Aperçu de l'étiquette finale telle qu'elle sera imprimée",
    ),
    ("Print", "Imprimer"),
    ("Print Center", "Centre d'impression"),
    ("Print alignment test", "Imprimer un test d'alignement"),
    ("Print label   Ctrl+P", "Imprimer l'étiquette   Ctrl+P"),
    (
        "Print label using the selected printer",
        "Imprime l'étiquette avec l'imprimante sélectionnée",
    ),
    (
        "Print one label per row of a spreadsheet, filling ${column} placeholders",
        "Imprime une étiquette par ligne d'un tableur en remplissant les champs ${column}",
    ),
    ("Print using raw ZPL", "Imprimer en ZPL brut"),
    ("Printer & media", "Imprimante et support"),
    ("Printer queue", "File de l'imprimante"),
    ("Printer resolution", "Résolution de l'imprimante"),
    ("Printer status", "État de l'imprimante"),
    ("Printing terms", "Termes d'impression"),
    (
        "Prints a ruler label with a 1 mm border so you can measure the offset",
        "Imprime une étiquette-règle avec une bordure de 1 mm pour mesurer le décalage",
    ),
    ("Properties", "Propriétés"),
    ("Properties panel", "Panneau des propriétés"),
    (
        "Put ${column} placeholders in text, barcode, and QR content. Each row of your spreadsheet becomes one label.",
        "Placez des champs ${column} dans le texte, le code-barres et le contenu QR. Chaque ligne de votre tableur devient une étiquette.",
    ),
    ("QR code content", "Contenu du code QR"),
    ("QR content", "Contenu QR"),
    ("Queue & diagnostics", "File et diagnostic"),
    ("Quit", "Quitter"),
    (
        "Raw ZPL: verify printer compatibility and loaded label size.",
        "ZPL brut : vérifiez la compatibilité de l'imprimante et la taille d'étiquette chargée.",
    ),
    ("Recent documents", "Documents récents"),
    ("Recent prints", "Impressions récentes"),
    ("Redo (Ctrl+Y)", "Rétablir (Ctrl+Y)"),
    ("Refresh printers", "Actualiser les imprimantes"),
    (
        "Remove this label from the import queue",
        "Retirer cette étiquette de la file d'importation",
    ),
    (
        "Requires a ZPL-compatible printer and raw CUPS queue.",
        "Nécessite une imprimante compatible ZPL et une file CUPS brute.",
    ),
    ("Reset offset", "Réinitialiser le décalage"),
    (
        "Reset the crop to use the entire original page",
        "Réinitialiser le recadrage pour utiliser toute la page d'origine",
    ),
    ("Reset to entire page", "Rétablir la page entière"),
    ("Right", "Droite"),
    ("Rotate", "Pivoter"),
    ("Rotation", "Rotation"),
    ("Save as…", "Enregistrer sous…"),
    ("Save changes?", "Enregistrer les modifications ?"),
    ("Save design (Ctrl+S)", "Enregistrer le modèle (Ctrl+S)"),
    (
        "Save your changes to keep them, or discard them to continue.",
        "Enregistrez vos modifications pour les conserver, ou abandonnez-les pour continuer.",
    ),
    (
        "Select an object on the canvas.",
        "Sélectionnez un objet sur le canevas.",
    ),
    (
        "Select label object",
        "Sélectionner un objet de l'étiquette",
    ),
    (
        "Select printer media in Print Center before printing.",
        "Choisissez le support de l'imprimante dans le Centre d'impression avant d'imprimer.",
    ),
    (
        "Set the canvas dimensions to the selected printer stock. Object sizes and positions are preserved; Ctrl+Z undoes this change.",
        "Règle les dimensions du canevas sur le support d'imprimante choisi. Les tailles et positions des objets sont conservées ; Ctrl+Z annule ce changement.",
    ),
    (
        "Set up your printer and check your next print run.",
        "Configurez votre imprimante et vérifiez votre prochaine impression.",
    ),
    (
        "Settings above are remembered for each printer. Use the offset if labels print slightly off-center.",
        "Les réglages ci-dessus sont mémorisés pour chaque imprimante. Utilisez le décalage si les étiquettes s'impriment légèrement décentrées.",
    ),
    (
        "Shape stroke width in millimeters",
        "Épaisseur du trait de la forme en millimètres",
    ),
    (
        "Shift-click to select multiple objects. Use Ctrl+C/V, Ctrl+D, Delete, Ctrl+Z/Y.",
        "Maj+clic pour sélectionner plusieurs objets. Utilisez Ctrl+C/V, Ctrl+D, Suppr, Ctrl+Z/Y.",
    ),
    ("Show grid", "Afficher la grille"),
    (
        "Show value below bars",
        "Afficher la valeur sous les barres",
    ),
    ("Snap to grid", "Aimanter à la grille"),
    (
        "Text · ${date} and ${serial} are dynamic",
        "Texte · ${date} et ${serial} sont dynamiques",
    ),
    ("Thermal label", "Étiquette thermique"),
    (
        "These dimensions control the output and stock preview. Match them to the printer media size above.",
        "Ces dimensions contrôlent la sortie et l'aperçu du support. Faites-les correspondre à la taille de support de l'imprimante ci-dessus.",
    ),
    (
        "This row cannot be previewed. Printing will report the problem.",
        "Cette ligne ne peut pas être prévisualisée. L'impression signalera le problème.",
    ),
    ("Undo (Ctrl+Z)", "Annuler (Ctrl+Z)"),
    (
        "Update the output width and height to match the selected printer stock",
        "Met à jour la largeur et la hauteur de sortie selon le support d'imprimante choisi",
    ),
    ("Vertical", "Vertical"),
    (
        "Vertical print offset in millimeters",
        "Décalage vertical d'impression en millimètres",
    ),
    ("View", "Affichage"),
    (
        "View the next label (Alt+Right)",
        "Afficher l'étiquette suivante (Alt+Right)",
    ),
    (
        "View the original document and adjust the crop",
        "Voir le document d'origine et ajuster le recadrage",
    ),
    (
        "View the previous label (Alt+Left)",
        "Afficher l'étiquette précédente (Alt+Left)",
    ),
    ("WORKSPACE", "ESPACE DE TRAVAIL"),
    ("Watch a folder", "Surveiller un dossier"),
    (
        "Watch for new labels",
        "Surveiller les nouvelles étiquettes",
    ),
    (
        "Your label has unsaved changes.",
        "Votre étiquette a des modifications non enregistrées.",
    ),
    ("Your label workspace", "Votre espace d'étiquettes"),
    ("Home", "Accueil"),
    ("Label Designer", "Concepteur d'étiquettes"),
    ("Import & Convert", "Importer et convertir"),
    (
        "Open your workspace and label templates",
        "Ouvrir votre espace de travail et les modèles d'étiquettes",
    ),
    (
        "Create and edit a custom label",
        "Créer et modifier une étiquette personnalisée",
    ),
    (
        "Import, crop, and prepare existing labels",
        "Importer, recadrer et préparer des étiquettes existantes",
    ),
    (
        "Configure printer, stock, and queue settings",
        "Configurer l'imprimante, le support et la file",
    ),
    ("Create a label", "Créer une étiquette"),
    (
        "Build something of your own",
        "Créez quelque chose de personnel",
    ),
    (
        "Add text, shapes, barcodes and QR codes to a precisely sized canvas.",
        "Ajoutez du texte, des formes, des codes-barres et des codes QR à un canevas aux dimensions précises.",
    ),
    ("Create new label", "Créer une nouvelle étiquette"),
    ("Import & convert", "Importer et convertir"),
    (
        "Get existing labels ready to print",
        "Préparez des étiquettes existantes pour l'impression",
    ),
    (
        "Open PDFs or images, remove instructions, review crops, then print in order.",
        "Ouvrez des PDF ou des images, retirez les instructions, vérifiez les recadrages, puis imprimez dans l'ordre.",
    ),
    ("Open existing labels", "Ouvrir des étiquettes existantes"),
    ("Project & source code", "Projet et code source"),
    (
        "Documentation, releases, and source",
        "Documentation, versions et code",
    ),
    ("Report an issue", "Signaler un problème"),
    (
        "Share a bug or suggest an improvement",
        "Signalez un bogue ou suggérez une amélioration",
    ),
    ("Created by", "Créé par"),
    (
        "Free to use, modify, and share",
        "Libre d'utilisation, de modification et de partage",
    ),
    ("Thermal labels", "Étiquettes thermiques"),
    ("Linux app", "Application Linux"),
    ("macOS app", "Application macOS"),
    ("Check for updates", "Rechercher les mises à jour"),
    (
        "Once a day, look on GitHub for a newer version of ThermalPrint",
        "Une fois par jour, chercher sur GitHub une version plus récente de ThermalPrint",
    ),
    (
        "Version {version} is available",
        "La version {version} est disponible",
    ),
    (
        "Open the download page for the new version",
        "Ouvrir la page de téléchargement de la nouvelle version",
    ),
    ("Open source", "Open source"),
    ("Version copied", "Version copiée"),
    (
        "Power tools for your desktop",
        "Des outils puissants pour votre bureau",
    ),
    (
        "Battery health for GNOME",
        "Santé de la batterie pour GNOME",
    ),
    ("Version", "Version"),
    ("Preparing", "Préparation"),
    (
        "Wait for the current operation to finish.",
        "Attendez la fin de l'opération en cours.",
    ),
    ("Add a label", "Ajouter une étiquette"),
    (
        "Import a PDF or image to start preparing a print.",
        "Importez un PDF ou une image pour commencer à préparer une impression.",
    ),
    ("Adjust the layout", "Ajuster la mise en page"),
    (
        "The label would be clipped. Use Fit within paper or change the output dimensions.",
        "L'étiquette serait coupée. Utilisez « Adapter au papier » ou modifiez les dimensions de sortie.",
    ),
    ("Review the crop", "Vérifier le recadrage"),
    (
        "Check the original crop and barcode edges, then confirm the review in Extract.",
        "Vérifiez le recadrage d'origine et les bords du code-barres, puis confirmez la vérification dans Extraire.",
    ),
    ("Preparing preview", "Préparation de l'aperçu"),
    (
        "The label preview is being generated.",
        "L'aperçu de l'étiquette est en cours de génération.",
    ),
    ("Choose a printer", "Choisissez une imprimante"),
    (
        "Select an available printer before printing. You can still export a prepared label.",
        "Sélectionnez une imprimante disponible avant d'imprimer. Vous pouvez toujours exporter une étiquette préparée.",
    ),
    ("Choose printer media", "Choisissez le support d'impression"),
    (
        "Select a supported media size that matches the loaded labels.",
        "Sélectionnez une taille de support compatible correspondant aux étiquettes chargées.",
    ),
    (
        "Label size differs from printer media",
        "La taille de l'étiquette diffère du support de l'imprimante",
    ),
    ("Ready to submit", "Prêt à envoyer"),
    ("Printer configured", "Imprimante configurée"),
    ("Verify the loaded stock", "Vérifiez le support chargé"),
    (
        "The driver does not report dimensions for this media. Check that the loaded labels match the output size.",
        "Le pilote ne signale pas les dimensions de ce support. Vérifiez que les étiquettes chargées correspondent à la taille de sortie.",
    ),
    (
        "Crop reviewed and output prepared. Check the loaded stock before printing.",
        "Recadrage vérifié et sortie préparée. Vérifiez le support chargé avant d'imprimer.",
    ),
    (
        "Media matches the output dimensions. Import or design a label to print.",
        "Le support correspond aux dimensions de sortie. Importez ou concevez une étiquette à imprimer.",
    ),
    ("Blank custom", "Vierge"),
    ("Shipping 4 × 6", "Expédition 4 × 6"),
    ("Return address", "Adresse de retour"),
    ("Product barcode", "Code-barres produit"),
    ("Inventory", "Inventaire"),
    ("QR code", "Code QR"),
    ("Asset tracking", "Suivi des équipements"),
    ("Shelf", "Étagère"),
    ("Price tag", "Étiquette de prix"),
    ("Name label", "Étiquette de nom"),
    ("Fragile", "Fragile"),
    ("Help", "Aide"),
    ("Help & Manual", "Aide et manuel"),
    ("Tray icon restored", "Icône de notification rétablie"),
    (
        "Open the user manual in your browser (F1)",
        "Ouvre le manuel d'utilisation dans votre navigateur (F1)",
    ),
    ("Save as template…", "Enregistrer comme modèle…"),
    (
        "Keep this design in your Templates menu, named after the label",
        "Garde ce modèle dans ton menu Modèles, avec le nom de l'étiquette",
    ),
    ("Smart guides", "Repères intelligents"),
    (
        "Snap to other objects' edges and centers while dragging",
        "S'aimante aux bords et centres des autres objets pendant le déplacement",
    ),
    ("Show printable area", "Afficher la zone imprimable"),
    (
        "Shade the border your printer cannot print on",
        "Grise la bordure que ton imprimante ne peut pas imprimer",
    ),
    (
        "These objects reach into the printer's unprintable border and may be cut off:",
        "Ces objets touchent la bordure non imprimable de l'imprimante et peuvent être coupés :",
    ),
    ("Your templates", "Tes modèles"),
    ("Remove this template", "Retirer ce modèle"),
    ("Grid size", "Taille de la grille"),
    (
        "Grid size in millimeters",
        "Taille de la grille en millimètres",
    ),
    ("Align", "Aligner"),
    ("Distribute evenly", "Répartir uniformément"),
    ("Center on label", "Centrer sur l'étiquette"),
    ("Lock all", "Tout verrouiller"),
    ("Unlock all", "Tout déverrouiller"),
    ("Rotate 90°", "Pivoter de 90°"),
    (
        "Turn the object a quarter turn clockwise",
        "Fait pivoter l'objet d'un quart de tour vers la droite",
    ),
    ("Flip horizontally", "Retourner horizontalement"),
    ("Flip vertically", "Retourner verticalement"),
    ("Lock position and size", "Verrouiller position et taille"),
    ("Italic", "Italique"),
    ("Inverse", "Inversé"),
    (
        "White letters on a black box",
        "Lettres blanches sur un cadre noir",
    ),
    ("Wrap long lines", "Retour à la ligne automatique"),
    ("Shrink to fit the box", "Réduire pour tenir dans le cadre"),
    ("Line spacing", "Interligne"),
    ("Line spacing multiplier", "Multiplicateur d'interligne"),
    ("Text size", "Taille du texte"),
    (
        "Readable text size in points",
        "Taille du texte lisible en points",
    ),
    ("Text above the bars", "Texte au-dessus des barres"),
    (
        "QR error correction level",
        "Niveau de correction d'erreurs du QR",
    ),
    ("Contrast", "Contraste"),
    (
        "Image contrast in percent",
        "Contraste de l'image en pourcentage",
    ),
    ("Cut-off", "Seuil"),
    (
        "Pixels darker than this print black",
        "Les pixels plus sombres que ceci s'impriment en noir",
    ),
    ("Invert black and white", "Inverser noir et blanc"),
    (
        "Reset image adjustments",
        "Réinitialiser les réglages de l'image",
    ),
    (
        "Spacing of the guide grid. Snapping moves in steps of a fifth of it.",
        "Espacement de la grille. L'aimantation avance par pas d'un cinquième.",
    ),
    (
        "A locked object cannot be moved, resized, rotated, or deleted from the canvas",
        "Un objet verrouillé ne peut pas être déplacé, redimensionné, pivoté ni supprimé depuis le canevas",
    ),
    (
        "Break lines at spaces so they fit the box width",
        "Coupe les lignes aux espaces pour qu'elles tiennent dans la largeur du cadre",
    ),
    (
        "Make the text smaller until all of it fits inside the box",
        "Réduit le texte jusqu'à ce qu'il tienne entièrement dans le cadre",
    ),
    (
        "More error correction survives more damage but makes a denser code",
        "Plus de correction d'erreurs résiste à plus de dégâts mais donne un code plus dense",
    ),
    (
        "How the image is reduced to black and white",
        "Comment l'image est réduite en noir et blanc",
    ),
    ("Align left", "Aligner à gauche"),
    ("Align center", "Aligner au centre"),
    ("Align right", "Aligner à droite"),
    ("Align top", "Aligner en haut"),
    ("Align middle", "Aligner au milieu"),
    ("Align bottom", "Aligner en bas"),
    ("Distribute horizontally", "Répartir horizontalement"),
    ("Distribute vertically", "Répartir verticalement"),
    (
        "Center horizontally on label",
        "Centrer horizontalement sur l'étiquette",
    ),
    (
        "Center vertically on label",
        "Centrer verticalement sur l'étiquette",
    ),
    (
        "Lock all selected objects",
        "Verrouille tous les objets sélectionnés",
    ),
    (
        "Unlock all selected objects",
        "Déverrouille tous les objets sélectionnés",
    ),
    (
        "Return the image mode, contrast, and cut-off to their defaults",
        "Remet le mode d'image, le contraste et le seuil à leurs valeurs par défaut",
    ),
    ("Website", "Site web"),
    ("Wi-Fi", "Wi-Fi"),
    ("Contact card", "Carte de contact"),
    ("Email", "E-mail"),
    ("Phone number", "Numéro de téléphone"),
    ("Build the content", "Créer le contenu"),
    ("Kind of QR content", "Type de contenu QR"),
    ("Web address", "Adresse web"),
    ("Network name", "Nom du réseau"),
    ("Password", "Mot de passe"),
    ("WPA / WPA2", "WPA / WPA2"),
    ("WEP", "WEP"),
    ("No password", "Sans mot de passe"),
    ("Hidden network", "Réseau masqué"),
    ("Name", "Nom"),
    ("Organization", "Organisation"),
    ("Phone", "Téléphone"),
    ("Email address", "Adresse e-mail"),
    ("Address", "Adresse"),
    ("Subject", "Objet"),
    ("Message", "Message"),
    ("Use this content", "Utiliser ce contenu"),
    (
        "Replace the QR content with what you entered",
        "Remplace le contenu du QR par ce que tu as saisi",
    ),
    (
        "Unsaved changes from your last session were found:",
        "Des modifications non enregistrées de ta dernière session ont été trouvées :",
    ),
    ("Restore", "Restaurer"),
    (
        "Reopen the design from your last session as an unsaved copy",
        "Rouvre le modèle de ta dernière session comme copie non enregistrée",
    ),
    ("Delete the recovered copy", "Supprime la copie récupérée"),
    ("Template gallery", "Galerie de modèles"),
    ("Search", "Rechercher"),
    ("Search templates", "Rechercher des modèles"),
    (
        "Nothing saved yet. Use File → Save as template… to add one.",
        "Rien d'enregistré pour l'instant. Utilise Fichier → Enregistrer comme modèle… pour en ajouter un.",
    ),
    ("Print on a sheet", "Imprimer sur une feuille"),
    ("Paper", "Papier"),
    ("Resolution", "Résolution"),
    ("Columns", "Colonnes"),
    ("Rows", "Lignes"),
    ("Page margin", "Marge de page"),
    ("Page margin in millimeters", "Marge de page en millimètres"),
    ("How many labels", "Combien d'étiquettes"),
    ("Number of labels", "Nombre d'étiquettes"),
    ("Fit as many as possible", "Autant que possible"),
    (
        "Choose the most columns and rows of this label size that fit the page",
        "Choisit le plus de colonnes et de lignes de cette taille d'étiquette qui tiennent sur la page",
    ),
    (
        "The selected printer does not list this paper. You can still save a PDF.",
        "L'imprimante sélectionnée ne propose pas ce papier. Tu peux quand même enregistrer un PDF.",
    ),
    ("Save as PDF", "Enregistrer en PDF"),
    (
        "Save the sheet as a PDF file",
        "Enregistre la feuille en fichier PDF",
    ),
    ("Print sheet", "Imprimer la feuille"),
    (
        "Send the sheet to the selected printer",
        "Envoie la feuille à l'imprimante sélectionnée",
    ),
    ("labels per page", "étiquettes par page"),
    ("page", "page"),
    ("pages", "pages"),
    ("Print a number range", "Imprimer une plage de numéros"),
    (
        "Put ${serial} in text, barcode, or QR content. Use ${serial:4} for numbers padded with zeros, like 0007. Add a prefix by typing it before the number, for example INV-${serial:4}.",
        "Mets ${serial} dans le texte, le code-barres ou le contenu QR. Utilise ${serial:4} pour des numéros complétés par des zéros, comme 0007. Ajoute un préfixe en l'écrivant avant le numéro, par exemple INV-${serial:4}.",
    ),
    ("First number", "Premier numéro"),
    ("Step", "Pas"),
    ("Step between numbers", "Pas entre les numéros"),
    ("Serials", "Numéros"),
    (
        "This design has no ${serial} yet, so every label would be the same.",
        "Ce modèle ne contient pas encore ${serial}, donc toutes les étiquettes seraient identiques.",
    ),
    ("Print labels:", "Imprimer les étiquettes :"),
    (
        "Every label is checked first; nothing prints if one has a problem.",
        "Chaque étiquette est vérifiée d'abord ; rien n'est imprimé si l'une a un problème.",
    ),
    ("Template gallery…", "Galerie de modèles…"),
    (
        "Browse the built-in templates and your own with previews",
        "Parcours les modèles intégrés et les tiens avec aperçus",
    ),
    ("Print on a sheet…", "Imprimer sur une feuille…"),
    ("Print a number range…", "Imprimer une plage de numéros…"),
    (
        "Print labels numbered by ${serial} with a start, step, and count",
        "Imprime des étiquettes numérotées avec ${serial} selon un début, un pas et un nombre",
    ),
    ("Address book", "Carnet d'adresses"),
    (
        "Nothing saved yet. Select a text object and choose Save to address book.",
        "Rien d'enregistré pour l'instant. Sélectionne un texte et choisis Enregistrer dans le carnet d'adresses.",
    ),
    ("Remove this address", "Retirer cette adresse"),
    ("Symbols", "Symboles"),
    ("Your logos", "Tes logos"),
    ("Remove this logo", "Retirer ce logo"),
    ("Symbols and logos", "Symboles et logos"),
    (
        "Auto-length (continuous roll)",
        "Longueur automatique (rouleau continu)",
    ),
    (
        "Print only as long as the content needs, plus a bottom margin. Use it with continuous label rolls.",
        "N'imprime que la longueur nécessaire au contenu, plus une marge basse. À utiliser avec des rouleaux continus.",
    ),
    ("Bottom margin", "Marge basse"),
    ("Bottom margin in millimeters", "Marge basse en millimètres"),
    ("Printed length", "Longueur imprimée"),
    (
        "Save to address book",
        "Enregistrer dans le carnet d'adresses",
    ),
    (
        "Keep this text, named after its first line, in your address book",
        "Garde ce texte, nommé d'après sa première ligne, dans ton carnet d'adresses",
    ),
    ("Font", "Police"),
    (
        "This font is not installed on this computer, so the built-in font is used.",
        "Cette police n'est pas installée sur cet ordinateur, la police intégrée est donc utilisée.",
    ),
    (
        "Add a font from a .ttf or .otf file",
        "Ajoute une police depuis un fichier .ttf ou .otf",
    ),
    ("Save as logo", "Enregistrer comme logo"),
    (
        "Keep this image under Symbols and logos so you can add it to any label",
        "Garde cette image sous Symboles et logos pour l'ajouter à n'importe quelle étiquette",
    ),
    ("Prints as", "S'imprime comme"),
    ("SSCC helper", "Aide SSCC"),
    (
        "An SSCC numbers one pallet or parcel: extension digit, your GS1 company prefix, and a serial reference. The check digit is added for you.",
        "Un SSCC numérote une palette ou un colis : chiffre d'extension, ton préfixe d'entreprise GS1 et une référence de série. Le chiffre de contrôle est ajouté pour toi.",
    ),
    ("Extension digit", "Chiffre d'extension"),
    ("Company prefix", "Préfixe d'entreprise"),
    ("Serial reference", "Référence de série"),
    ("Use this SSCC", "Utiliser ce SSCC"),
    (
        "Replace the barcode content with (00) and the SSCC",
        "Remplace le contenu du code-barres par (00) et le SSCC",
    ),
    (
        "The logistics barcode for pallets and cartons. Type GS1 data such as (01)09506000134352(10)LOT7.",
        "Le code-barres logistique pour palettes et cartons. Saisis des données GS1 comme (01)09506000134352(10)LOT7.",
    ),
    (
        "A small square symbol for GS1 data such as (01)09506000134352(10)LOT7. Put a batch or serial last.",
        "Un petit symbole carré pour des données GS1 comme (01)09506000134352(10)LOT7. Mets le lot ou le numéro de série en dernier.",
    ),
    ("Rotate 90° when printing", "Pivoter de 90° à l'impression"),
    (
        "For wide content: design the label turned on its side so the text reads straight, and it is rotated 90° when it prints, to fit the label stock as loaded.",
        "Pour un contenu large : concevez l'étiquette tournée sur le côté pour lire le texte droit ; à l'impression, elle pivote de 90° pour tenir sur les étiquettes telles qu'elles sont chargées.",
    ),
    (
        "Rotated 90° counterclockwise to print on",
        "Pivotée de 90° dans le sens antihoraire pour imprimer sur",
    ),
    (
        "Rotated 90° clockwise to print on",
        "Pivotée de 90° dans le sens horaire pour imprimer sur",
    ),
    ("Rotate the other way", "Pivoter dans l'autre sens"),
    (
        "Which way the design faces on the printed label. Check “As printed” beside the canvas.",
        "Dans quel sens le design apparaît sur l'étiquette imprimée. Vérifiez « Imprimée » à côté du canevas.",
    ),
    (
        "Not available with rotated printing.",
        "Indisponible avec l'impression pivotée.",
    ),
    ("Rotated printing.", "Impression pivotée."),
    (
        "You are designing the label on its side. When it prints, it is rotated 90° counterclockwise to fit",
        "Vous concevez l'étiquette sur le côté. À l'impression, elle pivote de 90° dans le sens antihoraire pour tenir sur",
    ),
    (
        "You are designing the label on its side. When it prints, it is rotated 90° clockwise to fit",
        "Vous concevez l'étiquette sur le côté. À l'impression, elle pivote de 90° dans le sens horaire pour tenir sur",
    ),
    (
        "See “As printed” in the corner.",
        "Voir « Imprimée » dans le coin.",
    ),
    ("As printed", "Imprimée"),
    (
        "Rotated printing: Print rotates it 90° to fit",
        "Impression pivotée : Imprimer la fait pivoter de 90° pour tenir sur",
    ),
    ("Default (DejaVu Sans)", "Par défaut (DejaVu Sans)"),
    (
        "Built in · prints the same everywhere",
        "Intégrées · s'impriment pareil partout",
    ),
    ("Your fonts", "Vos polices"),
    ("On this computer", "Sur cet ordinateur"),
    ("Search fonts", "Rechercher des polices"),
    ("No fonts match.", "Aucune police ne correspond."),
    (
        "This font has no bold style. Choose a bold font instead.",
        "Cette police n'a pas de style gras. Choisissez plutôt une police grasse.",
    ),
    (
        "Another computer needs this font installed to print the label the same way.",
        "Un autre ordinateur doit avoir cette police installée pour imprimer l'étiquette à l'identique.",
    ),
    (
        "Condensed (Noto Sans Condensed)",
        "Étroite (Noto Sans Condensed)",
    ),
    (
        "Monospace (DejaVu Sans Mono)",
        "Chasse fixe (DejaVu Sans Mono)",
    ),
    ("Serif (DejaVu Serif)", "À empattements (DejaVu Serif)"),
    (
        "Headline (Noto Sans Display ExtraCondensed Black)",
        "Titre (Noto Sans Display ExtraCondensed Black)",
    ),
    ("Rounded (Varela Round)", "Arrondie (Varela Round)"),
    ("Choose a font", "Choisir une police"),
    // Label footer
    ("Label footer", "Pied d'étiquette"),
    (
        "The footer QR code was left out because there is not enough blank space at the bottom of this label for it. The message still prints.",
        "Le code QR du pied a été omis car il n'y a pas assez d'espace libre en bas de cette étiquette. Le message s'imprime quand même.",
    ),
    ("Print a footer message", "Imprimer un message de pied"),
    ("Footer message", "Message de pied"),
    ("QR code link or text", "Lien ou texte du code QR"),
    ("Footer QR code content", "Contenu du code QR du pied"),
    (
        "Enter a message to print the footer. The QR code prints only with a message.",
        "Saisissez un message pour imprimer le pied. Le code QR ne s'imprime qu'avec un message.",
    ),
    (
        "Scan a test print with your phone before printing a batch.",
        "Scannez une impression d'essai avec votre téléphone avant d'imprimer un lot.",
    ),
    ("Reset footer", "Réinitialiser le pied"),
    (
        "The QR text is too long to encode. Shorten it.",
        "Le texte du QR est trop long pour être encodé. Raccourcissez-le.",
    ),
    (
        "The footer QR code was left out because it would be large on this short label. The message still prints.",
        "Le code QR du pied a été omis car il serait grand sur cette étiquette courte. Le message s'imprime quand même.",
    ),
    // 0.15.0: designer footer, overlap warning, symbols
    (
        "Add a QR code before the message",
        "Ajouter un code QR avant le message",
    ),
    (
        "Turn the footer off and restore the default message, QR code link, and alignment",
        "Désactiver le pied et rétablir le message, le lien du code QR et l'alignement par défaut",
    ),
    (
        "The footer was left out: part of the design is in the blank space it needs at the bottom of the label. Move objects up, choose another alignment, or turn the footer off. The label size is unchanged.",
        "Le pied a été omis : une partie du design occupe l'espace vide dont il a besoin en bas de l'étiquette. Remontez des objets, choisissez un autre alignement ou désactivez le pied. La taille de l'étiquette ne change pas.",
    ),
    (
        "The footer was left out: the label is too small for it inside the printable area.",
        "Le pied a été omis : l'étiquette est trop petite pour lui dans la zone imprimable.",
    ),
    (
        "Adds a small message, and if you like a QR code, along the bottom of labels you design here when you print them. Imported shipping labels never get a footer.",
        "Ajoute un petit message et, si vous le souhaitez, un code QR en bas des étiquettes conçues ici lorsque vous les imprimez. Les étiquettes d'expédition importées n'ont jamais de pied.",
    ),
    (
        "Choose where the whole footer sits along the bottom edge. Pick a side where your design leaves blank space.",
        "Choisissez où se place tout le pied le long du bord inférieur. Prenez un côté où votre design laisse de l'espace vide.",
    ),
    (
        "The label size and printable area never change. If that spot is not blank or is outside the printable area, the QR code, or the whole footer, is left out and a note says why. Exports do not include the footer.",
        "La taille de l'étiquette et la zone imprimable ne changent jamais. Si cet endroit n'est pas vide ou sort de la zone imprimable, le code QR, ou tout le pied, est omis et une note en explique la raison. Les exports n'incluent pas le pied.",
    ),
    (
        "Put the whole footer, QR code included, at the bottom-left",
        "Placer tout le pied, code QR compris, en bas à gauche",
    ),
    (
        "Put the whole footer, QR code included, at the bottom center",
        "Placer tout le pied, code QR compris, en bas au centre",
    ),
    (
        "Put the whole footer, QR code included, at the bottom-right",
        "Placer tout le pied, code QR compris, en bas à droite",
    ),
    (
        "The footer fits: the canvas shows it where it will print.",
        "Le pied tient : le canevas le montre là où il sera imprimé.",
    ),
    ("Footer", "Pied"),
    (
        "Show the label footer settings in the properties panel",
        "Afficher les réglages du pied d'étiquette dans le panneau des propriétés",
    ),
    (
        "Print is off while a barcode or QR code overlaps another object. Move or resize them so they no longer touch, and Print turns back on.",
        "L'impression est désactivée tant qu'un code-barres ou un code QR chevauche un autre objet. Déplacez-les ou redimensionnez-les pour qu'ils ne se touchent plus, et l'impression se réactive.",
    ),
    (
        "Overlap: these codes touch another object, so Print is off until they are apart. Move or resize them:",
        "Chevauchement : ces codes touchent un autre objet, l'impression est donc désactivée jusqu'à ce qu'ils soient séparés. Déplacez-les ou redimensionnez-les :",
    ),
    ("This side up", "Haut"),
    ("Keep dry", "Craint l'humidité"),
    ("Recycling", "Recyclage"),
    ("Hazard", "Danger"),
    ("Do not stack", "Ne pas empiler"),
    ("Keep cool", "Conserver au frais"),
    ("Keep out of sunlight", "Protéger du soleil"),
    ("Package", "Colis"),
    // Interface reorganization
    (
        "Check every barcode and QR code for content, size, clear space, overlap, and clipping",
        "Vérifier le contenu, la taille, la zone de silence, les chevauchements et les coupures de chaque code-barres et code QR",
    ),
    (
        "Choose a printer on the Printer tab first. Stock profiles belong to a printer.",
        "Choisissez d'abord une imprimante dans l'onglet Imprimante. Les profils d'étiquettes appartiennent à une imprimante.",
    ),
    ("Compact layout", "Affichage compact"),
    ("Hide other notes", "Masquer les autres notes"),
    ("Label footer…", "Pied d'étiquette…"),
    ("Label footer (on)…", "Pied d'étiquette (activé)…"),
    (
        "Labels you print are listed here, so you can open or reprint them.",
        "Les étiquettes imprimées apparaissent ici pour que vous puissiez les ouvrir ou les réimprimer.",
    ),
    ("More notes", "Plus de notes"),
    (
        "Tighter spacing, so more fits on a small screen",
        "Espacement réduit pour en afficher davantage sur un petit écran",
    ),
    ("Zoom to 100%", "Zoom à 100 %"),
    ("Printer", "Imprimante"),
    ("Automation", "Automatisation"),
    (
        "Place copies of this label on one page of any paper size your printer supports, for an office printer or a sheet of sticky labels. ${serial} counts up from one label to the next.",
        "Place des copies de cette étiquette sur une page de n’importe quel format pris en charge par votre imprimante, pour une imprimante de bureau ou une planche d’étiquettes adhésives. ${serial} augmente d’une étiquette à la suivante.",
    ),
    ("Printer paper size", "Format de papier de l’imprimante"),
    ("Custom size", "Format personnalisé"),
    (
        "Place several labels on one page of any paper size",
        "Placer plusieurs étiquettes sur une page de n’importe quel format",
    ),
    (
        "Choose the paper or labels loaded in the printer. Custom uses the output dimensions.",
        "Choisissez le papier ou les étiquettes chargés dans l’imprimante. Personnalisé utilise les dimensions de sortie.",
    ),
    (
        "Choose a printer and paper size, check alignment, and save it all as a stock profile you can load later.",
        "Choisissez une imprimante et un format de papier, vérifiez l’alignement et enregistrez le tout comme profil à recharger plus tard.",
    ),
    ("Use the paper size", "Utiliser le format du papier"),
    ("Choose printer", "Choisir l’imprimante"),
    ("Looking for printers…", "Recherche des imprimantes…"),
    (
        "No printers found. Add a printer in your system settings, then refresh.",
        "Aucune imprimante trouvée. Ajoutez-en une dans les réglages du système, puis actualisez.",
    ),
    (
        "Choose a printer first.",
        "Choisissez d’abord une imprimante.",
    ),
    ("Paper or label size", "Format du papier ou de l’étiquette"),
    ("Custom dimensions", "Dimensions personnalisées"),
    (
        "This printer does not list its paper sizes. Configure them in its driver.",
        "Cette imprimante n’indique pas ses formats de papier. Configurez-les dans son pilote.",
    ),
    ("Saves:", "Enregistre :"),
    (
        "For example: 4 × 6 shipping labels",
        "Par exemple : étiquettes d’expédition 4 × 6",
    ),
    ("Replace stock profile", "Remplacer le profil de support"),
    ("Stock profile saved", "Profil de support enregistré"),
    (
        "A profile with this name already exists for this printer. Saving replaces it.",
        "Un profil portant ce nom existe déjà pour cette imprimante. L’enregistrer le remplace.",
    ),
    (
        "You have reached the limit of saved stock profiles. Delete one to add another.",
        "Vous avez atteint la limite de profils enregistrés. Supprimez-en un pour en ajouter un autre.",
    ),
    (
        "A stock profile remembers a printer with its paper size, resolution, and alignment. Load one to switch to all of it at once.",
        "Un profil de support mémorise une imprimante avec son format de papier, sa résolution et son alignement. Chargez-en un pour tout changer d’un coup.",
    ),
    (
        "No saved stock yet. Set up the printer and paper, then save them below.",
        "Aucun support enregistré. Configurez l’imprimante et le papier, puis enregistrez-les ci-dessous.",
    ),
    ("Load", "Charger"),
    (
        "This printer is not connected",
        "Cette imprimante n’est pas connectée",
    ),
    ("Delete stock profile?", "Supprimer le profil de support ?"),
    ("Stock profile deleted", "Profil de support supprimé"),
    (
        "Choose the printer you will print on.",
        "Choisissez l’imprimante sur laquelle vous allez imprimer.",
    ),
    (
        "Choose the size loaded in the printer. Label printers list their label sizes; office printers list every paper size they support, such as Letter, Legal, or A4.",
        "Choisissez le format chargé dans l’imprimante. Les imprimantes d’étiquettes listent leurs formats d’étiquettes ; les imprimantes de bureau, tous les formats de papier pris en charge, comme Letter, Legal ou A4.",
    ),
    (
        "Optional. Print one test page and compare its 1 mm border to the edges. If it is off, move it with the offsets.",
        "Facultatif. Imprimez une page de test et comparez sa bordure de 1 mm aux bords. Si elle est décalée, corrigez-la avec les décalages.",
    ),
    (
        "Name this setup so you can switch back to it in one click from Label stock.",
        "Nommez cette configuration pour y revenir en un clic depuis Support d’étiquettes.",
    ),
    (
        "It is now the active profile. Switch profiles any time from Active profile at the top of Print Center.",
        "C’est maintenant le profil actif. Changez de profil à tout moment depuis Profil actif, en haut du Centre d’impression.",
    ),
    ("Finish", "Terminer"),
    ("Set up another", "En configurer un autre"),
    ("Active profile:", "Profil actif :"),
    ("Stock profile updated", "Profil de support mis à jour"),
    ("None", "Aucun"),
    (
        "Changed since it was loaded",
        "Modifié depuis son chargement",
    ),
    ("Update profile", "Mettre à jour le profil"),
    ("Active", "Actif"),
    (
        "Save the current printer, paper, resolution, and alignment into this profile",
        "Enregistrer l’imprimante, le papier, la résolution et l’alignement actuels dans ce profil",
    ),
    (
        "Changed since it was loaded. Update profile saves the changes.",
        "Modifié depuis son chargement. Mettre à jour le profil enregistre les modifications.",
    ),
    ("Saved and active:", "Enregistré et actif :"),
    (
        "Save the current setup as a new profile",
        "Enregistrer la configuration actuelle comme nouveau profil",
    ),
    ("Unsaved", "Non enregistré"),
    ("rotated printing", "impression pivotée"),
    ("{count} objects", "{count} objets"),
    ("1 copy", "1 copie"),
    ("{count} copies", "{count} copies"),
    (
        "Printer media: {media}",
        "Support de l’imprimante : {media}",
    ),
    ("Not selected", "Non sélectionné"),
    (
        "Custom — matches output",
        "Personnalisé — correspond à la sortie",
    ),
    (
        "{count} imported labels queued",
        "{count} étiquettes importées en file d’attente",
    ),
    (
        "Print queue · {count} labels",
        "File d’impression · {count} étiquettes",
    ),
    ("Label {n} of {total}", "Étiquette {n} sur {total}"),
    ("Queued labels", "Étiquettes en file d’attente"),
    (
        "Print all {count} labels in order",
        "Imprimer les {count} étiquettes dans l’ordre",
    ),
    ("Recently opened", "Ouverts récemment"),
    ("of {total}", "sur {total}"),
    (
        "Advanced layout & resolution",
        "Mise en page et résolution avancées",
    ),
    (
        "Demo workspace · All sample labels are fictional",
        "Espace de démonstration · Toutes les étiquettes d’exemple sont fictives",
    ),
    ("Automatic", "Automatique"),
    ("Manual", "Manuel"),
    ("Full page", "Page entière"),
    ("Preview", "Aperçu"),
    ("01  EXTRACT", "01  EXTRAIRE"),
    ("02  PAPER & LAYOUT", "02  PAPIER ET MISE EN PAGE"),
    ("03  PRINT & EXPORT", "03  IMPRIMER ET EXPORTER"),
    (
        "Automatically detect the label region",
        "Détecter automatiquement la zone de l’étiquette",
    ),
    (
        "Manually adjust the crop on the original document",
        "Ajuster manuellement le recadrage sur le document d’origine",
    ),
    (
        "Use the entire page without cropping",
        "Utiliser la page entière sans recadrage",
    ),
    (
        "Paper boundary · Final output uses the full-resolution render",
        "Limite du papier · La sortie finale utilise le rendu en pleine résolution",
    ),
    (
        "Original document · Green boundary is the crop · Crop before rotating",
        "Document d’origine · Le cadre vert est le recadrage · Recadrez avant de pivoter",
    ),
    (
        "Likely thermal label printer",
        "Probablement une imprimante thermique d’étiquettes",
    ),
    (
        "Likely label printer · check media",
        "Probablement une imprimante d’étiquettes · vérifiez le support",
    ),
    (
        "Supports label-sized media · verify printer type",
        "Prend en charge les formats d’étiquette · vérifiez le type d’imprimante",
    ),
    (
        "Printer type unknown · check its driver and paper",
        "Type d’imprimante inconnu · vérifiez son pilote et le papier",
    ),
    (
        "Margins & image enhancement",
        "Marges et amélioration de l’image",
    ),
    (
        "Print through the printer driver",
        "Imprimer via le pilote de l'imprimante",
    ),
    (
        "Recommended. The printer's driver handles the label size and printing.",
        "Recommandé. Le pilote de l'imprimante gère la taille de l'étiquette et l'impression.",
    ),
    ("Print using raw TSPL", "Imprimer en TSPL brut"),
    (
        "Raw TSPL: verify printer compatibility and loaded label size.",
        "TSPL brut : vérifiez la compatibilité de l'imprimante et la taille d'étiquette chargée.",
    ),
    (
        "For TSPL printers such as many 4 × 6 shipping printers. Requires a raw CUPS queue. The printer keeps its own gap calibration.",
        "Pour les imprimantes TSPL, comme de nombreuses imprimantes d'expédition 4 × 6. Nécessite une file CUPS brute. L'imprimante conserve son propre étalonnage d'espacement.",
    ),
    (
        "For TSPL printers such as many 4 × 6 shipping printers. Requires a printer that accepts RAW jobs. The printer keeps its own gap calibration.",
        "Pour les imprimantes TSPL, comme de nombreuses imprimantes d'expédition 4 × 6. Nécessite une imprimante qui accepte les travaux RAW. L'imprimante conserve son propre étalonnage d'espacement.",
    ),
    (
        "Sample design · editable text, barcode, and QR code",
        "Modèle d'exemple · texte, code-barres et code QR modifiables",
    ),
    // 0.20.0: status and error messages, printing terms, and sample labels
    (
        "Could not create the settings folder",
        "Impossible de créer le dossier des réglages",
    ),
    (
        "Could not save the address book",
        "Impossible d’enregistrer le carnet d’adresses",
    ),
    (
        "An address needs a name and some text",
        "Une adresse doit avoir un nom et du texte",
    ),
    (
        "The name can have {MAX_NAME} characters and the address {MAX_ADDRESS}",
        "Le nom peut contenir {MAX_NAME} caractères et l’adresse {MAX_ADDRESS}",
    ),
    (
        "The address book is full ({MAX_ENTRIES}). Remove an entry first",
        "Le carnet d’adresses est plein ({MAX_ENTRIES}). Supprimez d’abord une entrée",
    ),
    (
        "No settings folder is available",
        "Aucun dossier de réglages disponible",
    ),
    (
        "has several pages, so it was not printed automatically. Review it in the queue.",
        "comporte plusieurs pages et n’a donc pas été imprimé automatiquement. Vérifiez-le dans la file.",
    ),
    (
        "needs a review, so it was not printed automatically. Check the crop in the queue.",
        "doit être vérifié et n’a donc pas été imprimé automatiquement. Contrôlez le recadrage dans la file.",
    ),
    (
        "No application settings folder",
        "Aucun dossier de réglages de l’application",
    ),
    (
        "The desktop does not provide a status tray. Enable a StatusNotifier/AppIndicator extension.",
        "Le bureau ne propose pas de zone de notification. Activez une extension StatusNotifier/AppIndicator.",
    ),
    (
        "ThermalPrint · automatic printing off",
        "ThermalPrint · impression automatique désactivée",
    ),
    (
        "ThermalPrint · automatic printing paused",
        "ThermalPrint · impression automatique en pause",
    ),
    (
        "ThermalPrint · watching for labels",
        "ThermalPrint · en attente d’étiquettes",
    ),
    (
        "No desktop configuration folder",
        "Aucun dossier de configuration du bureau",
    ),
    (
        "Startup is disabled in Windows. Enable ThermalPrint in Settings → Apps → Startup.",
        "Le démarrage automatique est désactivé dans Windows. Activez ThermalPrint dans Paramètres → Applications → Démarrage.",
    ),
    (
        "Cannot open startup settings: {code}",
        "Impossible d’ouvrir les réglages de démarrage : {code}",
    ),
    (
        "Cannot update startup settings: {result}",
        "Impossible de modifier les réglages de démarrage : {result}",
    ),
    (
        "The file is larger than {value} MB",
        "Le fichier dépasse {value} Mo",
    ),
    (
        "Could not read the header row",
        "Impossible de lire la ligne d’en-tête",
    ),
    (
        "The first row must name the columns",
        "La première ligne doit nommer les colonnes",
    ),
    (
        "More than {MAX_COLUMNS} columns",
        "Plus de {MAX_COLUMNS} colonnes",
    ),
    (
        "Column {value} has no name",
        "La colonne {value} n’a pas de nom",
    ),
    (
        "Two columns are named \"{header}\"",
        "Deux colonnes s’appellent « {header} »",
    ),
    (
        "Could not read a data row",
        "Impossible de lire une ligne de données",
    ),
    (
        "More than {MAX_ROWS} rows. Split the file into smaller batches",
        "Plus de {MAX_ROWS} lignes. Divisez le fichier en lots plus petits",
    ),
    (
        "The file has a header but no data rows",
        "Le fichier a un en-tête mais aucune ligne de données",
    ),
    ("Row", "Ligne"),
    (
        "Invalid alignment-test geometry",
        "Géométrie du test d’alignement non valide",
    ),
    (
        "The alignment test is too large at {dpi} DPI. Choose a lower resolution",
        "Le test d’alignement est trop grand à {dpi} DPI. Choisissez une résolution plus basse",
    ),
    (
        "The printer's unprintable margins leave no room for an alignment pattern",
        "Les marges non imprimables de l’imprimante ne laissent pas de place pour un motif d’alignement",
    ),
    (
        "The printer's unprintable margins leave no room for the alignment cross",
        "Les marges non imprimables de l’imprimante ne laissent pas de place pour la croix d’alignement",
    ),
    ("Invalid line spacing", "Interligne non valide"),
    ("Invalid image contrast", "Contraste d’image non valide"),
    (
        "Invalid barcode text size",
        "Taille du texte du code-barres non valide",
    ),
    ("Invalid font name", "Nom de police non valide"),
    ("QR logo is too large", "Le logo du QR est trop volumineux"),
    ("Invalid QR logo size", "Taille du logo QR non valide"),
    ("Text", "Texte"),
    ("Barcode", "Code-barres"),
    ("Rectangle", "Rectangle"),
    ("Ellipse", "Ellipse"),
    ("Line", "Ligne"),
    ("Horizontal divider", "Séparateur horizontal"),
    ("Vertical divider", "Séparateur vertical"),
    ("Image", "Image"),
    ("Untitled label", "Étiquette sans titre"),
    (
        "Unsupported .thermalprint version {version}",
        "Version .thermalprint {version} non prise en charge",
    ),
    (
        "Design exceeds document limits",
        "Le modèle dépasse les limites du document",
    ),
    (
        "Invalid label dimensions",
        "Dimensions d’étiquette non valides",
    ),
    ("Invalid grid size", "Taille de grille non valide"),
    ("Invalid bottom margin", "Marge inférieure non valide"),
    ("Invalid design object", "Objet de modèle non valide"),
    ("Invalid text object", "Objet texte non valide"),
    (
        "Barcode data is too long",
        "Les données du code-barres sont trop longues",
    ),
    ("Invalid line width", "Épaisseur de trait non valide"),
    (
        "Embedded image exceeds the 9 MB limit",
        "L’image intégrée dépasse la limite de 9 Mo",
    ),
    (
        "Design file exceeds 16 MB",
        "Le fichier de modèle dépasse 16 Mo",
    ),
    (
        "CUSTOM SHIPPING LABEL · NOT POSTAGE",
        "EXPÉDITION PERSONNALISÉE · NON AFFRANCHI",
    ),
    (
        "FROM\nYour name\nStreet address\nCity, region ZIP",
        "EXPÉDITEUR\nVotre nom\nNuméro et rue\nCode postal et ville",
    ),
    (
        "SHIP TO\nRecipient name\nStreet address\nCity, region ZIP",
        "DESTINATAIRE\nNom du destinataire\nNuméro et rue\nCode postal et ville",
    ),
    (
        "Add your own reference or QR code. This label is not carrier postage.",
        "Ajoutez votre référence ou un code QR. Cette étiquette n’affranchit pas le colis.",
    ),
    (
        "Your name\nStreet address\nCity, region ZIP",
        "Votre nom\nNuméro et rue\nCode postal et ville",
    ),
    ("PRODUCT NAME", "NOM DU PRODUIT"),
    ("INVENTORY ITEM", "ARTICLE EN STOCK"),
    ("ASSET NAME", "NOM DE L’ÉQUIPEMENT"),
    ("AISLE A · BIN 01", "ALLÉE A · BAC 01"),
    ("$9.99", "9,99 €"),
    ("YOUR NAME", "VOTRE NOM"),
    ("CABLE A-01", "CÂBLE A-01"),
    ("PRODUCT", "PRODUIT"),
    (
        "FRAGILE\nHANDLE WITH CARE",
        "FRAGILE\nÀ MANIPULER AVEC SOIN",
    ),
    (
        "Barcode data is empty",
        "Les données du code-barres sont vides",
    ),
    (
        "Code 128 currently accepts printable ASCII",
        "Code 128 accepte actuellement l’ASCII imprimable",
    ),
    (
        "UPC-A requires 11 or 12 digits",
        "UPC-A exige 11 ou 12 chiffres",
    ),
    (
        "EAN-8 requires 7 digits, or 8 including the check digit",
        "EAN-8 exige 7 chiffres, ou 8 avec la clé de contrôle",
    ),
    (
        "ITF requires an even number of digits",
        "ITF exige un nombre pair de chiffres",
    ),
    (
        "Codabar must start and end with A, B, C, or D and use digits or - $ : / . + between",
        "Codabar doit commencer et finir par A, B, C ou D et n’utiliser entre les deux que des chiffres ou - $ : / . +",
    ),
    (
        "Data Matrix is a 2D symbol",
        "Data Matrix est un symbole 2D",
    ),
    (
        "Data Matrix data cannot be encoded: {e}",
        "Impossible d’encoder les données Data Matrix : {e}",
    ),
    (
        "Data Matrix is too small; enlarge the object or use shorter data",
        "Data Matrix est trop petit ; agrandissez l’objet ou raccourcissez les données",
    ),
    (
        "Barcode is too narrow at {dpi} DPI. Widen it or use a shorter value.",
        "Le code-barres est trop étroit à {dpi} DPI. Élargissez-le ou utilisez une valeur plus courte.",
    ),
    ("The image is larger than 9 MB", "L’image dépasse 9 Mo"),
    ("The image could not be read", "Impossible de lire l’image"),
    (
        "The logo is too detailed; use a simpler image",
        "Le logo est trop détaillé ; utilisez une image plus simple",
    ),
    (
        "QR data cannot be encoded",
        "Impossible d’encoder les données QR",
    ),
    (
        "QR code is too small; enlarge the object",
        "Le code QR est trop petit ; agrandissez l’objet",
    ),
    (
        "QR code is too small for a logo; enlarge the object or remove the logo",
        "Le code QR est trop petit pour un logo ; agrandissez l’objet ou retirez le logo",
    ),
    (
        "The QR logo could not be read",
        "Impossible de lire le logo du QR",
    ),
    ("Image exceeds 9 MB", "L’image excède 9 Mo"),
    (
        "Object exceeds render limit",
        "L’objet dépasse la limite de rendu",
    ),
    (
        "Rotated object exceeds render limit",
        "L’objet pivoté dépasse la limite de rendu",
    ),
    (
        "This design has no barcodes or QR codes.",
        "Ce modèle ne contient ni code-barres ni code QR.",
    ),
    (
        "A code or other object extends beyond the label. Move it inside the paper.",
        "Un code ou un autre objet dépasse de l’étiquette. Replacez-le sur le papier.",
    ),
    (
        "{count} code(s) passed content, size, and clear-space checks at {dpi} DPI. Check a physical print with your scanner.",
        "{count} code(s) ont réussi les contrôles de contenu, de taille et de zone libre à {dpi} DPI. Vérifiez une impression avec votre lecteur.",
    ),
    (
        "{value} #{id} overlaps another object. Move the objects apart to preserve the code and its clear space.",
        "{value} #{id} chevauche un autre objet. Écartez les objets pour préserver le code et sa zone libre.",
    ),
    (
        "Choose 203, 300, or 600 DPI",
        "Choisissez 203, 300 ou 600 DPI",
    ),
    (
        "The label is too large at {dpi} DPI. Choose a lower resolution",
        "L’étiquette est trop grande à {dpi} DPI. Choisissez une résolution plus basse",
    ),
    (
        "{value} #{id} extends past paper edge",
        "{value} #{id} dépasse du bord du papier",
    ),
    (
        "Create a label or choose a template",
        "Créez une étiquette ou choisissez un modèle",
    ),
    (
        "Label matched to the stock profile: {width} × {length} mm",
        "Étiquette ajustée au profil de support : {width} × {length} mm",
    ),
    (
        "Locked objects cannot be deleted. Unlock them first.",
        "Les objets verrouillés ne peuvent pas être supprimés. Déverrouillez-les d’abord.",
    ),
    ("Saved {value}", "{value} enregistré"),
    (
        "Save failed: {error}",
        "Échec de l’enregistrement : {error}",
    ),
    ("ThermalPrint design", "Modèle ThermalPrint"),
    ("Template replaced", "Modèle remplacé"),
    ("Saved as a template", "Enregistré comme modèle"),
    (
        "Could not save the template: {error}",
        "Impossible d’enregistrer le modèle : {error}",
    ),
    (
        "Could not open the template: {error}",
        "Impossible d’ouvrir le modèle : {error}",
    ),
    (
        "Design restored · save to keep it",
        "Modèle restauré · enregistrez-le pour le conserver",
    ),
    (
        "Template opened · save to keep your label",
        "Modèle ouvert · enregistrez pour conserver votre étiquette",
    ),
    (
        "Past label opened as a copy · save to keep it",
        "Ancienne étiquette ouverte en copie · enregistrez pour la conserver",
    ),
    ("Design opened", "Modèle ouvert"),
    (
        "Cannot open design: {error}",
        "Impossible d’ouvrir le modèle : {error}",
    ),
    (
        "Operation failed unexpectedly",
        "L’opération a échoué de façon inattendue",
    ),
    ("Exporting design…", "Exportation du modèle…"),
    ("Exported {value}", "{value} exporté"),
    (
        "Choose a printer in Print Center",
        "Choisissez une imprimante dans le Centre d’impression",
    ),
    ("Submitting design to CUPS…", "Envoi du modèle à CUPS…"),
    (
        "Submitting design to Windows…",
        "Envoi du modèle à Windows…",
    ),
    ("Template removed", "Modèle supprimé"),
    ("Preparing sheet…", "Préparation de la planche…"),
    (
        "Saved {count} sheet(s) as PDF",
        "{count} planche(s) enregistrée(s) en PDF",
    ),
    (
        "Stopped at sheet {value} of {count}: {e}",
        "Arrêt à la planche {value} sur {count} : {e}",
    ),
    (
        "Submitted {count} sheet(s). Use Job status to check the queue.",
        "{count} planche(s) envoyée(s). Utilisez État du travail pour vérifier la file.",
    ),
    (
        "Printing number range…",
        "Impression de la plage de numéros…",
    ),
    (
        "{file} · {count} rows · {count2} columns",
        "{file} · {count} lignes · {count2} colonnes",
    ),
    (
        "This design has no ${column} placeholders yet. Type them into a text, barcode, or QR object, for example ${Name}.",
        "Ce modèle n’a pas encore de champs ${column}. Saisissez-les dans un texte, un code-barres ou un QR, par exemple ${Name}.",
    ),
    (
        "The design uses ${{name}} but the file has no column with that name.",
        "Le modèle utilise ${{name}} mais le fichier n’a aucune colonne de ce nom.",
    ),
    (
        "Columns not used: {value}",
        "Colonnes non utilisées : {value}",
    ),
    ("of {count}", "sur {count}"),
    (
        "Print {count} labels{suffix}",
        "Imprimer {count} étiquettes{suffix}",
    ),
    (" × {copies} copies", " × {copies} copies"),
    ("Printing batch…", "Impression du lot…"),
    ("batch of", "lot de"),
    (
        "Nothing was printed. {value}",
        "Rien n’a été imprimé. {value}",
    ),
    (
        "Stopped at {noun} {index} of {total}: {error}",
        "Arrêt à : {noun} {index} sur {total} : {error}",
    ),
    (
        "Submitted {total} labels. Use Job status to check the queue.",
        "{total} étiquettes envoyées. Utilisez État du travail pour vérifier la file.",
    ),
    ("Design preview: {e}", "Aperçu du modèle : {e}"),
    ("PDF document", "Document PDF"),
    ("PNG image", "Image PNG"),
    ("SVG vector", "Vectoriel SVG"),
    ("ZPL label", "Étiquette ZPL"),
    ("TSPL label", "Étiquette TSPL"),
    (
        "Requires a ZPL-compatible printer that accepts RAW jobs.",
        "Nécessite une imprimante compatible ZPL qui accepte les travaux RAW.",
    ),
    (
        "This label is the printer stock turned on its side. Keep designing it this way and rotate it 90° when it prints. Ctrl+Z undoes this change.",
        "Cette étiquette correspond au support de l’imprimante tourné sur le côté. Continuez ainsi et pivotez-la de 90° à l’impression. Ctrl+Z annule ce changement.",
    ),
    (
        "Rotated printing: the label is rotated 90° when it prints",
        "Impression pivotée : l’étiquette est tournée de 90° à l’impression",
    ),
    (
        "Label matched to printer media: {width} × {height} mm",
        "Étiquette ajustée au support de l’imprimante : {width} × {height} mm",
    ),
    ("Address removed", "Adresse supprimée"),
    (
        "Saved {name} to the address book",
        "{name} enregistré dans le carnet d’adresses",
    ),
    (
        "Could not save the address: {error}",
        "Impossible d’enregistrer l’adresse : {error}",
    ),
    (
        "Could not read the logo: {error}",
        "Impossible de lire le logo : {error}",
    ),
    ("Logo removed", "Logo supprimé"),
    (
        "Logo added to the QR code · the code now uses High error correction",
        "Logo ajouté au code QR · il utilise maintenant la correction d’erreurs élevée",
    ),
    (
        "Could not use that logo: {error}",
        "Impossible d’utiliser ce logo : {error}",
    ),
    (
        "Saved to your logos · find it under Symbols and logos",
        "Enregistré dans vos logos · voir Symboles et logos",
    ),
    (
        "Could not save the logo: {error}",
        "Impossible d’enregistrer le logo : {error}",
    ),
    ("Your text", "Votre texte"),
    (
        "Name\nStreet address\nCity, region ZIP",
        "Nom\nNuméro et rue\nCode postal et ville",
    ),
    (
        "Image could not be read or exceeds 9 MB",
        "Image illisible ou supérieure à 9 Mo",
    ),
    ("Select an object", "Sélectionnez un objet"),
    ("{count} objects selected", "{count} objets sélectionnés"),
    ("Auto", "Auto"),
    ("Font {name} added", "Police {name} ajoutée"),
    ("Original", "Original"),
    ("Black and white", "Noir et blanc"),
    ("Dithered", "Tramé"),
    (
        "Draw the picture as it is and let the printer convert it",
        "Dessine l’image telle quelle et laisse l’imprimante la convertir",
    ),
    (
        "Every pixel becomes black or white. Good for logos and line art",
        "Chaque pixel devient noir ou blanc. Adapté aux logos et aux dessins au trait",
    ),
    (
        "Shading made of black dots. Good for photos",
        "Ombrage composé de points noirs. Adapté aux photos",
    ),
    (
        "Check digit {digit} is added when printed",
        "La clé de contrôle {digit} est ajoutée à l’impression",
    ),
    (
        "The check digit is correct",
        "La clé de contrôle est correcte",
    ),
    (
        "Wrong check digit: it should be {digit}",
        "Clé de contrôle erronée : elle devrait être {digit}",
    ),
    (
        "A compact barcode for letters, digits, and product references.",
        "Un code-barres compact pour les lettres, chiffres et références de produit.",
    ),
    (
        "A barcode for uppercase letters, digits, and a limited set of symbols.",
        "Un code-barres pour les majuscules, les chiffres et quelques symboles.",
    ),
    (
        "A denser alternative to Code 39 for letters, digits, and symbols.",
        "Une alternative plus dense au Code 39 pour les lettres, chiffres et symboles.",
    ),
    (
        "A short retail barcode for small packages. Enter 7 digits, or 8 with the check digit.",
        "Un code commercial court pour les petits emballages. Saisissez 7 chiffres, ou 8 avec la clé de contrôle.",
    ),
    (
        "Digits only, in pairs. Common on shipping cartons.",
        "Chiffres uniquement, par paires. Courant sur les cartons d’expédition.",
    ),
    (
        "Digits and a few symbols, framed by A–D. Used in libraries and blood banks.",
        "Chiffres et quelques symboles, encadrés par A–D. Utilisé dans les bibliothèques et les banques du sang.",
    ),
    (
        "A small square 2D symbol for tiny parts and labels. Keep the object roughly square.",
        "Un petit symbole 2D carré pour les petites pièces et étiquettes. Gardez l’objet à peu près carré.",
    ),
    (
        "No clear content found. Full page preserved; choose a crop manually.",
        "Aucun contenu net trouvé. Page entière conservée ; recadrez manuellement.",
    ),
    (
        "Whitespace trimmed with a safety buffer. Check all edges and barcode quiet zones before printing.",
        "Blancs rognés avec une marge de sécurité. Vérifiez tous les bords et les zones libres des codes avant d’imprimer.",
    ),
    (
        "Likely shipping label selected; separate instructions are excluded from the processed preview and print. Check every edge and barcode quiet zone before confirming.",
        "Étiquette d’expédition probable sélectionnée ; les instructions séparées sont exclues de l’aperçu et de l’impression. Vérifiez chaque bord et zone libre avant de confirmer.",
    ),
    (
        "Separate content groups found. Full page preserved. Select a candidate and confirm that all shipping information and barcode quiet zones remain.",
        "Plusieurs blocs de contenu trouvés. Page entière conservée. Choisissez une zone et confirmez que toutes les informations d’expédition et les zones libres sont présentes.",
    ),
    (
        "Document exceeds the 256 MB import limit",
        "Le document dépasse la limite d’importation de 256 Mo",
    ),
    (
        "Cannot render PDF. Encrypted or damaged PDFs may need to be re-exported",
        "Impossible d’afficher le PDF. Les PDF chiffrés ou endommagés doivent peut-être être réexportés",
    ),
    (
        "Cannot render PDF. Install libpdfium.so or Poppler utilities (pdfinfo and pdftoppm). Encrypted or damaged PDFs may need to be re-exported.",
        "Impossible d’afficher le PDF. Installez libpdfium.so ou les utilitaires Poppler (pdfinfo et pdftoppm). Les PDF chiffrés ou endommagés doivent peut-être être réexportés.",
    ),
    (
        "Unsupported or damaged image",
        "Image non prise en charge ou endommagée",
    ),
    (
        "Image exceeds the 45 megapixel limit",
        "L’image dépasse la limite de 45 mégapixels",
    ),
    (
        "Missing application directory",
        "Dossier de l’application introuvable",
    ),
    ("Could not load PDFium", "Impossible de charger PDFium"),
    (
        "Page is outside the document",
        "La page est hors du document",
    ),
    (
        "PDF page exceeds the 45 megapixel render limit",
        "La page PDF dépasse la limite de rendu de 45 mégapixels",
    ),
    (
        "PDF has no page count",
        "Le PDF n’indique pas son nombre de pages",
    ),
    (
        "Missing PDF page dimensions",
        "Dimensions de la page PDF manquantes",
    ),
    (
        "PDF page exceeds the render limit",
        "La page PDF dépasse la limite de rendu",
    ),
    ("PDF render failed: {value}", "Échec du rendu PDF : {value}"),
    ("Label exceeds 50 MB", "L’étiquette dépasse 50 Mo"),
    (
        "Cannot read automatic print reservations",
        "Impossible de lire les réservations d’impression automatique",
    ),
    ("No reservation folder", "Aucun dossier de réservation"),
    (
        "This label was already submitted or needs review after an interrupted print. Review it and use Print manually if another copy is wanted.",
        "Cette étiquette a déjà été envoyée ou doit être vérifiée après une impression interrompue. Vérifiez-la et imprimez manuellement si vous voulez un autre exemplaire.",
    ),
    (
        "Automatic print history is full. Review and clear duplicate protection in Print Center.",
        "L’historique d’impression automatique est plein. Vérifiez et réinitialisez la protection contre les doublons dans le Centre d’impression.",
    ),
    (
        "Automatic print history is full",
        "L’historique d’impression automatique est plein",
    ),
    (
        "Resolve clipping before exporting",
        "Corrigez le contenu rogné avant d’exporter",
    ),
    (
        "Choose a .pdf, .png, or .svg filename",
        "Choisissez un nom de fichier .pdf, .png ou .svg",
    ),
    (
        "Choose a .ttf or .otf font file",
        "Choisissez un fichier de police .ttf ou .otf",
    ),
    (
        "The font file could not be read",
        "Impossible de lire le fichier de police",
    ),
    (
        "The font file is larger than 20 MB",
        "Le fichier de police dépasse 20 Mo",
    ),
    (
        "This is not a usable font: {e}",
        "Police inutilisable : {e}",
    ),
    (
        "The font file name is not usable",
        "Le nom du fichier de police est inutilisable",
    ),
    (
        "Could not create the fonts folder",
        "Impossible de créer le dossier des polices",
    ),
    (
        "You already have {MAX_FONTS} fonts. Remove one first",
        "Vous avez déjà {MAX_FONTS} polices. Supprimez-en une d’abord",
    ),
    (
        "Could not store the font",
        "Impossible d’enregistrer la police",
    ),
    (
        "({ai}) is not a supported GS1 identifier",
        "({ai}) n’est pas un identifiant GS1 pris en charge",
    ),
    (
        "({ai}) must be digits only",
        "({ai}) ne doit contenir que des chiffres",
    ),
    (
        "({ai}) needs {len} digits{value}",
        "({ai}) exige {len} chiffres{value}",
    ),
    (
        ", or {value} without the check digit",
        ", ou {value} sans la clé de contrôle",
    ),
    (
        "({ai}) has a wrong check digit",
        "({ai}) a une clé de contrôle erronée",
    ),
    (
        "({ai}) must be a date as YYMMDD",
        "({ai}) doit être une date au format AAMMJJ",
    ),
    (
        "({ai}) needs 1 to {max} digits",
        "({ai}) exige de 1 à {max} chiffres",
    ),
    (
        "({ai}) needs 1 to {max} characters",
        "({ai}) exige de 1 à {max} caractères",
    ),
    (
        "({ai}) accepts letters, digits, and symbols but no spaces or brackets",
        "({ai}) accepte lettres, chiffres et symboles, mais ni espaces ni parenthèses",
    ),
    (
        "Enter GS1 data such as (01)09506000134352(10)LOT7",
        "Saisissez des données GS1 comme (01)09506000134352(10)LOT7",
    ),
    (
        "GS1 data must look like (01)09506000134352(10)LOT7",
        "Les données GS1 doivent ressembler à (01)09506000134352(10)LOT7",
    ),
    ("A bracket is not closed", "Une parenthèse n’est pas fermée"),
    ("({ai}) appears twice", "({ai}) apparaît deux fois"),
    (
        "In a GS1 Data Matrix, put the variable-length field (such as batch or serial) last",
        "Dans un GS1 Data Matrix, placez le champ de longueur variable (lot ou numéro de série) en dernier",
    ),
    (
        "The extension digit is 0 to 9",
        "Le chiffre d’extension va de 0 à 9",
    ),
    (
        "The company prefix is 6 to 12 digits",
        "Le préfixe d’entreprise compte de 6 à 12 chiffres",
    ),
    (
        "The serial reference is digits only",
        "La référence de série ne contient que des chiffres",
    ),
    (
        "The serial reference can have at most {room} digits with this prefix",
        "La référence de série peut compter au plus {room} chiffres avec ce préfixe",
    ),
    ("About {term}", "À propos de {term}"),
    ("A little printing clarity", "L’impression en clair"),
    (
        "Plain-language explanations, all in one place.",
        "Des explications simples, réunies au même endroit.",
    ),
    (
        "Search terms or explanations…",
        "Rechercher un terme ou une explication…",
    ),
    (
        "Show all printing terms",
        "Afficher tous les termes d’impression",
    ),
    ("No matching terms", "Aucun terme correspondant"),
    (
        "Try a word such as printer, image, or barcode, or clear the search.",
        "Essayez un mot comme imprimante, image ou code-barres, ou effacez la recherche.",
    ),
    (
        "Open in your browser: {url}",
        "Ouvrir dans le navigateur : {url}",
    ),
    ("Imported label", "Étiquette importée"),
    (
        "History path has no folder",
        "Le chemin de l’historique n’a pas de dossier",
    ),
    ("No history folder", "Aucun dossier d’historique"),
    (
        "Printer media dimensions are invalid",
        "Les dimensions du support de l’imprimante ne sont pas valides",
    ),
    (
        "The output is too large at {dpi} DPI. Choose a lower resolution",
        "La sortie est trop grande à {dpi} DPI. Choisissez une résolution plus basse",
    ),
    (
        "Invalid paper or scaling settings",
        "Réglages de papier ou d’échelle non valides",
    ),
    (
        "Margins leave no printable area",
        "Les marges ne laissent aucune zone imprimable",
    ),
    (
        "{width_mm} mm too wide and {height_mm} mm too tall",
        "{width_mm} mm trop large et {height_mm} mm trop haut",
    ),
    ("{width_mm} mm too wide", "{width_mm} mm trop large"),
    ("{height_mm} mm too tall", "{height_mm} mm trop haut"),
    (
        "Content is reduced to {value}% of its source size. Small text and barcode modules may become unreadable.",
        "Le contenu est réduit à {value}% de sa taille d’origine. Les petits textes et les barres peuvent devenir illisibles.",
    ),
    (
        "Source pixels are enlarged. Increasing resolution cannot recover missing barcode detail.",
        "Les pixels source sont agrandis. Augmenter la résolution ne restaure pas les détails manquants d’un code-barres.",
    ),
    (
        "Image physical size is estimated at 300 DPI. Verify dimensions when using Actual size.",
        "La taille physique de l’image est estimée à 300 DPI. Vérifiez les dimensions avec Taille réelle.",
    ),
    (
        "Black-and-white thresholding is enabled. Inspect fine bars before printing.",
        "Le seuillage noir et blanc est activé. Vérifiez les barres fines avant d’imprimer.",
    ),
    ("Open Windows printer", "Ouverture de l’imprimante Windows"),
    (
        "Query Windows printer",
        "Interrogation de l’imprimante Windows",
    ),
    (
        "Read Windows printer information",
        "Lecture des informations de l’imprimante Windows",
    ),
    (
        "Enumerate Windows printers",
        "Énumération des imprimantes Windows",
    ),
    (
        "Printer driver did not return print settings",
        "Le pilote n’a renvoyé aucun réglage d’impression",
    ),
    (
        "Could not load printer settings",
        "Impossible de charger les réglages de l’imprimante",
    ),
    (
        "Select a size advertised by the Windows printer",
        "Sélectionnez un format proposé par l’imprimante Windows",
    ),
    (
        "Selected printer resolution is no longer supported",
        "La résolution choisie n’est plus prise en charge",
    ),
    (
        "Invalid printer resolution",
        "Résolution d’imprimante non valide",
    ),
    (
        "Printer driver rejected the print settings",
        "Le pilote a refusé les réglages d’impression",
    ),
    (
        "Create Windows printer device context",
        "Création du contexte d’imprimante Windows",
    ),
    (
        "Printer driver did not report a usable resolution",
        "Le pilote n’a indiqué aucune résolution exploitable",
    ),
    (
        "Selected media is {width_mm} × {height_mm} mm, but the Windows driver configured {actual_w} × {actual_h} mm. Check the selected label size and driver paper setting.",
        "Le support choisi mesure {width_mm} × {height_mm} mm, mais le pilote Windows a configuré {actual_w} × {actual_h} mm. Vérifiez le format d’étiquette et le réglage du papier dans le pilote.",
    ),
    (
        "Windows printer driver returned invalid printable-area metrics",
        "Le pilote Windows a renvoyé des mesures de zone imprimable non valides",
    ),
    (
        "Printer driver changed the requested resolution",
        "Le pilote a modifié la résolution demandée",
    ),
    (
        "Printer selection has changed. Refresh printers and try again.",
        "La sélection d’imprimante a changé. Actualisez les imprimantes et réessayez.",
    ),
    (
        "Copies must be between 1 and 999",
        "Le nombre de copies doit être compris entre 1 et 999",
    ),
    (
        "Printing blocked: content would be clipped",
        "Impression bloquée : le contenu serait rogné",
    ),
    (
        "Printing blocked: content extends {value} mm beyond printable width and {value2} mm beyond printable height (left {value3}, right {value4}, top {value5}, bottom {value6}). Reduce scale, move content inward, or choose media with a larger printable area.",
        "Impression bloquée : le contenu dépasse de {value} mm la largeur imprimable et de {value2} mm la hauteur imprimable (gauche {value3}, droite {value4}, haut {value5}, bas {value6}). Réduisez l’échelle, déplacez le contenu vers l’intérieur ou choisissez un support offrant une zone imprimable plus grande.",
    ),
    (
        "Start Windows print job",
        "Démarrage du travail d’impression Windows",
    ),
    ("Start label page", "Début de la page d’étiquette"),
    (
        "Send label raster to printer driver",
        "Envoi de l’image de l’étiquette au pilote",
    ),
    ("Finish label page", "Fin de la page d’étiquette"),
    (
        "Submit Windows print job",
        "Envoi du travail d’impression Windows",
    ),
    (
        "Job {id} submitted to the Windows print queue",
        "Travail {id} envoyé à la file d’impression Windows",
    ),
    ("Offline", "Hors ligne"),
    ("Paused", "En pause"),
    ("Out of paper", "Plus de papier"),
    ("Paper jam", "Bourrage papier"),
    ("Printer error", "Erreur d’imprimante"),
    ("Available", "Disponible"),
    (
        "{printer}: {state}\nPending jobs: {cJobs}",
        "{printer} : {state}\nTravaux en attente : {cJobs}",
    ),
    (
        "Start raw {name} print job",
        "Démarrage du travail {name} brut",
    ),
    (
        "Start raw {name} label",
        "Début de l’étiquette {name} brute",
    ),
    (
        "Write raw {name} label",
        "Écriture de l’étiquette {name} brute",
    ),
    (
        "Printer accepted only {written} of {len} {name} bytes",
        "L’imprimante n’a accepté que {written} octets {name} sur {len}",
    ),
    ("Finish raw {name} label", "Fin de l’étiquette {name} brute"),
    ("Submit raw {name} job", "Envoi du travail {name} brut"),
    (
        "{copies} {name} copies submitted in job {id}",
        "{copies} copies {name} envoyées dans le travail {id}",
    ),
    (
        "Output is {width} × {height} mm; printer media is {w} × {h} mm. Choose matching media or change the output dimensions.",
        "La sortie mesure {width} × {height} mm ; le support de l’imprimante {w} × {h} mm. Choisissez un support correspondant ou modifiez les dimensions de sortie.",
    ),
    ("Select media", "Choisir le support"),
    (
        "Custom — match output dimensions",
        "Personnalisé — selon les dimensions de sortie",
    ),
    (
        "{code} — driver-defined size",
        "{code} — format défini par le pilote",
    ),
    (
        "The selected printer does not support custom media",
        "L’imprimante choisie n’accepte pas les formats personnalisés",
    ),
    (
        "Custom media dimensions are invalid",
        "Les dimensions du format personnalisé ne sont pas valides",
    ),
    (
        "The printer did not report dimensions for the selected media",
        "L’imprimante n’a pas indiqué les dimensions du support choisi",
    ),
    (
        "{program} failed. Check that CUPS is running and its client utilities are installed.",
        "Échec de {program}. Vérifiez que CUPS fonctionne et que ses utilitaires clients sont installés.",
    ),
    (
        "Printing is not connected. In a terminal run: sudo snap connect thermalprint:cups cups:cups (install the cups Snap first if needed)",
        "L’impression n’est pas connectée. Dans un terminal, lancez : sudo snap connect thermalprint:cups cups:cups (installez d’abord le Snap cups si nécessaire)",
    ),
    (
        "This printer queue is paused or offline in CUPS",
        "Cette file d’impression est en pause ou hors ligne dans CUPS",
    ),
    (
        "This printer did not answer. It may be off or disconnected",
        "Cette imprimante n’a pas répondu. Elle est peut-être éteinte ou débranchée",
    ),
    (
        "Select an advertised printer media size. If the driver exposes no media, configure a label queue in CUPS first.",
        "Sélectionnez un format proposé par l’imprimante. Si le pilote n’en propose aucun, configurez d’abord une file d’étiquettes dans CUPS.",
    ),
    (
        "CUPS did not accept the job",
        "CUPS n’a pas accepté le travail",
    ),
    (
        "CUPS rejected the job: {value}",
        "CUPS a refusé le travail : {value}",
    ),
    ("Job submitted to CUPS", "Travail envoyé à CUPS"),
    (
        "No pending jobs. This does not confirm physical delivery.",
        "Aucun travail en attente. Cela ne confirme pas l’impression effective.",
    ),
    (
        "Printer selection changed",
        "La sélection d’imprimante a changé",
    ),
    (
        "CUPS rejected raw {name}: {value}",
        "CUPS a refusé le {name} brut : {value}",
    ),
    (
        "{copies} {name} copies submitted. Last job: {last}",
        "{copies} copies {name} envoyées. Dernier travail : {last}",
    ),
    (
        "Could not start {program}",
        "Impossible de lancer {program}",
    ),
    (
        "{program} did not answer within {value} seconds",
        "{program} n’a pas répondu en {value} secondes",
    ),
    (
        "Enter a phone number with digits only, such as +1 555 0100",
        "Saisissez un numéro composé uniquement de chiffres, comme +1 555 0100",
    ),
    (
        "Enter a web address without spaces",
        "Saisissez une adresse web sans espaces",
    ),
    (
        "Only http and https addresses are supported",
        "Seules les adresses http et https sont prises en charge",
    ),
    ("Enter the network name", "Saisissez le nom du réseau"),
    (
        "Enter the password, or choose an open network",
        "Saisissez le mot de passe ou choisissez un réseau ouvert",
    ),
    (
        "Enter a name for the contact card",
        "Saisissez un nom pour la fiche contact",
    ),
    (
        "The email address does not look right",
        "L’adresse e-mail semble incorrecte",
    ),
    (
        "Enter a valid email address",
        "Saisissez une adresse e-mail valide",
    ),
    (
        "Could not create the recovery folder",
        "Impossible de créer le dossier de récupération",
    ),
    (
        "Could not store the recovery copy",
        "Impossible d’enregistrer la copie de récupération",
    ),
    (
        "The sheet settings are not valid numbers",
        "Les réglages de la planche ne sont pas des nombres valides",
    ),
    (
        "The paper size is not valid",
        "Le format du papier n’est pas valide",
    ),
    (
        "Use 1 to 50 columns and rows",
        "Utilisez de 1 à 50 colonnes et lignes",
    ),
    (
        "{columns}×{rows} labels of {label_w} × {label_h} mm do not fit on a {pw} × {ph} mm page with these margins",
        "{columns}×{rows} étiquettes de {label_w} × {label_h} mm ne tiennent pas sur une page de {pw} × {ph} mm avec ces marges",
    ),
    ("There are no labels to place", "Aucune étiquette à placer"),
    (
        "Every label on a sheet must have the same size",
        "Toutes les étiquettes d’une planche doivent avoir la même taille",
    ),
    (
        "The sheet is too large at {dpi} DPI. Choose a lower resolution",
        "La planche est trop grande à {dpi} DPI. Choisissez une résolution plus basse",
    ),
    (
        "Could not create the logos folder",
        "Impossible de créer le dossier des logos",
    ),
    (
        "You already have {MAX_LOGOS} saved logos. Remove one first",
        "Vous avez déjà {MAX_LOGOS} logos enregistrés. Supprimez-en un d’abord",
    ),
    (
        "That file is not one of your logos",
        "Ce fichier ne fait pas partie de vos logos",
    ),
    (
        "Could not remove the logo",
        "Impossible de supprimer le logo",
    ),
    (
        "Resolve clipping before TSPL output",
        "Corrigez le contenu rogné avant la sortie TSPL",
    ),
    (
        "Design and prepare thermal labels for Windows 11.",
        "Créez et préparez des étiquettes thermiques sous Windows 11.",
    ),
    (
        "Copy ThermalPrint version information",
        "Copier les informations de version de ThermalPrint",
    ),
    (
        "{title}. {subtitle}. Opens in your browser",
        "{title}. {subtitle}. S’ouvre dans le navigateur",
    ),
    (
        "Label with an object near the edge",
        "Étiquette avec un objet près du bord",
    ),
    ("TOO CLOSE TO THE EDGE", "TROP PRÈS DU BORD"),
    (
        "Label with a safe margin",
        "Étiquette avec marge de sécurité",
    ),
    ("NEAR THE EDGE", "PRÈS DU BORD"),
    ("Photo label", "Étiquette photo"),
    ("Scan to track", "Scannez pour suivre"),
    ("Demo thermal printer", "Imprimante de démo"),
    ("Office inkjet", "Imprimante de bureau"),
    ("Square 4 × 4", "Carrée 4 × 4"),
    ("Legal paper", "Papier Legal"),
    (
        "Demo thermal printer · example queue",
        "Imprimante thermique de démonstration · file d’exemple",
    ),
    (
        "Northline · shipping label",
        "Northline · étiquette d’expédition",
    ),
    (
        "SMALL BATCH GOODS / ORDER TP-1048",
        "PETITES SÉRIES / COMMANDE TP-1048",
    ),
    (
        "FROM\nNorthline Studio\n42 Demo Lane\nExample City, CA 00000",
        "EXPÉDITEUR\nNorthline Studio\n42 rue de la Démo\n00000 Ville-Exemple",
    ),
    ("SHIP TO", "DESTINATAIRE"),
    (
        "Alex Morgan\n123 Example Street\nSample City, CA 00000",
        "Alex Martin\n123 rue de l’Exemple\n00000 Exempleville",
    ),
    ("DEMO LABEL / NOT POSTAGE", "EXEMPLE / NON AFFRANCHI"),
    ("Fragile carton", "Colis fragile"),
    (
        "Handle with care · this side up · order TP-1048",
        "Fragile · haut de ce côté · commande TP-1048",
    ),
    ("Customer label", "Étiquette client"),
    ("Ship to: ${Name}", "Pour : ${Name}"),
    ("Shelf tag", "Étiquette de rayon"),
    ("Close window", "Fermer la fenêtre"),
    ("Restore window", "Restaurer la fenêtre"),
    ("Maximize window", "Agrandir la fenêtre"),
    ("Minimize window", "Réduire la fenêtre"),
    (
        "Background printing needs a tray icon: {error}",
        "L’impression en arrière-plan nécessite une icône de notification : {error}",
    ),
    (
        "The desktop status tray is not ready.",
        "La zone de notification du bureau n’est pas prête.",
    ),
    (
        "Cannot create a tray icon. Enable your desktop's tray support and try again: {error}",
        "Impossible de créer l’icône de notification. Activez la prise en charge par votre bureau et réessayez : {error}",
    ),
    (
        "Cannot disable startup: {error}",
        "Impossible de désactiver le démarrage automatique : {error}",
    ),
    (
        "Cannot update startup: {error}",
        "Impossible de modifier le démarrage automatique : {error}",
    ),
    (
        "Duplicate protection cleared",
        "Protection contre les doublons réinitialisée",
    ),
    ("Driver code: {m}", "Code du pilote : {m}"),
    (
        "{printer} · {copies} copies · {width_mm} × {height_mm} mm · {dpi} DPI · {media}",
        "{printer} · {copies} copies · {width_mm} × {height_mm} mm · {dpi} DPI · {media}",
    ),
    (
        "The recorded printer is unavailable. Open the label and choose a printer.",
        "L’imprimante enregistrée est indisponible. Ouvrez l’étiquette et choisissez une imprimante.",
    ),
    ("Reprinting label…", "Réimpression de l’étiquette…"),
    (
        "Open this saved design for review before sending raw {value} again.",
        "Ouvrez ce modèle enregistré pour le vérifier avant de renvoyer du {value} brut.",
    ),
    (
        "Saved design is unavailable",
        "Le modèle enregistré est indisponible",
    ),
    (
        "The saved design changed. Open it for review before printing.",
        "Le modèle enregistré a changé. Ouvrez-le pour le vérifier avant d’imprimer.",
    ),
    (
        "Source label is unavailable",
        "L’étiquette source est indisponible",
    ),
    (
        "The source label changed. Open it for review before printing.",
        "L’étiquette source a changé. Ouvrez-la pour la vérifier avant d’imprimer.",
    ),
    (
        "Ready · Your documents stay on this computer",
        "Prêt · Vos documents restent sur cet ordinateur",
    ),
    (
        "Processing failed unexpectedly. Try another document.",
        "Le traitement a échoué de façon inattendue. Essayez un autre document.",
    ),
    (
        "Could not read the printer list",
        "Impossible de lire la liste des imprimantes",
    ),
    (
        "Rendering document at 300 DPI…",
        "Rendu du document à 300 DPI…",
    ),
    (
        "Choose shipping labels…",
        "Choisissez des étiquettes d’expédition…",
    ),
    ("Labels", "Étiquettes"),
    (
        "Watch folder is off · {error}",
        "Surveillance du dossier désactivée · {error}",
    ),
    (
        "The watch folder is readable again",
        "Le dossier surveillé est de nouveau lisible",
    ),
    (
        "{while_closed} label(s) saved while ThermalPrint was closed were added from the watch folder and will print automatically. Press Cancel or Pause auto-print to stop them.",
        "{while_closed} étiquette(s) enregistrée(s) pendant que ThermalPrint était fermé ont été ajoutées depuis le dossier surveillé et seront imprimées automatiquement. Appuyez sur Annuler ou mettez l’impression auto en pause pour les arrêter.",
    ),
    (
        "{while_closed} label(s) saved while ThermalPrint was closed were added from the watch folder.",
        "{while_closed} étiquette(s) enregistrée(s) pendant que ThermalPrint était fermé ont été ajoutées depuis le dossier surveillé.",
    ),
    (
        "{count} new label(s) from the watch folder are waiting in Import & Convert",
        "{count} nouvelle(s) étiquette(s) du dossier surveillé attendent dans Importer et convertir",
    ),
    (
        "Cannot read the watch folder, still trying · {error}",
        "Dossier surveillé illisible, nouvelle tentative en cours · {error}",
    ),
    (
        "Select printer media",
        "Sélectionnez le support de l’imprimante",
    ),
    (
        "Review every queued label before printing all",
        "Vérifiez chaque étiquette de la file avant de tout imprimer",
    ),
    (
        "Submitting labels to CUPS in order…",
        "Envoi des étiquettes à CUPS dans l’ordre…",
    ),
    (
        "Submitting labels to Windows in order…",
        "Envoi des étiquettes à Windows dans l’ordre…",
    ),
    (
        "All labels submitted to CUPS in order",
        "Toutes les étiquettes ont été envoyées à CUPS dans l’ordre",
    ),
    (
        "All labels submitted to Windows in order",
        "Toutes les étiquettes ont été envoyées à Windows dans l’ordre",
    ),
    (
        "{count} label(s) failed and stayed in the queue · first, label {value}: {e}",
        "{count} étiquette(s) en échec, restées dans la file · la première, étiquette {value} : {e}",
    ),
    (
        "Stopped at label {value}: {e}",
        "Arrêt à l’étiquette {value} : {e}",
    ),
    ("Preparing label…", "Préparation de l’étiquette…"),
    (
        "Printer switched to {name} for labels from the watch folder",
        "Imprimante remplacée par {name} pour les étiquettes du dossier surveillé",
    ),
    (
        "Label {value} of {count} ready for review",
        "Étiquette {value} sur {count} prête à vérifier",
    ),
    (
        "Printed automatically · {name} · {detail}",
        "Imprimé automatiquement · {name} · {detail}",
    ),
    (
        "Printed automatically: {name}",
        "Imprimé automatiquement : {name}",
    ),
    (
        "Adjust layout to resolve clipping",
        "Ajustez la mise en page pour éviter le rognage",
    ),
    (
        "Label ready · Inspect barcode detail before printing",
        "Étiquette prête · Vérifiez les codes-barres avant d’imprimer",
    ),
    (
        "Could not list printers: {e}",
        "Impossible de lister les imprimantes : {e}",
    ),
    (
        "No printers found. Add a label printer in your system settings; export is available.",
        "Aucune imprimante trouvée. Ajoutez une imprimante d’étiquettes dans les réglages système ; l’export reste disponible.",
    ),
    ("CUPS printers refreshed", "Imprimantes CUPS actualisées"),
    (
        "Windows printers refreshed",
        "Imprimantes Windows actualisées",
    ),
    (
        "{detail} · {submitted}/{total} submitted",
        "{detail} · {submitted}/{total} envoyées",
    ),
    ("Ready", "Prêt"),
    (
        "Could not save preferences: {e}",
        "Impossible d’enregistrer les préférences : {e}",
    ),
    ("Select a CUPS printer", "Sélectionnez une imprimante CUPS"),
    (
        "Select a Windows printer",
        "Sélectionnez une imprimante Windows",
    ),
    ("Submitting to CUPS…", "Envoi à CUPS…"),
    ("Submitting to Windows…", "Envoi à Windows…"),
    (
        "Submitted · {submitted}. Use Job status to check the queue.",
        "Envoyé · {submitted}. Utilisez État du travail pour vérifier la file.",
    ),
    (
        "Cannot update print history: {error}",
        "Impossible de mettre à jour l’historique d’impression : {error}",
    ),
    (
        "Printed, but could not move a label to Processed · {e}",
        "Imprimé, mais impossible de déplacer une étiquette vers Processed · {e}",
    ),
    (
        "{count} label(s) moved to {value}",
        "{count} étiquette(s) déplacée(s) vers {value}",
    ),
    ("no printer is selected", "aucune imprimante sélectionnée"),
    (
        "the selected printer is not available",
        "l’imprimante sélectionnée est indisponible",
    ),
    ("no printer media is selected", "aucun support sélectionné"),
    (
        "Automatic printing is paused, so {name} was not printed.",
        "L’impression automatique est en pause : {name} n’a pas été imprimé.",
    ),
    (
        "{name} was not printed automatically · {reason}",
        "{name} n’a pas été imprimé automatiquement · {reason}",
    ),
    (
        "Cannot check duplicate labels: {e}",
        "Impossible de vérifier les doublons : {e}",
    ),
    (
        "{name} matches a label already submitted or awaiting review. Use Print manually for another copy.",
        "{name} correspond à une étiquette déjà envoyée ou à vérifier. Imprimez manuellement pour un autre exemplaire.",
    ),
    (
        "Automatic printing is limited to {per_minute} labels per minute; the rest are waiting.",
        "L’impression automatique est limitée à {per_minute} étiquettes par minute ; les autres attendent.",
    ),
    (
        "Printing {name} automatically…",
        "Impression automatique de {name}…",
    ),
    (
        "The label changed during its countdown. Review it before printing.",
        "L’étiquette a changé pendant le compte à rebours. Vérifiez-la avant d’imprimer.",
    ),
    (
        "Automatic printing paused · {reason}",
        "Impression automatique mise en pause · {reason}",
    ),
    (
        "Automatic printing is paused · {reason}",
        "L’impression automatique est en pause · {reason}",
    ),
    (
        "Automatic printing is paused. {waiting} waiting label(s) stay in the queue.",
        "L’impression automatique est en pause. {waiting} étiquette(s) en attente restent dans la file.",
    ),
    (
        "Automatic printing is paused.",
        "L’impression automatique est en pause.",
    ),
    (
        "Automatic printing resumed.",
        "Impression automatique reprise.",
    ),
    (
        "Nothing to undo: the files were already moved or replaced",
        "Rien à annuler : les fichiers ont déjà été déplacés ou remplacés",
    ),
    (
        "{count} label(s) moved back to the watch folder and added to the queue",
        "{count} étiquette(s) replacée(s) dans le dossier surveillé et ajoutée(s) à la file",
    ),
    ("Submitting alignment test…", "Envoi du test d’alignement…"),
    (
        "Alignment test submitted · {value}",
        "Test d’alignement envoyé · {value}",
    ),
    ("Exporting label…", "Exportation de l’étiquette…"),
    (
        "{count} label(s) were still in the queue when you last closed the app.",
        "{count} étiquette(s) étaient encore dans la file à la dernière fermeture.",
    ),
    (
        "That label is no longer available. Add the file again with Add labels…",
        "Cette étiquette n’est plus disponible. Ajoutez de nouveau le fichier avec Ajouter des étiquettes…",
    ),
    (
        "Open a past label to review it. Nothing prints until you press Print.",
        "Ouvrez une ancienne étiquette pour la vérifier. Rien ne s’imprime avant que vous appuyiez sur Imprimer.",
    ),
    ("Driver default", "Valeur du pilote"),
    (
        "Check Windows print queue status",
        "Vérifier l’état de la file Windows",
    ),
    ("Checking CUPS queue…", "Vérification de la file CUPS…"),
    (
        "Checking Windows print queue…",
        "Vérification de la file Windows…",
    ),
    (
        "Windows accepted the job. Check the printed label and scan its barcode.",
        "Windows a accepté le travail. Vérifiez l’étiquette imprimée et scannez son code-barres.",
    ),
    (
        "Label {value} of {count}: {name}",
        "Étiquette {value} sur {count} : {name}",
    ),
    ("Review", "À vérifier"),
    ("Region {value}", "Zone {value}"),
    (
        "Queue all {count} detected regions",
        "Mettre en file les {count} zones détectées",
    ),
    (
        "Review each detected region before printing all",
        "Vérifiez chaque zone détectée avant de tout imprimer",
    ),
    (
        "Refresh available Windows printers",
        "Actualiser les imprimantes Windows disponibles",
    ),
    (
        "{value}: {copies} × {width_mm} × {height_mm} mm · {printer} · {dpi} dpi",
        "{value} : {copies} × {width_mm} × {height_mm} mm · {printer} · {dpi} dpi",
    ),
    (
        "Check jobs submitted to the selected Windows printer",
        "Vérifier les travaux envoyés à l’imprimante Windows sélectionnée",
    ),
    (
        "Automatic print cancelled. The label stays in the queue.",
        "Impression automatique annulée. L’étiquette reste dans la file.",
    ),
    (
        "Could not create the templates folder",
        "Impossible de créer le dossier des modèles",
    ),
    (
        "You already have {MAX_TEMPLATES} templates. Remove one first",
        "Vous avez déjà {MAX_TEMPLATES} modèles. Supprimez-en un d’abord",
    ),
    (
        "That file is not one of your templates",
        "Ce fichier ne fait pas partie de vos modèles",
    ),
    (
        "Could not remove the template",
        "Impossible de supprimer le modèle",
    ),
    ("Cannot read {value}", "Impossible de lire {value}"),
    ("Cannot create {value}", "Impossible de créer {value}"),
    (
        "Cannot move {value} to {value2}",
        "Impossible de déplacer {value} vers {value2}",
    ),
    (
        "Cannot move {value} back to {value2}",
        "Impossible de replacer {value} dans {value2}",
    ),
    (
        "The Snap can read your home folder only. For folders on other drives, run: sudo snap connect thermalprint:removable-media",
        "Le Snap ne peut lire que votre dossier personnel. Pour les dossiers d’autres disques, lancez : sudo snap connect thermalprint:removable-media",
    ),
    (
        "The Snap cannot read hidden folders. Choose a folder such as Downloads.",
        "Le Snap ne peut pas lire les dossiers cachés. Choisissez un dossier comme Téléchargements.",
    ),
    ("{value} is not a folder", "{value} n’est pas un dossier"),
    (
        "Resolve clipping before ZPL output",
        "Corrigez le contenu rogné avant la sortie ZPL",
    ),
    ("Start with an empty canvas", "Partir d’un canevas vide"),
    (
        "Custom shipment address layout",
        "Mise en page d’adresse d’expédition personnalisée",
    ),
    (
        "Compact sender details",
        "Coordonnées compactes de l’expéditeur",
    ),
    ("Product name and Code 128", "Nom du produit et Code 128"),
    ("Item and stock code", "Article et code de stock"),
    ("Scannable URL or text", "URL ou texte à scanner"),
    ("Asset name and code", "Nom et code de l’équipement"),
    ("Large location text", "Texte d’emplacement en grand"),
    ("Product and price", "Produit et prix"),
    ("Large centered name", "Grand nom centré"),
    ("Handling warning", "Consigne de manutention"),
    (
        "Windows manages printers, drivers, and queued jobs. After submitting a job, check the physical output.",
        "Windows gère les imprimantes, les pilotes et les travaux en file. Après l’envoi, vérifiez l’impression obtenue.",
    ),
    (
        "Common UNIX Printing System: the printing service on Linux and macOS. It manages printers, drivers, and queued jobs. Accepted by CUPS means the job was submitted, not that paper has printed.",
        "Common UNIX Printing System : le service d’impression de Linux et macOS. Il gère imprimantes, pilotes et files d’attente. Un travail accepté par CUPS a été envoyé, pas forcément imprimé.",
    ),
    (
        "Dots per inch: the resolution used to render or print a label. Match your printer’s supported resolution for sharp text and barcodes.",
        "Points par pouce : la résolution de rendu ou d’impression d’une étiquette. Utilisez celle de votre imprimante pour des textes et des codes nets.",
    ),
    (
        "Portable Document Format: a document format that preserves page size and layout, useful for sharing and printing labels.",
        "Portable Document Format : un format qui préserve la taille et la mise en page, pratique pour partager et imprimer des étiquettes.",
    ),
    (
        "Portable Network Graphics: a lossless image format that preserves sharp text and barcode edges.",
        "Portable Network Graphics : un format d’image sans perte qui garde nets les textes et les bords des codes-barres.",
    ),
    (
        "Scalable Vector Graphics: an image format that keeps shapes and text sharp when resized.",
        "Scalable Vector Graphics : un format d’image qui garde formes et textes nets lors du redimensionnement.",
    ),
    (
        "Zebra Programming Language: printer commands for compatible label printers. Raw ZPL bypasses normal driver processing and requires a compatible printer and queue.",
        "Zebra Programming Language : des commandes pour imprimantes d’étiquettes compatibles. Le ZPL brut contourne le traitement du pilote et exige une imprimante et une file compatibles.",
    ),
    (
        "Quick Response code: a square barcode that can store a web address or text and be scanned with a phone or compatible scanner.",
        "Code Quick Response : un code carré pouvant contenir une adresse web ou du texte, lisible avec un téléphone ou un lecteur compatible.",
    ),
    (
        "European Article Number: a retail product barcode standard. EAN-13 uses 13 digits, including a check digit.",
        "European Article Number : une norme de code-barres pour le commerce. EAN-13 compte 13 chiffres, clé de contrôle comprise.",
    ),
    (
        "Universal Product Code: a retail product barcode standard. UPC-A uses 12 digits, including a check digit.",
        "Universal Product Code : une norme de code-barres pour le commerce. UPC-A compte 12 chiffres, clé de contrôle comprise.",
    ),
    (
        "Stock keeping unit: your own identifier for a product or inventory item.",
        "Stock keeping unit : votre propre identifiant pour un produit ou un article en stock.",
    ),
    (
        "A compressed photo format. Compression can blur barcode edges; prefer PDF or PNG when available.",
        "Un format photo compressé. La compression peut flouter les bords des codes-barres ; préférez le PDF ou le PNG.",
    ),
    (
        "Tagged Image File Format: an image format often used for scanned documents.",
        "Tagged Image File Format : un format d’image souvent utilisé pour les documents numérisés.",
    ),
    (
        "Bitmap: a raster image format that stores an image as pixels.",
        "Bitmap : un format matriciel qui enregistre une image sous forme de pixels.",
    ),
    (
        "An image format that supports compressed pictures. Lossy compression can soften fine barcode detail.",
        "Un format d’image compressé. La compression avec perte peut adoucir les détails fins des codes-barres.",
    ),
    ("Windows print queue", "File d’impression Windows"),
    ("Printers & quality", "Imprimantes et qualité"),
    ("Documents & images", "Documents et images"),
    ("Barcodes & inventory", "Codes-barres et stock"),
    ("Add Rectangle", "Ajouter un rectangle"),
    ("Add Ellipse", "Ajouter une ellipse"),
    ("Add Line", "Ajouter une ligne"),
    ("Add Horizontal divider", "Ajouter un séparateur horizontal"),
    ("Add Vertical divider", "Ajouter un séparateur vertical"),
    ("Add text", "Ajouter du texte"),
    ("Add address", "Ajouter une adresse"),
    ("Add Code 128", "Ajouter un Code 128"),
    ("Add QR code", "Ajouter un code QR"),
    ("Add image / logo...", "Ajouter une image ou un logo..."),
    ("Choose a label template", "Choisir un modèle d’étiquette"),
    ("numbers", "numéros"),
    ("row", "ligne"),
    ("label", "étiquette"),
    (
        "Content is {exceeds} for the printable area. Printing is blocked. Use Fit, rotate, reduce scale, or choose larger paper.",
        "Le contenu dépasse la zone imprimable : {exceeds}. L’impression est bloquée. Utilisez Ajuster, pivotez, réduisez l’échelle ou choisissez un papier plus grand.",
    ),
    ("Printed with ThermalPrint", "Imprimé avec ThermalPrint"),
    ("Round label (die cut)", "Étiquette ronde (prédécoupée)"),
    (
        "Round stickers such as 2 in circle thermal labels: the label is the largest circle inside the canvas, the canvas becomes square, and everything outside the circle prints white.",
        "Autocollants ronds comme les étiquettes thermiques circulaires de 2 pouces : l’étiquette est le plus grand cercle du canevas, le canevas devient carré et tout ce qui est hors du cercle s’imprime en blanc.",
    ),
    (
        "Round label: the circle is the printed area",
        "Étiquette ronde : le cercle est la zone imprimée",
    ),
    (
        "These objects reach outside the round label and will print white:",
        "Ces objets dépassent de l’étiquette ronde et s’imprimeront en blanc :",
    ),
    ("Diameter", "Diamètre"),
    (
        "Label diameter in millimeters",
        "Diamètre de l’étiquette en millimètres",
    ),
    ("Common sizes", "Tailles courantes"),
    ("Round 2 in", "Ronde 2 pouces"),
    (
        "Round product sticker with a QR code",
        "Autocollant rond de produit avec code QR",
    ),
    ("Curve text along an arc", "Courber le texte sur un arc"),
    (
        "Set the letters on a circle, as on the rim of a round label",
        "Place les lettres sur un cercle, comme sur le bord d'une étiquette ronde",
    ),
    ("Radius", "Rayon"),
    ("Radius in millimeters", "Rayon en millimètres"),
    ("From", "De"),
    ("Start angle in degrees", "Angle de départ en degrés"),
    ("To", "À"),
    ("End angle in degrees", "Angle de fin en degrés"),
    (
        "Angles run clockwise from the top. The text is centered between From and To and shrinks if it does not fit.",
        "Les angles tournent dans le sens horaire depuis le haut. Le texte est centré entre De et À et réduit s'il ne tient pas.",
    ),
    ("Invalid curve radius", "Rayon de courbe non valide"),
    ("Invalid curve angle", "Angle de courbe non valide"),
    (
        "The curve needs an arc of at least 1 degree",
        "La courbe a besoin d'un arc d'au moins 1 degré",
    ),
    (
        "The curve radius is too small to print at this resolution",
        "Le rayon de la courbe est trop petit pour imprimer à cette résolution",
    ),
    ("Round rim text", "Texte sur le bord"),
    (
        "Round sticker with lettering along the rim",
        "Autocollant rond avec texte sur le bord",
    ),
    (
        "Alignment, wrapping, shrink to fit, and italic do not apply to curved text.",
        "L’alignement, le retour à la ligne, la réduction et l'italique ne s'appliquent pas au texte courbe.",
    ),
    (
        "Copies of this label to print",
        "Copies de cette étiquette à imprimer",
    ),
    (
        "How many copies of this label to print. Labels printed automatically always print one copy.",
        "Combien de copies de cette étiquette imprimer. Les étiquettes imprimées automatiquement impriment toujours un seul exemplaire.",
    ),
    ("Labels & design", "Étiquettes et design"),
    ("Curved text", "Texte courbe"),
    (
        "Text set on a circle: a radius and start and end angles place the letters along an arc, as around the rim of a round label.",
        "Texte sur un cercle : un rayon et des angles de début et de fin placent les lettres sur un arc, comme sur le bord d’une étiquette ronde.",
    ),
    (
        "Batch print from a spreadsheet",
        "Imprimer en lot depuis un tableur",
    ),
    (
        "Batch print from a spreadsheet…",
        "Imprimer en lot depuis un tableur…",
    ),
    ("Choose spreadsheet…", "Choisir un tableur…"),
    ("Spreadsheets", "Tableurs"),
    ("Sheet", "Feuille"),
    (
        "Open an Excel or LibreOffice workbook, or a CSV file. The first row names the columns. Column names are not case-sensitive; ${serial} counts up from the design's serial number.",
        "Ouvrez un classeur Excel ou LibreOffice, ou un fichier CSV. La première ligne nomme les colonnes. Les noms de colonnes ne tiennent pas compte de la casse ; ${serial} compte à partir du numéro de série du modèle.",
    ),
    (
        "The workbook has no worksheets",
        "Le classeur n’a aucune feuille de calcul",
    ),
    (
        "This is not an Excel or LibreOffice workbook, or it is damaged or protected with a password",
        "Ce n’est pas un classeur Excel ou LibreOffice, ou il est endommagé ou protégé par un mot de passe",
    ),
    (
        "Could not read the sheet {sheet}: {error}",
        "Impossible de lire la feuille {sheet} : {error}",
    ),
    (
        "Continue numbering after each print",
        "Poursuivre la numérotation après chaque impression",
    ),
    (
        "After printing, ${serial} moves past the last number printed, so the next print starts where this one ended. A saved design is updated by itself when it has no other changes.",
        "Après l’impression, ${serial} passe au-delà du dernier numéro imprimé, et l’impression suivante reprend là où celle-ci s’est arrêtée. Un modèle enregistré est mis à jour tout seul s’il n’a pas d’autres modifications.",
    ),
    (
        "Afterwards the design continues at {value}.",
        "Ensuite, le modèle reprend à {value}.",
    ),
    (
        "Next serial number: {value}",
        "Prochain numéro de série : {value}",
    ),
    ("Gap between columns", "Espace entre les colonnes"),
    (
        "Gap between columns in millimeters",
        "Espace entre les colonnes en millimètres",
    ),
    ("Gap between rows", "Espace entre les rangées"),
    (
        "Gap between rows in millimeters",
        "Espace entre les rangées en millimètres",
    ),
    ("Find by product number…", "Rechercher par référence…"),
    (
        "For example 30252, DK-1201, or 5160",
        "Par exemple 30252, DK-1201 ou 5160",
    ),
    ("Search label stock", "Rechercher des étiquettes"),
    (
        "No stock matches. Type the size into Width and Height instead.",
        "Aucune étiquette ne correspond. Saisissez plutôt la taille dans Largeur et Hauteur.",
    ),
    (
        "Set the label size from the product number on the box of DYMO, Brother, Avery, and common thermal labels",
        "Définit la taille de l’étiquette d’après la référence sur la boîte des étiquettes DYMO, Brother, Avery et thermiques courantes",
    ),
    (
        "Label size set for {stock}: {size}",
        "Taille d’étiquette réglée pour {stock} : {size}",
    ),
    (
        "{stock}: {count} labels on a sheet. Use Print on a sheet to print them.",
        "{stock} : {count} étiquettes par feuille. Utilisez Imprimer sur une feuille pour les imprimer.",
    ),
    ("Large address", "Grande adresse"),
    ("Shipping", "Expédition"),
    ("Multi-purpose", "Multi-usage"),
    ("File folder", "Dossier suspendu"),
    ("Name badge", "Badge nominatif"),
    ("Square", "Carrée"),
    ("Round", "Ronde"),
    ("Continuous roll", "Rouleau continu"),
    ("Barcode and product", "Code-barres et produit"),
    ("Full sheet", "Feuille entière"),
    (
        "The ZPL file is larger than 16 MB",
        "Le fichier ZPL dépasse 16 Mo",
    ),
    (
        "The ZPL file has no labels",
        "Le fichier ZPL ne contient aucune étiquette",
    ),
    (
        "The ZPL file uses the graphic {name}, which it never stores",
        "Le fichier ZPL utilise le graphique {name}, qu’il n’enregistre jamais",
    ),
    (
        "This ZPL label uses a barcode type ThermalPrint cannot draw yet (^{name}). Print it from the carrier's PDF instead.",
        "Cette étiquette ZPL utilise un type de code-barres que ThermalPrint ne sait pas encore dessiner (^{name}). Imprimez-la plutôt depuis le PDF du transporteur.",
    ),
    (
        "This ZPL file uses stored formats (^DF and ^XF), which ThermalPrint cannot open. Save the label from the carrier as a finished label instead.",
        "Ce fichier ZPL utilise des formats enregistrés (^DF et ^XF), que ThermalPrint ne peut pas ouvrir. Enregistrez plutôt l’étiquette du transporteur comme étiquette finie.",
    ),
    (
        "A barcode in the ZPL file cannot be drawn: {error}",
        "Un code-barres du fichier ZPL ne peut pas être dessiné : {error}",
    ),
    (
        "A graphic in the ZPL file has no size",
        "Un graphique du fichier ZPL n’a pas de taille",
    ),
    (
        "A graphic in the ZPL file is damaged",
        "Un graphique du fichier ZPL est endommagé",
    ),
    (
        "A MaxiCode in the ZPL file is missing its postal code, country, or service class",
        "Il manque le code postal, le pays ou la classe de service d’un MaxiCode du fichier ZPL",
    ),
    (
        "MaxiCode cannot encode the character {value}",
        "MaxiCode ne peut pas encoder le caractère {value}",
    ),
    (
        "MaxiCode country and service class have three digits",
        "Le pays et la classe de service MaxiCode ont trois chiffres",
    ),
    (
        "MaxiCode modes 2 and 3 need a postal code, country, and service class",
        "Les modes MaxiCode 2 et 3 nécessitent un code postal, un pays et une classe de service",
    ),
    (
        "The MaxiCode message is too long for one symbol",
        "Le message MaxiCode est trop long pour un symbole",
    ),
    (
        "The MaxiCode postal code has a character it cannot carry",
        "Le code postal MaxiCode contient un caractère qu’il ne peut pas porter",
    ),
    ("Arrange", "Organiser"),
    ("Content", "Contenu"),
    ("Flip", "Retourner"),
    ("More below", "Plus bas"),
    ("No printer", "Aucune imprimante"),
    ("Open…", "Ouvrir…"),
    ("Position and size", "Position et taille"),
    ("Print all options", "Options de Tout imprimer"),
    ("Print this label", "Imprimer cette étiquette"),
    ("Tools", "Outils"),
    ("Horizontally", "Horizontalement"),
    ("Vertically", "Verticalement"),
    ("Hide this note", "Masquer cette note"),
    (
        "A message can carry up to 10 files.",
        "Un message peut contenir jusqu’à 10 fichiers.",
    ),
    ("AI assistant", "Assistant IA"),
    (
        "AI changes reverted. Ctrl+Z brings them back.",
        "Modifications de l’IA annulées. Ctrl+Z les rétablit.",
    ),
    ("AI settings", "Réglages IA"),
    ("API key", "Clé API"),
    (
        "Add a QR code for https://example.com in the bottom right corner",
        "Ajoute un QR code vers https://example.com dans le coin inférieur droit",
    ),
    ("Add another AI", "Ajouter une autre IA"),
    ("Advanced", "Avancé"),
    (
        "An AI app on this computer",
        "Une app d’IA sur cet ordinateur",
    ),
    (
        "Attach files: pictures, PDFs, text, CSV, spreadsheets or ZPL. You can also drop files on the window.",
        "Joindre des fichiers : images, PDF, texte, CSV, tableurs ou ZPL. Vous pouvez aussi les déposer sur la fenêtre.",
    ),
    (
        "Center everything and make the title bold",
        "Centre tout et mets le titre en gras",
    ),
    ("Changing the label…", "Modification de l’étiquette…"),
    ("Choose what you use", "Choisissez ce que vous utilisez"),
    ("Choose your AI app", "Choisissez votre app d’IA"),
    (
        "Claude Code, Codex, Antigravity CLI or GitHub Copilot, already signed in",
        "Claude Code, Codex, Antigravity CLI ou GitHub Copilot, déjà connecté",
    ),
    ("Close the AI assistant", "Fermer l’assistant IA"),
    ("Command", "Commande"),
    ("Connect your own AI", "Connectez votre propre IA"),
    ("Connect {name}", "Connecter {name}"),
    ("Connect", "Connecter"),
    (
        "Connected to {name}. The AI assistant is ready.",
        "Connecté à {name}. L’assistant IA est prêt.",
    ),
    (
        "Connected, but there are no models yet. Download a model in your AI program, then press Connect again.",
        "Connecté, mais aucun modèle pour l’instant. Téléchargez un modèle dans votre programme d’IA, puis appuyez de nouveau sur Connecter.",
    ),
    (
        "Connected, but your account doesn't offer the model \"{model}\". Open Advanced and choose a model from the list.",
        "Connecté, mais votre compte ne propose pas le modèle \"{model}\". Ouvrez Avancé et choisissez un modèle dans la liste.",
    ),
    ("Connecting…", "Connexion…"),
    ("Copy this reply", "Copier cette réponse"),
    ("Copy", "Copier"),
    ("Cut", "Couper"),
    ("Paste", "Coller"),
    (
        "Describe a label in your own words and your AI makes it here. Use the AI service you already pay for: Claude, OpenAI, Gemini, Grok, a local model, or an AI command line tool. Set one up and test its connection to turn on the chat.",
        "Décrivez une étiquette avec vos mots et votre IA la crée ici. Utilisez le service d’IA que vous payez déjà : Claude, OpenAI, Gemini, Grok, un modèle local ou un outil d’IA en ligne de commande. Configurez-en un et testez la connexion pour activer le chat.",
    ),
    (
        "Describe a label or a change… (Enter sends, Shift+Enter adds a line)",
        "Décrivez une étiquette ou une modification… (Entrée envoie, Maj+Entrée ajoute une ligne)",
    ),
    ("Don't print", "Ne pas imprimer"),
    (
        "Done. The changes are on the label.",
        "Terminé. Les modifications sont sur l’étiquette.",
    ),
    ("Done.", "Terminé."),
    ("Files for the AI", "Fichiers pour l’IA"),
    (
        "Found {tool}. The AI assistant is ready.",
        "{tool} trouvé. L’assistant IA est prêt.",
    ),
    ("From Anthropic", "D’Anthropic"),
    ("From Google", "De Google"),
    ("From xAI", "De xAI"),
    (
        "GPT models, including Codex models",
        "Modèles GPT, y compris les modèles Codex",
    ),
    ("Get your key", "Obtenez votre clé"),
    ("Local AI or another service", "IA locale ou autre service"),
    (
        "Local AI runs on this computer for free; start Ollama or LM Studio and download a model that supports tools first. For other services, enter their address under Advanced.",
        "L’IA locale fonctionne gratuitement sur cet ordinateur ; lancez d’abord Ollama ou LM Studio et téléchargez un modèle qui prend en charge les outils. Pour d’autres services, saisissez leur adresse dans Avancé.",
    ),
    ("Looking things up…", "Recherche en cours…"),
    (
        "Make a 2 × 1 inch label with the product name and a Code 128 barcode for SKU-1042",
        "Crée une étiquette de 2 × 1 pouces avec le nom du produit et un code-barres Code 128 pour SKU-1042",
    ),
    (
        "Make sure it is installed and signed in",
        "Vérifiez qu’elle est installée et connectée",
    ),
    ("Message to the AI", "Message pour l’IA"),
    ("Model", "Modèle"),
    ("New chat", "Nouvelle conversation"),
    (
        "Ollama, LM Studio, OpenRouter and others",
        "Ollama, LM Studio, OpenRouter et d’autres",
    ),
    (
        "Open a terminal, start the app once and sign in with your account. ThermalPrint then uses it with your subscription, with no API key.",
        "Ouvrez un terminal, lancez l’app une fois et connectez-vous avec votre compte. ThermalPrint l’utilise ensuite avec votre abonnement, sans clé API.",
    ),
    (
        "Open the {name} key page",
        "Ouvrir la page des clés de {name}",
    ),
    ("Paste your key first.", "Collez d’abord votre clé."),
    ("Paste your key here", "Collez votre clé ici"),
    ("Paste your key", "Collez votre clé"),
    (
        "Paste your key, if the service needs one",
        "Collez votre clé, si le service en demande une",
    ),
    (
        "Pick the AI you want to use. An AI on this computer can be free; the others use your own account. You can add more later.",
        "Choisissez l’IA que vous voulez utiliser. Une IA sur cet ordinateur peut être gratuite ; les autres utilisent votre propre compte. Vous pourrez en ajouter d’autres plus tard.",
    ),
    ("Reading the label…", "Lecture de l’étiquette…"),
    ("Remove key", "Supprimer la clé"),
    ("Remove this AI", "Supprimer cette IA"),
    ("Remove this file", "Retirer ce fichier"),
    (
        "Requests go to {provider} under your own account and costs.",
        "Les demandes vont à {provider}, avec votre propre compte et à vos frais.",
    ),
    (
        "Return the label to how it was before the AI's first change in this chat. Your own edits since then are undone too; Ctrl+Z brings everything back.",
        "Remet l’étiquette dans l’état où elle était avant la première modification de l’IA dans cette conversation. Vos propres modifications depuis sont aussi annulées ; Ctrl+Z rétablit tout.",
    ),
    (
        "Revert all AI changes",
        "Annuler toutes les modifications de l’IA",
    ),
    ("Saved key {key}", "Clé enregistrée {key}"),
    ("Send", "Envoyer"),
    (
        "Sent {copies} copies to the printer",
        "{copies} copies envoyées à l’imprimante",
    ),
    ("Set up an AI service…", "Configurer un service d’IA…"),
    (
        "Sign in, create a key, and copy it.",
        "Connectez-vous, créez une clé et copiez-la.",
    ),
    (
        "Stop the AI. Changes already made stay on the label.",
        "Arrêter l’IA. Les modifications déjà faites restent sur l’étiquette.",
    ),
    ("Stop", "Arrêter"),
    ("Stopped.", "Arrêté."),
    (
        "The AI wants to print {copies} copies on {printer}.",
        "L’IA veut imprimer {copies} copies sur {printer}.",
    ),
    (
        "The chat turns on once an AI service passes Test connection",
        "Le chat s’active dès qu’un service d’IA réussit le test de connexion",
    ),
    (
        "ThermalPrint couldn't reach {address}. Make sure the AI program is running, then try again.",
        "ThermalPrint n’a pas pu joindre {address}. Vérifiez que le programme d’IA est lancé, puis réessayez.",
    ),
    (
        "ThermalPrint couldn't reach {name}. Check your internet connection and try again.",
        "ThermalPrint n’a pas pu joindre {name}. Vérifiez votre connexion Internet et réessayez.",
    ),
    (
        "ThermalPrint couldn't start {name}. Install it, open it once in a terminal to sign in, then press Connect again.",
        "ThermalPrint n’a pas pu lancer {name}. Installez-le, ouvrez-le une fois dans un terminal pour vous connecter, puis appuyez de nouveau sur Connecter.",
    ),
    (
        "ThermalPrint couldn't find {name}. Install it, or give its full path in AI settings, then try again.",
        "ThermalPrint n’a pas trouvé {name}. Installez-le ou indiquez son chemin complet dans les réglages IA, puis réessayez.",
    ),
    (
        "You're not signed in to {name}. Press Sign in, finish signing in in the window that opens, then press Connect again.",
        "Vous n’êtes pas connecté à {name}. Appuyez sur Se connecter, terminez la connexion dans la fenêtre qui s’ouvre, puis appuyez de nouveau sur Connecter.",
    ),
    (
        "ThermalPrint sends the request on standard input. {mcp_config} is a file that connects ThermalPrint's MCP server, {thermalprint} is the ThermalPrint command and {label} is the label file.",
        "ThermalPrint envoie la demande sur l’entrée standard. {mcp_config} est un fichier qui connecte le serveur MCP de ThermalPrint, {thermalprint} est la commande ThermalPrint et {label} le fichier de l’étiquette.",
    ),
    ("Thinking…", "Réflexion…"),
    (
        "This computer has no password store ThermalPrint can use, so the key is kept only until ThermalPrint closes.",
        "Cet ordinateur n’a pas de trousseau de mots de passe utilisable par ThermalPrint ; la clé n’est donc gardée que jusqu’à la fermeture de ThermalPrint.",
    ),
    (
        "This key isn't allowed to use {name} yet. Check the key's permissions or billing on the {name} website.",
        "Cette clé n’a pas encore le droit d’utiliser {name}. Vérifiez ses autorisations ou la facturation sur le site de {name}.",
    ),
    (
        "This key isn't valid. Copy it again from the {name} website and paste it here.",
        "Cette clé n’est pas valide. Copiez-la de nouveau depuis le site de {name} et collez-la ici.",
    ),
    (
        "This model can't read one of the attached files. Remove the attachment, or choose a model that reads pictures and PDFs. ({name}: {message})",
        "Ce modèle ne peut pas lire l’un des fichiers joints. Retirez la pièce jointe ou choisissez un modèle qui lit les images et les PDF. ({name} : {message})",
    ),
    ("Try asking:", "Essayez par exemple :"),
    ("Updated the label", "Étiquette mise à jour"),
    (
        "Use this AI in the assistant",
        "Utiliser cette IA dans l’assistant",
    ),
    (
        "Waiting for you to confirm printing…",
        "En attente de votre confirmation d’impression…",
    ),
    ("Which AI do you use?", "Quelle IA utilisez-vous ?"),
    ("Writing…", "Rédaction…"),
    ("Your AI services", "Vos services d’IA"),
    (
        "Your requests and the label go straight from this computer to the AI you choose, under your own account, and that service bills you for what you use. Nothing goes to ThermalPrint. Keys are kept in your system's password store.",
        "Vos demandes et l’étiquette partent directement de cet ordinateur vers l’IA choisie, avec votre propre compte, et ce service vous facture ce que vous utilisez. Rien ne passe par ThermalPrint. Les clés sont conservées dans le trousseau de votre système.",
    ),
    (
        "Your {name} account is out of credit or busy right now. Check your plan on the {name} website, or wait a minute and try again.",
        "Votre compte {name} n’a plus de crédit ou est occupé. Vérifiez votre forfait sur le site de {name}, ou attendez une minute et réessayez.",
    ),
    ("command line", "ligne de commande"),
    ("used by the assistant", "utilisée par l’assistant"),
    ("{name} answered: {message}", "{name} a répondu : {message}"),
    (
        "{name} doesn't offer the model \"{model}\". Choose another model under Advanced.",
        "{name} ne propose pas le modèle \"{model}\". Choisissez un autre modèle dans Avancé.",
    ),
    (
        "{name} is having trouble right now. Try again in a few minutes.",
        "{name} rencontre des difficultés. Réessayez dans quelques minutes.",
    ),
    ("✓ Connected and ready.", "✓ Connecté et prêt."),
    (
        "✓ The assistant uses this AI.",
        "✓ L’assistant utilise cette IA.",
    ),
    ("Claude (Anthropic)", "Claude (Anthropic)"),
    (
        "OpenAI (GPT, Codex models)",
        "OpenAI (modèles GPT et Codex)",
    ),
    ("Gemini (Google)", "Gemini (Google)"),
    ("Grok (xAI)", "Grok (xAI)"),
    ("OpenAI-compatible or local", "Compatible OpenAI ou locale"),
    ("AI command line tool", "Outil d’IA en ligne de commande"),
    (
        "Enter the command that runs the AI tool.",
        "Saisissez la commande qui lance l’outil d’IA.",
    ),
    ("Choose a model.", "Choisissez un modèle."),
    ("Add your API key.", "Ajoutez votre clé API."),
    ("Picture", "Image"),
    ("PDF", "PDF"),
    ("Ask AI", "Demander à l’IA"),
    (
        "Open the AI assistant: describe a label in your own words and your own AI makes it",
        "Ouvrir l’assistant IA : décrivez une étiquette avec vos mots et votre propre IA la crée",
    ),
    (
        "The microphone did not respond.",
        "Le micro n’a pas répondu.",
    ),
    (
        "The recording is too short. Speak a little longer before pressing Done.",
        "L’enregistrement est trop court. Parlez un peu plus longtemps avant d’appuyer sur Terminé.",
    ),
    (
        "No sound was recorded. Check that ThermalPrint may use the microphone in System Settings → Privacy & Security → Microphone, and that the right microphone is chosen in System Settings → Sound.",
        "Aucun son n’a été enregistré. Vérifiez que ThermalPrint peut utiliser le micro dans Réglages Système → Confidentialité et sécurité → Micro, et que le bon micro est choisi dans Réglages Système → Son.",
    ),
    (
        "No sound was recorded. Check that ThermalPrint may use the microphone in Settings → Privacy & security → Microphone, and that the right microphone is chosen in Settings → System → Sound.",
        "Aucun son n’a été enregistré. Vérifiez que ThermalPrint peut utiliser le micro dans Paramètres → Confidentialité et sécurité → Microphone, et que le bon micro est choisi dans Paramètres → Système → Son.",
    ),
    (
        "No sound was recorded. Check that the microphone is on and chosen as the input in your system's sound settings.",
        "Aucun son n’a été enregistré. Vérifiez que le micro est allumé et choisi comme entrée dans les réglages du son de votre système.",
    ),
    (
        "No words were recognized. Try again a little closer to the microphone.",
        "Aucun mot n’a été reconnu. Réessayez un peu plus près du micro.",
    ),
    (
        "No microphone was found. Connect one, or choose it as the input in your system's sound settings.",
        "Aucun micro n’a été trouvé. Branchez-en un ou choisissez-le comme entrée dans les réglages du son de votre système.",
    ),
    (
        "The microphone could not be opened.",
        "Impossible d’ouvrir le micro.",
    ),
    (
        "The sound system could not be reached. Voice typing needs PipeWire or PulseAudio, which most Linux desktops use. In the Snap, also run: sudo snap connect thermalprint:audio-record",
        "Impossible de joindre le système audio. La dictée vocale a besoin de PipeWire ou PulseAudio, utilisés par la plupart des bureaux Linux. Dans le Snap, lancez aussi : sudo snap connect thermalprint:audio-record",
    ),
    ("■ Done {time}", "■ Terminé {time}"),
    (
        "Stop recording and write down what you said. Escape throws the recording away.",
        "Arrêter l’enregistrement et écrire ce que vous avez dit. Échap supprime l’enregistrement.",
    ),
    (
        "Writing down what you said…",
        "Transcription de ce que vous avez dit…",
    ),
    (
        "Dictate your message instead of typing it. What you say is sent to {name} to turn it into text, and you can check it before sending.",
        "Dictez votre message au lieu de le taper. Ce que vous dites est envoyé à {name} pour le transformer en texte, et vous pouvez le vérifier avant l’envoi.",
    ),
    ("Speech model", "Modèle vocal"),
    (
        "For voice typing: the model that turns speech into text. Leave it empty for OpenAI's default; for other services, enter one they offer to turn voice typing on.",
        "Pour la dictée vocale : le modèle qui transforme la voix en texte. Laissez vide pour le modèle par défaut d’OpenAI ; pour les autres services, saisissez-en un qu’ils proposent pour activer la dictée.",
    ),
    (
        "Changed the label settings",
        "Réglages de l’étiquette modifiés",
    ),
    (
        "Started a new label: {name} ({size})",
        "Nouvelle étiquette : {name} ({size})",
    ),
    ("Added {names}", "Ajouté : {names}"),
    ("Changed {names}", "Modifié : {names}"),
    ("Removed {names}", "Supprimé : {names}"),
    ("Moved {names}", "Déplacé : {names}"),
    ("Aligned {names}", "Aligné : {names}"),
    ("Spaced out {names}", "Réparti : {names}"),
    (
        "FRAGILE · HANDLE WITH CARE",
        "FRAGILE · MANIPULER AVEC SOIN",
    ),
    (
        "Make the order number bold, and turn the bottom line into a FRAGILE warning in a box.",
        "Mets le numéro de commande en gras et transforme la ligne du bas en avertissement FRAGILE dans un cadre.",
    ),
    (
        "Done. The order line is bold, and the bottom line now reads FRAGILE · HANDLE WITH CARE in 11 pt bold, inside a box across the label. The barcode and the address didn't move. Want me to print one?",
        "C’est fait. La ligne de commande est en gras, et la ligne du bas indique maintenant FRAGILE · MANIPULER AVEC SOIN en gras 11 pt, dans un cadre sur toute la largeur. Le code-barres et l’adresse n’ont pas bougé. Voulez-vous que j’en imprime une ?",
    ),
    ("Print 3 copies", "Imprime 3 exemplaires"),
    ("Sign in…", "Se connecter…"),
    (
        "Opens a terminal window that signs you in to this AI app",
        "Ouvre une fenêtre de terminal pour vous connecter à cette app d’IA",
    ),
    (
        "Finish signing in in the window that opened, then press Connect.",
        "Terminez la connexion dans la fenêtre qui s’est ouverte, puis appuyez sur Connecter.",
    ),
    ("Sign in to {name}", "Se connecter à {name}"),
    (
        "You're not signed in to {name}. Press Sign in, finish signing in in the window that opens, then send your message again.",
        "Vous n’êtes pas connecté à {name}. Appuyez sur Se connecter, terminez dans la fenêtre qui s’ouvre, puis renvoyez votre message.",
    ),
    (
        "{name} can't use ThermalPrint's tools because your organization's Copilot policy turns off MCP servers. Ask your GitHub organization's admin to allow MCP servers in Copilot, or use another AI.",
        "{name} ne peut pas utiliser les outils de ThermalPrint, car la stratégie Copilot de votre organisation désactive les serveurs MCP. Demandez à l’administrateur de votre organisation GitHub d’autoriser les serveurs MCP dans Copilot, ou utilisez une autre IA.",
    ),
    (
        "GitHub said your account can't use {name}. Check that your GitHub account has a Copilot plan. If Copilot comes from your work or school, ask the organization's admin to turn on Copilot CLI.",
        "GitHub indique que votre compte ne peut pas utiliser {name}. Vérifiez que votre compte GitHub a un abonnement Copilot. Si Copilot vous est fourni par votre travail ou votre école, demandez à l’administrateur de l’organisation d’activer Copilot CLI.",
    ),
    (
        "{name} doesn't accept classic GitHub tokens (ghp_…). Remove the COPILOT_GITHUB_TOKEN setting from your computer, or replace it with a fine-grained token that has the Copilot Requests permission, then press Sign in.",
        "{name} n’accepte pas les jetons GitHub classiques (ghp_…). Supprimez le réglage COPILOT_GITHUB_TOKEN de votre ordinateur, ou remplacez-le par un jeton à granularité fine avec l’autorisation Copilot Requests, puis appuyez sur Se connecter.",
    ),
    (
        "{name} is installed as the Snap package \"{snap}\", which is sealed off from the rest of the computer, so it can't reach ThermalPrint. Install GitHub's own Copilot CLI instead (in a terminal: npm install -g @github/copilot), then try again.",
        "{name} est installé comme paquet Snap \"{snap}\", isolé du reste de l’ordinateur, et ne peut donc pas joindre ThermalPrint. Installez plutôt la Copilot CLI de GitHub (dans un terminal : npm install -g @github/copilot), puis réessayez.",
    ),
    (
        "{name} is installed as the Snap package \"{snap}\", which is sealed off from the rest of the computer, so it can't reach ThermalPrint. Install {name} another way, such as with its own installer or npm, then try again.",
        "{name} est installé comme paquet Snap \"{snap}\", isolé du reste de l’ordinateur, et ne peut donc pas joindre ThermalPrint. Installez {name} autrement, par exemple avec son propre installateur ou npm, puis réessayez.",
    ),
    (
        "Your {name} plan has used up this month's requests. Wait for it to reset, raise the limit in your GitHub Copilot settings, or use another AI.",
        "Votre abonnement {name} a épuisé les demandes de ce mois. Attendez qu’il se renouvelle, relevez la limite dans vos réglages GitHub Copilot, ou utilisez une autre IA.",
    ),
    (
        "Google no longer lets personal Google accounts use Gemini CLI, so signing in again won't help. Switch to Antigravity CLI, Google's replacement, under An AI app on this computer, or use the Gemini card in AI settings with a key from Google AI Studio.",
        "Google ne permet plus d’utiliser Gemini CLI avec un compte Google personnel : se reconnecter n’y changera rien. Passez à Antigravity CLI, son remplaçant chez Google, dans Une app d’IA sur cet ordinateur, ou utilisez la carte Gemini dans les réglages IA avec une clé de Google AI Studio.",
    ),
    ("Hide labels", "Masquer les noms"),
    ("Hide the button labels", "Masquer les noms des boutons"),
    ("Show the button labels", "Afficher les noms des boutons"),
    ("The app's own default", "Réglage par défaut de l’app"),
    ("{model} (recommended)", "{model} (recommandé)"),
    (
        "Leave it on the app's default, or pick a model your plan includes.",
        "Laissez le réglage par défaut de l’app ou choisissez un modèle inclus dans votre forfait.",
    ),
    (
        "The recommended model is chosen for you. After Connect, the list shows every model your account offers.",
        "Le modèle recommandé est choisi pour vous. Après Connecter, la liste affiche tous les modèles de votre compte.",
    ),
    (
        "The list shows every model your account offers. Changing it needs Connect again.",
        "La liste affiche tous les modèles de votre compte. Après un changement, appuyez de nouveau sur Connecter.",
    ),
    (
        "The download was cancelled.",
        "Le téléchargement a été annulé.",
    ),
    (
        "The downloaded speech model is damaged. Please try again.",
        "Le modèle vocal téléchargé est endommagé. Veuillez réessayer.",
    ),
    (
        "The speech model isn't downloaded yet.",
        "Le modèle vocal n’est pas encore téléchargé.",
    ),
    (
        "Could not reach the download server: {error}",
        "Impossible de joindre le serveur de téléchargement : {error}",
    ),
    (
        "The download server answered with error {status}.",
        "Le serveur de téléchargement a répondu avec l’erreur {status}.",
    ),
    (
        "Downloading the speech model. Recording starts when it's ready.",
        "Téléchargement du modèle vocal. L’enregistrement commence dès qu’il est prêt.",
    ),
    (
        "Dictate your message instead of typing it. Speech is recognized on this computer, so it works with every AI and what you say never leaves this computer. You can check the text before sending.",
        "Dictez votre message au lieu de le taper. La voix est reconnue sur cet ordinateur : cela fonctionne avec toutes les IA et ce que vous dites ne le quitte jamais. Vous pouvez vérifier le texte avant de l’envoyer.",
    ),
    ("Turn on voice typing", "Activer la saisie vocale"),
    ("Not now", "Pas maintenant"),
    ("Voice typing", "Saisie vocale"),
    (
        "On this computer (free, private)",
        "Sur cet ordinateur (gratuit, privé)",
    ),
    ("With a connected AI", "Avec une IA connectée"),
    (
        "Connect OpenAI, Gemini or Grok, or an OpenAI-compatible service with a speech model, to use its speech service instead.",
        "Connectez OpenAI, Gemini ou Grok, ou un service compatible OpenAI avec un modèle vocal, pour utiliser son service vocal.",
    ),
    (
        "What you say is sent to that service to turn it into text, under your account.",
        "Ce que vous dites est envoyé à ce service pour être transcrit, avec votre compte.",
    ),
    ("Delete the model", "Supprimer le modèle"),
    (
        "Frees the space. It is downloaded again the next time you dictate.",
        "Libère l’espace. Il sera retéléchargé la prochaine fois que vous dicterez.",
    ),
    (
        "Speech is recognized right on this computer: it's free, works with every AI and what you say never leaves this computer. It needs a one-time download of a speech model ({size} MB).",
        "La voix est reconnue directement sur cet ordinateur : c’est gratuit, cela fonctionne avec toutes les IA et ce que vous dites ne le quitte jamais. Un modèle vocal doit être téléchargé une seule fois ({size} Mo).",
    ),
    ("Download ({size} MB)", "Télécharger ({size} Mo)"),
    ("Use {name} instead", "Utiliser {name} à la place"),
    ("With {name}", "Avec {name}"),
    (
        "✓ The speech model is on this computer ({size} MB). It works with every AI, and nothing you say leaves this computer.",
        "✓ Le modèle vocal est sur cet ordinateur ({size} Mo). Il fonctionne avec toutes les IA et rien de ce que vous dites ne le quitte.",
    ),
    ("Other model…", "Autre modèle…"),
    ("Model name", "Nom du modèle"),
    (
        "The first time you press the microphone button, ThermalPrint offers to download its speech model ({size} MB, once). After that, it works with every AI, offline, and nothing you say leaves this computer.",
        "La première fois que vous appuyez sur le bouton du micro, ThermalPrint propose de télécharger son modèle vocal ({size} Mo, une seule fois). Ensuite, cela fonctionne avec toutes les IA, hors ligne, et rien de ce que vous dites ne quitte cet ordinateur.",
    ),
    (
        "\"With a connected AI\" needs OpenAI, Gemini or Grok: Claude and AI apps on this computer can't turn speech into text.",
        "« Avec une IA connectée » nécessite OpenAI, Gemini ou Grok : Claude et les apps d’IA de cet ordinateur ne transcrivent pas la voix.",
    ),
    ("Add one…", "En ajouter un…"),
    (
        "Close window · ThermalPrint keeps running in the tray",
        "Fermer la fenêtre · ThermalPrint reste actif dans la zone de notification",
    ),
    ("Keep ThermalPrint running?", "Laisser ThermalPrint actif ?"),
    (
        "Keep running in the tray",
        "Rester dans la zone de notification",
    ),
    ("Quit ThermalPrint", "Quitter ThermalPrint"),
    (
        "Background printing is on, so closing the window keeps ThermalPrint running in the tray to print labels that arrive in the watch folder.",
        "L’impression en arrière-plan est activée : fermer la fenêtre laisse ThermalPrint actif dans la zone de notification pour imprimer les étiquettes qui arrivent dans le dossier surveillé.",
    ),
    (
        "To quit later, choose Quit in the tray menu or in the main menu. You can turn background printing off in Import & Convert, on the Automation tab.",
        "Pour quitter plus tard, choisissez Quitter dans le menu de la zone de notification ou dans le menu principal. Vous pouvez désactiver l’impression en arrière-plan dans Importer et convertir, onglet Automatisation.",
    ),
    (
        "Your {name} sign-in has run out. Open AI settings and press Connect next to {name}.",
        "Votre connexion à {name} a expiré. Ouvrez les réglages de l'IA et cliquez sur Connecter à côté de {name}.",
    ),
    ("Added a picture", "Image ajoutée"),
    ("Connecting your services…", "Connexion à vos services…"),
    ("Adding the picture…", "Ajout de l'image…"),
    ("Your AI", "Votre IA"),
    ("Connected services", "Services connectés"),
    ("Using {service}…", "Utilisation de {service}…"),
    (
        "Let the AI use your other apps while it works on labels, with every AI you set up. It uses a service only when you ask for it.",
        "Laissez l'IA utiliser vos autres applications pendant qu'elle travaille sur les étiquettes, avec chaque IA configurée. Elle n'utilise un service que si vous le demandez.",
    ),
    ("Signing in…", "Connexion en cours…"),
    ("✓ Connected", "✓ Connecté"),
    ("Connected, turned off", "Connecté, désactivé"),
    ("Not connected", "Non connecté"),
    ("Remove this service", "Retirer ce service"),
    ("Sign out", "Se déconnecter"),
    (
        "Forget the sign-in on this computer",
        "Oublier la connexion sur cet ordinateur",
    ),
    ("Use with AI", "Utiliser avec l'IA"),
    ("Sign in in your browser", "Se connecter dans le navigateur"),
    (
        "Finish signing in in your browser, then come back here.",
        "Terminez la connexion dans votre navigateur, puis revenez ici.",
    ),
    ("Open the page again", "Rouvrir la page"),
    ("Add a service", "Ajouter un service"),
    (
        "Services are reached straight from this computer, under your own account, and only while they're connected. Sign-ins are kept in your system's password store.",
        "Les services sont contactés directement depuis cet ordinateur, avec votre propre compte, et seulement tant qu'ils sont connectés. Les connexions sont conservées dans le trousseau de votre système.",
    ),
    (
        "Any service that offers an MCP server on the web. Its website gives the address, which often ends in /mcp.",
        "Tout service qui propose un serveur MCP sur le web. Son site indique l'adresse, qui se termine souvent par /mcp.",
    ),
    ("Such as My Shop", "Par exemple Ma boutique"),
    ("Key (optional)", "Clé (facultative)"),
    (
        "Only if the service gave you one",
        "Seulement si le service vous en a donné une",
    ),
    ("Add and connect", "Ajouter et connecter"),
    (
        "Enter the server's address, starting with https://",
        "Saisissez l'adresse du serveur, commençant par https://",
    ),
    (
        "✓ {name} is connected. Ask the AI to use it, such as \"put my {name} logo on this label\".",
        "✓ {name} est connecté. Demandez à l'IA de l'utiliser, par exemple : \"mets mon logo {name} sur cette étiquette\".",
    ),
    (
        "✓ {name} is connected with your key.",
        "✓ {name} est connecté avec votre clé.",
    ),
    (
        "Find your Canva designs and put them on labels, or let the AI make new designs in your Canva account.",
        "Retrouvez vos créations Canva et placez-les sur des étiquettes, ou laissez l'IA créer de nouveaux designs dans votre compte Canva.",
    ),
    (
        "Compare shipping rates, buy USPS, UPS, FedEx and other carrier labels, track packages, and print the labels on your thermal printer at 4 x 6 in. The AI asks before it buys a label.",
        "Comparez les tarifs d'expédition, achetez des étiquettes USPS, UPS, FedEx et d'autres transporteurs, suivez les colis et imprimez les étiquettes sur votre imprimante thermique en 4 x 6 in. L'IA demande avant d'acheter une étiquette.",
    ),
    (
        "Read your store's orders and products to make packing slips, shipping, product, price and barcode labels. The AI only reads your store; it never changes it.",
        "Lit les commandes et les produits de votre boutique pour faire des bons de livraison et des étiquettes d'expédition, de produit, de prix et de code-barres. L'IA lit seulement votre boutique ; elle ne la modifie jamais.",
    ),
    (
        "Read the items, prices, SKUs and stock in your Square catalog to make price tags, shelf labels and barcode stickers. The AI only reads your account; it never changes it.",
        "Lit les articles, prix, SKU et stocks de votre catalogue Square pour faire des étiquettes de prix, de rayon et de code-barres. L'IA lit seulement votre compte ; elle ne le modifie jamais.",
    ),
    (
        "Fill batch labels from the rows of your Airtable bases, such as addresses, inventory, asset tags or name badges.",
        "Remplissez des étiquettes en série avec les lignes de vos bases Airtable : adresses, inventaire, étiquettes d'inventaire ou badges.",
    ),
    ("Free account works", "Un compte gratuit suffit"),
    (
        "Free account works; you pay only for the labels you buy",
        "Un compte gratuit suffit ; vous ne payez que les étiquettes achetées",
    ),
    (
        "Connecting is free; you need a Shopify store (its free trial works)",
        "La connexion est gratuite ; il faut une boutique Shopify (l'essai gratuit suffit)",
    ),
    (
        "ThermalPrint is free. If a service needs a paid plan, you pay the service, never ThermalPrint.",
        "ThermalPrint est gratuit. Si un service demande un abonnement payant, vous payez le service, jamais ThermalPrint.",
    ),
    (
        "Enter your store and its app's keys",
        "Saisissez votre boutique et les clés de son app",
    ),
    (
        "Shopify asks for a small app of your own, made once in your store. It's free and takes about five minutes:",
        "Shopify demande une petite app à vous, créée une fois dans votre boutique. C'est gratuit et cela prend environ cinq minutes :",
    ),
    (
        "1. Open the Shopify Dev Dashboard (dev.shopify.com) with your store's account and create an app named ThermalPrint.",
        "1. Ouvrez le Dev Dashboard de Shopify (dev.shopify.com) avec le compte de votre boutique et créez une app nommée ThermalPrint.",
    ),
    (
        "2. Create a version of the app with the scopes read_orders and read_products, and release it.",
        "2. Créez une version de l'app avec les autorisations read_orders et read_products, puis publiez-la.",
    ),
    (
        "3. On the app's overview page, press Install app and choose your store.",
        "3. Sur la page d'aperçu de l'app, appuyez sur Install app et choisissez votre boutique.",
    ),
    (
        "4. Copy the Client ID and Client secret from the app's Settings and paste them here.",
        "4. Copiez le Client ID et le Client secret depuis les paramètres (Settings) de l'app et collez-les ici.",
    ),
    ("Open the Dev Dashboard", "Ouvrir le Dev Dashboard"),
    ("Step-by-step guide", "Guide pas à pas"),
    ("Store", "Boutique"),
    ("Client ID", "Client ID"),
    ("Client secret", "Client secret"),
    (
        "Or an Admin API access token (shpat_…)",
        "Ou un jeton d'accès Admin API (shpat_…)",
    ),
    (
        "The AI wants to print {copies} copies of a label from a connected service on {printer}.",
        "L'IA veut imprimer {copies} exemplaires d'une étiquette d'un service connecté sur {printer}.",
    ),
];

const PT: &[(&str, &str)] = &[
    ("Check label", "Verificar etiqueta"),
    (
        "Compare barcodes in the original and prepared label",
        "Comparar os códigos de barras no original e na etiqueta preparada",
    ),
    ("Checking barcodes…", "Verificando códigos de barras…"),
    (
        "{matched} matched, {missing} missing or unreadable. Check the crop and label size.",
        "Correspondências: {matched}. Ausentes ou ilegíveis: {missing}. Verifique o recorte e o tamanho da etiqueta.",
    ),
    (
        "Matching barcode values ({count}). Scan a test print to confirm.",
        "Valores de códigos de barras correspondentes ({count}). Escaneie uma impressão de teste para confirmar.",
    ),
    (
        "No barcode could be read in the original. The label could not be verified.",
        "Nenhum código de barras pôde ser lido no original. Não foi possível verificar a etiqueta.",
    ),
    ("Show code locations", "Mostrar a localização dos códigos"),
    (
        "Label Check could not finish. Try again.",
        "Não foi possível concluir a verificação da etiqueta. Tente novamente.",
    ),
    ("Assist Crop", "Recorte assistido"),
    (
        "Use local text recognition to suggest a shipping label region",
        "Usar o reconhecimento de texto local para sugerir uma área da etiqueta de envio",
    ),
    (
        "Looking for shipping label text…",
        "Procurando texto da etiqueta de envio…",
    ),
    (
        "The blue outline on the original page shows the suggested crop.",
        "O contorno azul na página original mostra o recorte sugerido.",
    ),
    ("Use suggested crop", "Usar recorte sugerido"),
    ("Dismiss suggestion", "Dispensar sugestão"),
    (
        "No clear shipping label found. Choose a region or adjust the crop manually.",
        "Nenhuma etiqueta de envio foi identificada com clareza. Escolha uma área ou ajuste o recorte manualmente.",
    ),
    (
        "Install Tesseract with English language data and make it available on PATH to use Assist Crop.",
        "Instale o Tesseract com os dados de idioma em inglês e adicione-o ao PATH para usar o recorte assistido.",
    ),
    (
        "Tesseract could not read the page. Check that its English language data is installed.",
        "O Tesseract não conseguiu ler a página. Verifique se os dados de idioma em inglês estão instalados.",
    ),
    (
        "Could not read the OCR result.",
        "Não foi possível ler o resultado do reconhecimento de texto.",
    ),
    ("No matches", "Nenhum resultado"),
    ("Open ThermalPrint", "Abrir o ThermalPrint"),
    ("Check barcodes", "Verificar códigos"),
    ("Background printing", "Impressão em segundo plano"),
    (
        "Keep running when the window is closed",
        "Continuar em execução ao fechar a janela",
    ),
    (
        "The tray menu opens ThermalPrint, pauses automatic printing, or quits. Your computer must be awake.",
        "O menu da bandeja abre o ThermalPrint, pausa a impressão automática ou encerra o aplicativo. O computador precisa estar ligado e ativo.",
    ),
    ("Start at login", "Iniciar com a sessão"),
    (
        "Automatic printing checks file contents to prevent repeat prints, even after a file is renamed.",
        "A impressão automática verifica o conteúdo dos arquivos para evitar impressões repetidas, mesmo que o arquivo seja renomeado.",
    ),
    (
        "Clear duplicate protection…",
        "Limpar proteção contra duplicatas…",
    ),
    (
        "Clear duplicate protection?",
        "Limpar proteção contra duplicatas?",
    ),
    (
        "Previously printed files can print automatically again if they arrive in the watch folder.",
        "Arquivos já impressos poderão ser impressos automaticamente de novo se chegarem à pasta monitorada.",
    ),
    (
        "Clear duplicate protection",
        "Limpar proteção contra duplicatas",
    ),
    (
        "Printer setup assistant",
        "Assistente de configuração da impressora",
    ),
    (
        "Set up printer and label stock",
        "Configurar impressora e etiquetas",
    ),
    ("Next", "Avançar"),
    ("Print one test label", "Imprimir uma etiqueta de teste"),
    ("Close assistant", "Fechar assistente"),
    ("Saved label stock", "Etiquetas salvas"),
    ("Stock profile name", "Nome do perfil de etiquetas"),
    ("Save stock profile", "Salvar perfil de etiquetas"),
    ("Reprint…", "Reimprimir…"),
    (
        "Review and reprint with the recorded settings",
        "Revisar e reimprimir com os ajustes registrados",
    ),
    ("Reprint label?", "Reimprimir etiqueta?"),
    (
        "This sends another print job using the recorded settings.",
        "Isto envia outro trabalho de impressão com os ajustes registrados.",
    ),
    ("Reprint", "Reimprimir"),
    ("Cable flag", "Bandeira para cabo"),
    (
        "Matching cable IDs on both sides of a fold",
        "Identificações iguais nos dois lados da dobra",
    ),
    ("Price and barcode", "Preço e código de barras"),
    (
        "Product, price, and scannable stock code",
        "Produto, preço e código de estoque legível por leitor",
    ),
    ("Shelf barcode", "Código de prateleira"),
    (
        "Shelf location with a stock barcode",
        "Localização na prateleira com código de barras de estoque",
    ),
    ("Small product QR", "QR pequeno de produto"),
    (
        "Compact product details and QR code",
        "Dados compactos do produto e código QR",
    ),
    ("Printing", "Imprimindo"),
    (
        "Print labels automatically?",
        "Imprimir etiquetas automaticamente?",
    ),
    (
        "Every label that lands in the watch folder will print by itself, without you pressing Print. A folder used only for labels is safest.",
        "Cada etiqueta que chegar à pasta monitorada será impressa sozinha, sem você clicar em Imprimir. O mais seguro é usar uma pasta só para etiquetas.",
    ),
    (
        "This looks like your Downloads folder: an invoice or any other PDF saved there could print too. A separate folder just for labels is safer.",
        "Esta parece ser a sua pasta de Downloads: uma fatura ou qualquer outro PDF salvo nela também poderia ser impresso. É mais seguro usar uma pasta separada só para etiquetas.",
    ),
    (
        "Only single-page labels whose crop needs no review print. Each one waits 5 seconds with a Cancel button, and Pause stops everything.",
        "Só são impressas etiquetas de uma página cujo recorte não precisa de revisão. Cada uma espera 5 segundos com um botão Cancelar, e Pausar interrompe tudo.",
    ),
    ("Turn on", "Ativar"),
    ("auto-print paused", "impressão automática pausada"),
    ("auto-print on", "impressão automática ativada"),
    ("Resume auto-print", "Retomar impressão automática"),
    ("Pause auto-print", "Pausar impressão automática"),
    (
        "Stop or restart printing labels by themselves. Waiting labels stay in the queue.",
        "Interrompe ou retoma a impressão automática de etiquetas. As etiquetas em espera continuam na fila.",
    ),
    (
        "Print labels automatically",
        "Imprimir etiquetas automaticamente",
    ),
    (
        "Print labels that land in this folder by themselves. Only single-page labels whose crop needs no review print; the rest wait in the queue. Off until you turn it on.",
        "Imprime sozinho as etiquetas que chegam a esta pasta. Só são impressas etiquetas de uma página cujo recorte não precisa de revisão; as demais esperam na fila. Desativado até você ativar.",
    ),
    ("Only files named", "Somente arquivos chamados"),
    (
        "Leave empty to print every label. Use * for any letters and ? for one letter; separate several names with commas.",
        "Deixe vazio para imprimir todas as etiquetas. Use * para quaisquer caracteres e ? para um caractere; separe vários nomes com vírgulas.",
    ),
    (
        "File names that print automatically",
        "Nomes de arquivos impressos automaticamente",
    ),
    ("Most per minute", "Máximo por minuto"),
    (
        "A burst of files cannot print more labels than this in one minute; the rest wait.",
        "Uma leva de arquivos não pode imprimir mais etiquetas do que isto em um minuto; o restante espera.",
    ),
    (
        "Most labels printed automatically per minute",
        "Máximo de etiquetas impressas automaticamente por minuto",
    ),
    ("Safe margin", "Margem de segurança"),
    (
        "Keep content this far from the label's edge. It is shaded on the canvas and objects inside it are flagged, even when the printer's driver reports no unprintable border. It is remembered for each printer.",
        "Mantenha o conteúdo a esta distância da borda da etiqueta. A área é sombreada na área de desenho e os objetos dentro dela são sinalizados, mesmo quando o driver da impressora não informa nenhuma borda não imprimível. O valor é lembrado para cada impressora.",
    ),
    (
        "Safe margin in millimeters",
        "Margem de segurança em milímetros",
    ),
    (
        "These objects reach into the unprintable border or your safe margin and may be cut off:",
        "Estes objetos invadem a borda não imprimível ou a sua margem de segurança e podem ser cortados:",
    ),
    (
        "Choose a printer in Print Center to see its unprintable border, or set a safe margin in the View menu.",
        "Escolha uma impressora na Central de impressão para ver a borda não imprimível dela, ou defina uma margem de segurança no menu Exibir.",
    ),
    (
        "Select printer media in Print Center to see its unprintable border, or set a safe margin in the View menu.",
        "Selecione a mídia da impressora na Central de impressão para ver a borda não imprimível, ou defina uma margem de segurança no menu Exibir.",
    ),
    (
        "Choose media that matches this label's size to see the printer's unprintable border, or set a safe margin in the View menu.",
        "Escolha uma mídia que corresponda ao tamanho desta etiqueta para ver a borda não imprimível da impressora, ou defina uma margem de segurança no menu Exibir.",
    ),
    (
        "The printer's driver reports no unprintable border for this media. Set a safe margin in the View menu to keep content away from the edge.",
        "O driver da impressora não informa nenhuma borda não imprimível para esta mídia. Defina uma margem de segurança no menu Exibir para manter o conteúdo longe da borda.",
    ),
    (
        "Keeps designs this far from the label's edge. Use it when your printer cuts off the edges but its driver reports no unprintable border. It is remembered for each printer.",
        "Mantém os desenhos a esta distância da borda da etiqueta. Use quando a impressora corta as bordas, mas o driver não informa nenhuma borda não imprimível. O valor é lembrado para cada impressora.",
    ),
    ("Logo in the center", "Logotipo no centro"),
    (
        "A logo hides part of the code. ThermalPrint keeps it small enough, and uses the highest error correction, so phones can still scan it.",
        "Um logotipo encobre parte do código. O ThermalPrint o mantém pequeno o bastante e usa a maior correção de erros, para que celulares ainda consigam lê-lo.",
    ),
    ("Add logo…", "Adicionar logotipo…"),
    ("Change logo…", "Trocar logotipo…"),
    ("Remove logo", "Remover logotipo"),
    ("Choose a saved logo", "Escolher um logotipo salvo"),
    ("Logo size", "Tamanho do logotipo"),
    (
        "The share of the code's width that is cleared for the logo",
        "A parte da largura do código que é liberada para o logotipo",
    ),
    (
        "Largest size that scans reliably:",
        "Maior tamanho com leitura confiável:",
    ),
    (
        "Error correction is set to High while a logo is used.",
        "A correção de erros fica em Alta enquanto houver um logotipo.",
    ),
    (
        "The code is small for a logo. Make it at least this wide:",
        "O código é pequeno para um logotipo. Use pelo menos esta largura:",
    ),
    ("No printer selected", "Nenhuma impressora selecionada"),
    (
        "No recent documents yet. Labels you open will appear here.",
        "Ainda não há documentos recentes. As etiquetas que você abrir aparecerão aqui.",
    ),
    ("Reviewed", "Revisada"),
    (
        "Print this label (Ctrl+P)",
        "Imprimir esta etiqueta (Ctrl+P)",
    ),
    ("Add a label first", "Adicione uma etiqueta primeiro"),
    (
        "The preview is still being prepared",
        "A pré-visualização ainda está sendo preparada",
    ),
    (
        "The label would be clipped. Adjust the layout",
        "A etiqueta seria cortada. Ajuste o layout",
    ),
    (
        "Tick Reviewed once you have checked the crop",
        "Marque Revisada depois de conferir o recorte",
    ),
    (
        "Wait for the current operation to finish",
        "Aguarde a operação atual terminar",
    ),
    ("Undo", "Desfazer"),
    ("Dismiss", "Dispensar"),
    ("Watching", "Monitorando"),
    ("Hide this", "Ocultar"),
    ("Turn watching back on", "Reativar o monitoramento"),
    ("Recent messages", "Mensagens recentes"),
    ("Show recent messages", "Mostrar mensagens recentes"),
    ("Add from Processed…", "Adicionar da pasta Processed…"),
    (
        "Keep going if a label fails",
        "Continuar se uma etiqueta falhar",
    ),
    ("Open Import & Convert", "Abrir Importar e converter"),
    ("Messages", "Mensagens"),
    ("Will print", "Será impresso"),
    (
        "Labels added from now on count as reviewed, so Print all does not wait for you to check each crop. Turn this on only for labels whose layout you trust.",
        "As etiquetas adicionadas a partir de agora contam como revisadas, para que Imprimir tudo não espere você conferir cada recorte. Ative isto apenas para etiquetas em cujo layout você confia.",
    ),
    (
        "Choose labels from the Processed folder to print them again",
        "Escolha etiquetas da pasta Processed para imprimi-las de novo",
    ),
    (
        "Print all skips a label that fails and continues with the rest. Failed labels stay in the queue.",
        "Imprimir tudo pula a etiqueta que falhar e continua com as demais. As etiquetas com falha ficam na fila.",
    ),
    ("Nothing yet", "Nada ainda"),
    ("Current printer", "Impressora atual"),
    (
        "Printer for watched labels",
        "Impressora para etiquetas monitoradas",
    ),
    (
        "Skip review for automatic crops",
        "Dispensar revisão em recortes automáticos",
    ),
    ("Get ready to print", "Prepare-se para imprimir"),
    (
        "Choose your label printer in Import & Convert",
        "Escolha a impressora de etiquetas em Importar e converter",
    ),
    (
        "Add your label printer in your system settings, then reopen the app",
        "Adicione a impressora de etiquetas nas configurações do sistema e reabra o aplicativo",
    ),
    (
        "Choose the label size your printer has loaded",
        "Escolha o tamanho de etiqueta carregado na impressora",
    ),
    (
        "Optional: watch a folder such as Downloads so new labels appear by themselves",
        "Opcional: monitore uma pasta, como Downloads, para que etiquetas novas apareçam sozinhas",
    ),
    ("Restore your last queue?", "Restaurar a última fila?"),
    (
        "Move printed labels to a Processed folder",
        "Mover etiquetas impressas para uma pasta Processed",
    ),
    (
        "After printing, labels from the watch folder are removed from the queue and moved into a Processed folder inside it. Labels added from elsewhere are not moved.",
        "Depois de impressas, as etiquetas da pasta monitorada são removidas da fila e movidas para uma pasta Processed dentro dela. Etiquetas adicionadas de outros lugares não são movidas.",
    ),
    (
        "Name processed labels by date and recipient",
        "Nomear etiquetas processadas por data e destinatário",
    ),
    (
        "Moved labels are renamed to the print date and the ship-to name, such as 2026-12-14_Jane_Doe.pdf. Spaces in the name become underscores. A label whose name cannot be read keeps its own file name.",
        "As etiquetas movidas são renomeadas com a data de impressão e o nome do destinatário, como 2026-12-14_Jane_Doe.pdf. Os espaços no nome viram sublinhados. Uma etiqueta cujo nome não pode ser lido mantém o próprio nome de arquivo.",
    ),
    ("About ThermalPrint", "Sobre o ThermalPrint"),
    ("Add labels…", "Adicionar etiquetas…"),
    ("Advanced driver resolution", "Resolução avançada do driver"),
    ("Copies", "Cópias"),
    ("Height", "Altura"),
    ("Width", "Largura"),
    ("W", "L"),
    ("H", "A"),
    (
        "Import PDF or image labels (Ctrl+O)",
        "Importar etiquetas em PDF ou imagem (Ctrl+O)",
    ),
    ("Printing service: CUPS", "Serviço de impressão: CUPS"),
    (
        "Refresh available CUPS printers",
        "Atualizar impressoras CUPS disponíveis",
    ),
    ("Rendering DPI", "DPI de renderização"),
    ("Save", "Salvar"),
    ("Serial variable", "Variável de série"),
    (
        "Swap label width and height",
        "Trocar largura e altura da etiqueta",
    ),
    ("Swap portrait / landscape", "Alternar retrato / paisagem"),
    ("Templates", "Modelos"),
    ("Zoom in", "Ampliar"),
    ("Zoom out", "Reduzir"),
    (
        "A successful submission means CUPS accepted the job; check physical output and barcode readability.",
        "Um envio bem-sucedido significa que o CUPS aceitou o trabalho; confira a impressão e a leitura dos códigos de barras.",
    ),
    ("Actual size", "Tamanho real"),
    (
        "Add new PDF and image labels automatically when they appear in a folder, such as Downloads. Files already there when you turn this on are ignored; labels saved while ThermalPrint is closed are added when it opens.",
        "Adiciona automaticamente novas etiquetas em PDF e imagem quando aparecem em uma pasta, como Downloads. Os arquivos que já estiverem lá quando você ativar são ignorados; etiquetas salvas com o ThermalPrint fechado são adicionadas quando ele abre.",
    ),
    ("Alignment", "Alinhamento"),
    ("Back", "Voltar"),
    ("Backward", "Para trás"),
    (
        "Barcode or QR code content",
        "Conteúdo do código de barras ou QR",
    ),
    (
        "Black-and-white threshold (advanced)",
        "Limiar de preto e branco (avançado)",
    ),
    ("Bold", "Negrito"),
    ("Cancel", "Cancelar"),
    ("Center", "Centro"),
    (
        "Check CUPS job status",
        "Verificar status do trabalho no CUPS",
    ),
    (
        "Check jobs submitted to the selected CUPS printer",
        "Verificar os trabalhos enviados à impressora CUPS selecionada",
    ),
    (
        "Check jobs submitted to the selected printer",
        "Verificar os trabalhos enviados à impressora selecionada",
    ),
    (
        "Check the original crop, then confirm it in the left panel.",
        "Confira o recorte original e confirme no painel esquerdo.",
    ),
    (
        "Choose a printer in Print Center first.",
        "Primeiro escolha uma impressora na Central de impressão.",
    ),
    (
        "Choose a printer in Print Center to print this design. Export is available without a printer.",
        "Escolha uma impressora na Central de impressão para imprimir este desenho. A exportação está disponível sem impressora.",
    ),
    ("Choose folder…", "Escolher pasta…"),
    ("Clear", "Limpar"),
    ("Clear history", "Limpar histórico"),
    ("Close", "Fechar"),
    ("Copy version information", "Copiar informações da versão"),
    ("Credits and license", "Créditos e licença"),
    ("Custom scale", "Escala personalizada"),
    (
        "Default processing preserves tones. Thresholding can damage fine barcode detail.",
        "O processamento padrão preserva os tons. O limiar pode danificar detalhes finos de códigos de barras.",
    ),
    ("Delete", "Excluir"),
    (
        "Delete all selected objects",
        "Excluir todos os objetos selecionados",
    ),
    ("Delete selected", "Excluir selecionados"),
    ("Delete selected objects", "Excluir objetos selecionados"),
    (
        "Design a custom label or prepare a downloaded shipping label.",
        "Crie uma etiqueta personalizada ou prepare uma etiqueta de envio baixada.",
    ),
    (
        "Design and prepare thermal labels for Linux.",
        "Crie e prepare etiquetas térmicas no Linux.",
    ),
    (
        "Design and prepare thermal labels for macOS.",
        "Crie e prepare etiquetas térmicas no macOS.",
    ),
    ("Discard", "Descartar"),
    (
        "Drag to draw. Drag inside to move; drag a corner to resize. Crop coordinates refer to the original page.",
        "Arraste para desenhar. Arraste dentro para mover; arraste um canto para redimensionar. As coordenadas do recorte referem-se à página original.",
    ),
    (
        "Drag to move · square to resize · circle to rotate · Shift: 15°",
        "Arraste para mover · quadrado redimensiona · círculo gira · Shift: 15°",
    ),
    (
        "Drag to rotate freely. Hold Shift to snap to 15°.",
        "Arraste para girar livremente. Segure Shift para ajustar em passos de 15°.",
    ),
    ("Driver default resolution", "Resolução padrão do driver"),
    (
        "Drop PDFs or images to build a print queue",
        "Solte PDFs ou imagens para montar uma fila de impressão",
    ),
    (
        "Drop a downloaded label anywhere.",
        "Solte uma etiqueta baixada em qualquer lugar.",
    ),
    ("Duplicate", "Duplicar"),
    (
        "Duplicate selected objects (Ctrl+D)",
        "Duplicar objetos selecionados (Ctrl+D)",
    ),
    (
        "Embedded image. Resize with W/H or the canvas handle.",
        "Imagem incorporada. Redimensione com L/A ou pela alça na área de desenho.",
    ),
    (
        "Enter your real product code or reference",
        "Digite o código ou a referência real do produto",
    ),
    (
        "Every row is checked first; nothing prints if a row has a problem.",
        "Todas as linhas são verificadas antes; nada é impresso se alguma tiver problema.",
    ),
    ("Explore ThermalPrint", "Conheça o ThermalPrint"),
    ("Export", "Exportar"),
    (
        "Export the prepared label as PDF",
        "Exportar a etiqueta preparada como PDF",
    ),
    (
        "Export the prepared label as PNG",
        "Exportar a etiqueta preparada como PNG",
    ),
    ("File", "Arquivo"),
    ("Filled", "Preenchido"),
    (
        "Fit label to canvas and reset panning",
        "Ajustar a etiqueta à área de desenho e redefinir a posição",
    ),
    (
        "Fit label to the preview area",
        "Ajustar a etiqueta à área de pré-visualização",
    ),
    ("Fit within paper", "Ajustar ao papel"),
    ("Focus canvas", "Focar na área de desenho"),
    ("Font size in points", "Tamanho da fonte em pontos"),
    ("Forward", "Para frente"),
    (
        "From any marketplace or carrier. No account needed.",
        "De qualquer loja virtual ou transportadora. Sem conta.",
    ),
    (
        "Hide navigation and properties to expand the canvas",
        "Ocultar navegação e propriedades para ampliar a área de desenho",
    ),
    ("Horizontal", "Horizontal"),
    (
        "Horizontal print offset in millimeters",
        "Deslocamento horizontal de impressão em milímetros",
    ),
    (
        "I checked the crop and barcode edges",
        "Conferi o recorte e as bordas dos códigos de barras",
    ),
    (
        "If the loaded paper matches the printer media, match the output below. Otherwise select media that matches the label size you want.",
        "Se o papel carregado corresponder à mídia da impressora, ajuste a saída abaixo. Caso contrário, selecione uma mídia do tamanho de etiqueta que você quer.",
    ),
    (
        "If the loaded paper matches the printer media, use the button below. To keep the current label size, choose matching media in Print Center instead.",
        "Se o papel carregado corresponder à mídia da impressora, use o botão abaixo. Para manter o tamanho atual da etiqueta, escolha uma mídia correspondente na Central de impressão.",
    ),
    ("Job status", "Status do trabalho"),
    ("Label", "Etiqueta"),
    (
        "Label height in millimeters",
        "Altura da etiqueta em milímetros",
    ),
    ("Label name", "Nome da etiqueta"),
    (
        "Label setup (no selection)",
        "Configuração da etiqueta (sem seleção)",
    ),
    ("Label stock", "Mídia de etiquetas"),
    (
        "Label width in millimeters",
        "Largura da etiqueta em milímetros",
    ),
    ("Labels, ready to go.", "Etiquetas prontas para usar."),
    ("Left", "Esquerda"),
    ("MIT License", "Licença MIT"),
    ("Main menu", "Menu principal"),
    (
        "Match label to printer media",
        "Ajustar etiqueta à mídia da impressora",
    ),
    (
        "Match output to printer media",
        "Ajustar saída à mídia da impressora",
    ),
    ("More from the author", "Mais do autor"),
    (
        "Move label earlier in the print queue",
        "Mover a etiqueta para antes na fila de impressão",
    ),
    (
        "Move label later in the print queue",
        "Mover a etiqueta para depois na fila de impressão",
    ),
    (
        "Move object one layer backward",
        "Mover o objeto uma camada para trás",
    ),
    (
        "Move object one layer forward",
        "Mover o objeto uma camada para frente",
    ),
    ("New label", "Nova etiqueta"),
    ("No folder chosen", "Nenhuma pasta escolhida"),
    (
        "No printer selected. Export is available without a printer.",
        "Nenhuma impressora selecionada. A exportação está disponível sem impressora.",
    ),
    ("Object", "Objeto"),
    (
        "Object height in millimeters",
        "Altura do objeto em milímetros",
    ),
    (
        "Object horizontal position in millimeters",
        "Posição horizontal do objeto em milímetros",
    ),
    ("Object text", "Texto do objeto"),
    (
        "Object vertical position in millimeters",
        "Posição vertical do objeto em milímetros",
    ),
    (
        "Object width in millimeters",
        "Largura do objeto em milímetros",
    ),
    ("Open", "Abrir"),
    (
        "Open a saved label design",
        "Abrir um desenho de etiqueta salvo",
    ),
    ("Open import queue", "Abrir fila de importação"),
    (
        "Open imported labels for review",
        "Abrir etiquetas importadas para revisão",
    ),
    (
        "Open this label for review",
        "Abrir esta etiqueta para revisão",
    ),
    ("Original / crop", "Original / recorte"),
    (
        "Output label proportions",
        "Proporções da etiqueta de saída",
    ),
    ("Output label size", "Tamanho da etiqueta de saída"),
    ("Output settings", "Configurações de saída"),
    ("Page", "Página"),
    ("Prepare your label", "Prepare sua etiqueta"),
    ("Preview row", "Linha da pré-visualização"),
    ("Preview row number", "Número da linha da pré-visualização"),
    (
        "Preview the final label as it will print",
        "Pré-visualizar a etiqueta final como será impressa",
    ),
    ("Print", "Imprimir"),
    ("Print Center", "Central de impressão"),
    ("Print alignment test", "Teste de alinhamento"),
    ("Print label   Ctrl+P", "Imprimir etiqueta   Ctrl+P"),
    (
        "Print label using the selected printer",
        "Imprimir a etiqueta na impressora selecionada",
    ),
    (
        "Print one label per row of a spreadsheet, filling ${column} placeholders",
        "Imprime uma etiqueta por linha de uma planilha, preenchendo os campos ${column}",
    ),
    ("Print using raw ZPL", "Imprimir com ZPL bruto"),
    ("Printer & media", "Impressora e mídia"),
    ("Printer queue", "Fila da impressora"),
    ("Printer resolution", "Resolução da impressora"),
    ("Printer status", "Status da impressora"),
    ("Printing terms", "Termos de impressão"),
    (
        "Prints a ruler label with a 1 mm border so you can measure the offset",
        "Imprime uma etiqueta com régua e borda de 1 mm para você medir o deslocamento",
    ),
    ("Properties", "Propriedades"),
    ("Properties panel", "Painel de propriedades"),
    (
        "Put ${column} placeholders in text, barcode, and QR content. Each row of your spreadsheet becomes one label.",
        "Coloque campos ${column} no texto, no código de barras e no conteúdo QR. Cada linha da planilha vira uma etiqueta.",
    ),
    ("QR code content", "Conteúdo do código QR"),
    ("QR content", "Conteúdo QR"),
    ("Queue & diagnostics", "Fila e diagnóstico"),
    ("Quit", "Sair"),
    (
        "Raw ZPL: verify printer compatibility and loaded label size.",
        "ZPL bruto: confira a compatibilidade da impressora e o tamanho da etiqueta carregada.",
    ),
    ("Recent documents", "Documentos recentes"),
    ("Recent prints", "Impressões recentes"),
    ("Redo (Ctrl+Y)", "Refazer (Ctrl+Y)"),
    ("Refresh printers", "Atualizar impressoras"),
    (
        "Remove this label from the import queue",
        "Remover esta etiqueta da fila de importação",
    ),
    (
        "Requires a ZPL-compatible printer and raw CUPS queue.",
        "Requer uma impressora compatível com ZPL e uma fila CUPS bruta.",
    ),
    ("Reset offset", "Redefinir deslocamento"),
    (
        "Reset the crop to use the entire original page",
        "Redefinir o recorte para usar a página original inteira",
    ),
    ("Reset to entire page", "Usar a página inteira"),
    ("Right", "Direita"),
    ("Rotate", "Girar"),
    ("Rotation", "Rotação"),
    ("Save as…", "Salvar como…"),
    ("Save changes?", "Salvar alterações?"),
    ("Save design (Ctrl+S)", "Salvar desenho (Ctrl+S)"),
    (
        "Save your changes to keep them, or discard them to continue.",
        "Salve as alterações para mantê-las, ou descarte-as para continuar.",
    ),
    (
        "Select an object on the canvas.",
        "Selecione um objeto na área de desenho.",
    ),
    ("Select label object", "Selecionar objeto da etiqueta"),
    (
        "Select printer media in Print Center before printing.",
        "Selecione a mídia da impressora na Central de impressão antes de imprimir.",
    ),
    (
        "Set the canvas dimensions to the selected printer stock. Object sizes and positions are preserved; Ctrl+Z undoes this change.",
        "Define a área de desenho com as dimensões da mídia da impressora selecionada. Tamanhos e posições dos objetos são mantidos; Ctrl+Z desfaz a alteração.",
    ),
    (
        "Set up your printer and check your next print run.",
        "Configure a impressora e confira a próxima impressão.",
    ),
    (
        "Settings above are remembered for each printer. Use the offset if labels print slightly off-center.",
        "As configurações acima são lembradas para cada impressora. Use o deslocamento se as etiquetas saírem um pouco descentralizadas.",
    ),
    (
        "Shape stroke width in millimeters",
        "Espessura do contorno da forma em milímetros",
    ),
    (
        "Shift-click to select multiple objects. Use Ctrl+C/V, Ctrl+D, Delete, Ctrl+Z/Y.",
        "Shift+clique seleciona vários objetos. Use Ctrl+C/V, Ctrl+D, Delete, Ctrl+Z/Y.",
    ),
    ("Show grid", "Mostrar grade"),
    ("Show value below bars", "Mostrar o valor abaixo das barras"),
    ("Snap to grid", "Ajustar à grade"),
    (
        "Text · ${date} and ${serial} are dynamic",
        "Texto · ${date} e ${serial} são dinâmicos",
    ),
    ("Thermal label", "Etiqueta térmica"),
    (
        "These dimensions control the output and stock preview. Match them to the printer media size above.",
        "Estas dimensões controlam a saída e a pré-visualização da mídia. Faça-as coincidir com o tamanho da mídia da impressora acima.",
    ),
    (
        "This row cannot be previewed. Printing will report the problem.",
        "Não é possível pré-visualizar esta linha. A impressão informará o problema.",
    ),
    ("Undo (Ctrl+Z)", "Desfazer (Ctrl+Z)"),
    (
        "Update the output width and height to match the selected printer stock",
        "Atualiza largura e altura de saída para a mídia da impressora selecionada",
    ),
    ("Vertical", "Vertical"),
    (
        "Vertical print offset in millimeters",
        "Deslocamento vertical de impressão em milímetros",
    ),
    ("View", "Exibir"),
    (
        "View the next label (Alt+Right)",
        "Ver a próxima etiqueta (Alt+Direita)",
    ),
    (
        "View the original document and adjust the crop",
        "Ver o documento original e ajustar o recorte",
    ),
    (
        "View the previous label (Alt+Left)",
        "Ver a etiqueta anterior (Alt+Esquerda)",
    ),
    ("WORKSPACE", "ÁREA DE TRABALHO"),
    ("Watch a folder", "Monitorar uma pasta"),
    ("Watch for new labels", "Monitorar novas etiquetas"),
    (
        "Your label has unsaved changes.",
        "Sua etiqueta tem alterações não salvas.",
    ),
    ("Your label workspace", "Seu espaço de etiquetas"),
    ("Home", "Início"),
    ("Label Designer", "Editor de etiquetas"),
    ("Import & Convert", "Importar e converter"),
    (
        "Open your workspace and label templates",
        "Abrir a área de trabalho e os modelos de etiqueta",
    ),
    (
        "Create and edit a custom label",
        "Criar e editar uma etiqueta personalizada",
    ),
    (
        "Import, crop, and prepare existing labels",
        "Importar, recortar e preparar etiquetas existentes",
    ),
    (
        "Configure printer, stock, and queue settings",
        "Configurar impressora, mídia e fila",
    ),
    ("Create a label", "Crie uma etiqueta"),
    ("Build something of your own", "Faça algo do seu jeito"),
    (
        "Add text, shapes, barcodes and QR codes to a precisely sized canvas.",
        "Adicione texto, formas, códigos de barras e códigos QR em uma área de desenho com tamanho exato.",
    ),
    ("Create new label", "Criar nova etiqueta"),
    ("Import & convert", "Importar e converter"),
    (
        "Get existing labels ready to print",
        "Deixe etiquetas existentes prontas para imprimir",
    ),
    (
        "Open PDFs or images, remove instructions, review crops, then print in order.",
        "Abra PDFs ou imagens, remova instruções, revise os recortes e imprima em ordem.",
    ),
    ("Open existing labels", "Abrir etiquetas existentes"),
    ("Project & source code", "Projeto e código-fonte"),
    (
        "Documentation, releases, and source",
        "Documentação, versões e código-fonte",
    ),
    ("Report an issue", "Relatar um problema"),
    (
        "Share a bug or suggest an improvement",
        "Informe um erro ou sugira uma melhoria",
    ),
    ("Created by", "Criado por"),
    (
        "Free to use, modify, and share",
        "Livre para usar, modificar e compartilhar",
    ),
    ("Thermal labels", "Etiquetas térmicas"),
    ("Linux app", "Aplicativo Linux"),
    ("macOS app", "Aplicativo macOS"),
    ("Check for updates", "Procurar atualizações"),
    (
        "Once a day, look on GitHub for a newer version of ThermalPrint",
        "Uma vez por dia, procurar no GitHub uma versão mais nova do ThermalPrint",
    ),
    (
        "Version {version} is available",
        "A versão {version} está disponível",
    ),
    (
        "Open the download page for the new version",
        "Abrir a página de download da nova versão",
    ),
    ("Open source", "Código aberto"),
    ("Version copied", "Versão copiada"),
    (
        "Power tools for your desktop",
        "Ferramentas avançadas para o seu desktop",
    ),
    ("Battery health for GNOME", "Saúde da bateria para GNOME"),
    ("Version", "Versão"),
    ("Preparing", "Preparando"),
    (
        "Wait for the current operation to finish.",
        "Aguarde a operação atual terminar.",
    ),
    ("Add a label", "Adicione uma etiqueta"),
    (
        "Import a PDF or image to start preparing a print.",
        "Importe um PDF ou imagem para começar a preparar a impressão.",
    ),
    ("Adjust the layout", "Ajuste o layout"),
    (
        "The label would be clipped. Use Fit within paper or change the output dimensions.",
        "A etiqueta seria cortada. Use Ajustar ao papel ou altere as dimensões de saída.",
    ),
    ("Review the crop", "Revise o recorte"),
    (
        "Check the original crop and barcode edges, then confirm the review in Extract.",
        "Confira o recorte original e as bordas dos códigos de barras e confirme a revisão em Extrair.",
    ),
    ("Preparing preview", "Preparando pré-visualização"),
    (
        "The label preview is being generated.",
        "A pré-visualização da etiqueta está sendo gerada.",
    ),
    ("Choose a printer", "Escolha uma impressora"),
    (
        "Select an available printer before printing. You can still export a prepared label.",
        "Selecione uma impressora disponível antes de imprimir. Você ainda pode exportar a etiqueta preparada.",
    ),
    ("Choose printer media", "Escolha a mídia da impressora"),
    (
        "Select a supported media size that matches the loaded labels.",
        "Selecione um tamanho de mídia compatível com as etiquetas carregadas.",
    ),
    (
        "Label size differs from printer media",
        "Tamanho da etiqueta difere da mídia da impressora",
    ),
    ("Ready to submit", "Pronto para enviar"),
    ("Printer configured", "Impressora configurada"),
    ("Verify the loaded stock", "Confira a mídia carregada"),
    (
        "The driver does not report dimensions for this media. Check that the loaded labels match the output size.",
        "O driver não informa as dimensões desta mídia. Confira se as etiquetas carregadas correspondem ao tamanho de saída.",
    ),
    (
        "Crop reviewed and output prepared. Check the loaded stock before printing.",
        "Recorte revisado e saída preparada. Confira a mídia carregada antes de imprimir.",
    ),
    (
        "Media matches the output dimensions. Import or design a label to print.",
        "A mídia corresponde às dimensões de saída. Importe ou crie uma etiqueta para imprimir.",
    ),
    ("Blank custom", "Em branco"),
    ("Shipping 4 × 6", "Envio 4 × 6"),
    ("Return address", "Remetente"),
    ("Product barcode", "Código de produto"),
    ("Inventory", "Estoque"),
    ("QR code", "Código QR"),
    ("Asset tracking", "Controle de patrimônio"),
    ("Shelf", "Prateleira"),
    ("Price tag", "Etiqueta de preço"),
    ("Name label", "Etiqueta de nome"),
    ("Fragile", "Frágil"),
    ("Help", "Ajuda"),
    ("Help & Manual", "Ajuda e manual"),
    ("Tray icon restored", "Ícone da bandeja restaurado"),
    (
        "Open the user manual in your browser (F1)",
        "Abrir o manual do usuário no navegador (F1)",
    ),
    ("Save as template…", "Salvar como modelo…"),
    (
        "Keep this design in your Templates menu, named after the label",
        "Guarda este desenho no menu Modelos, com o nome da etiqueta",
    ),
    ("Smart guides", "Guias inteligentes"),
    (
        "Snap to other objects' edges and centers while dragging",
        "Ajusta às bordas e aos centros de outros objetos ao arrastar",
    ),
    ("Show printable area", "Mostrar área imprimível"),
    (
        "Shade the border your printer cannot print on",
        "Sombreia a borda em que a impressora não consegue imprimir",
    ),
    (
        "These objects reach into the printer's unprintable border and may be cut off:",
        "Estes objetos invadem a borda não imprimível da impressora e podem ser cortados:",
    ),
    ("Your templates", "Seus modelos"),
    ("Remove this template", "Remover este modelo"),
    ("Grid size", "Tamanho da grade"),
    ("Grid size in millimeters", "Tamanho da grade em milímetros"),
    ("Align", "Alinhar"),
    ("Distribute evenly", "Distribuir uniformemente"),
    ("Center on label", "Centralizar na etiqueta"),
    ("Lock all", "Bloquear tudo"),
    ("Unlock all", "Desbloquear tudo"),
    ("Rotate 90°", "Girar 90°"),
    (
        "Turn the object a quarter turn clockwise",
        "Gira o objeto um quarto de volta no sentido horário",
    ),
    ("Flip horizontally", "Inverter na horizontal"),
    ("Flip vertically", "Inverter na vertical"),
    ("Lock position and size", "Bloquear posição e tamanho"),
    ("Italic", "Itálico"),
    ("Inverse", "Invertido"),
    (
        "White letters on a black box",
        "Letras brancas em uma caixa preta",
    ),
    ("Wrap long lines", "Quebrar linhas longas"),
    ("Shrink to fit the box", "Reduzir para caber na caixa"),
    ("Line spacing", "Espaçamento entre linhas"),
    (
        "Line spacing multiplier",
        "Multiplicador do espaçamento entre linhas",
    ),
    ("Text size", "Tamanho do texto"),
    (
        "Readable text size in points",
        "Tamanho do texto legível em pontos",
    ),
    ("Text above the bars", "Texto acima das barras"),
    (
        "QR error correction level",
        "Nível de correção de erros do QR",
    ),
    ("Contrast", "Contraste"),
    (
        "Image contrast in percent",
        "Contraste da imagem em porcentagem",
    ),
    ("Cut-off", "Limiar de corte"),
    (
        "Pixels darker than this print black",
        "Pixels mais escuros que este valor são impressos em preto",
    ),
    ("Invert black and white", "Inverter preto e branco"),
    ("Reset image adjustments", "Redefinir ajustes da imagem"),
    (
        "Spacing of the guide grid. Snapping moves in steps of a fifth of it.",
        "Espaçamento da grade de guia. O ajuste se move em passos de um quinto dele.",
    ),
    (
        "A locked object cannot be moved, resized, rotated, or deleted from the canvas",
        "Um objeto bloqueado não pode ser movido, redimensionado, girado nem excluído na área de desenho",
    ),
    (
        "Break lines at spaces so they fit the box width",
        "Quebra as linhas nos espaços para caberem na largura da caixa",
    ),
    (
        "Make the text smaller until all of it fits inside the box",
        "Diminui o texto até que ele caiba inteiro na caixa",
    ),
    (
        "More error correction survives more damage but makes a denser code",
        "Mais correção de erros resiste a mais danos, mas gera um código mais denso",
    ),
    (
        "How the image is reduced to black and white",
        "Como a imagem é convertida em preto e branco",
    ),
    ("Align left", "Alinhar à esquerda"),
    ("Align center", "Alinhar ao centro"),
    ("Align right", "Alinhar à direita"),
    ("Align top", "Alinhar ao topo"),
    ("Align middle", "Alinhar ao meio"),
    ("Align bottom", "Alinhar à base"),
    ("Distribute horizontally", "Distribuir na horizontal"),
    ("Distribute vertically", "Distribuir na vertical"),
    (
        "Center horizontally on label",
        "Centralizar na horizontal na etiqueta",
    ),
    (
        "Center vertically on label",
        "Centralizar na vertical na etiqueta",
    ),
    (
        "Lock all selected objects",
        "Bloquear todos os objetos selecionados",
    ),
    (
        "Unlock all selected objects",
        "Desbloquear todos os objetos selecionados",
    ),
    (
        "Return the image mode, contrast, and cut-off to their defaults",
        "Restaura o padrão do modo de imagem, do contraste e do limiar de corte",
    ),
    ("Website", "Site"),
    ("Wi-Fi", "Wi-Fi"),
    ("Contact card", "Cartão de contato"),
    ("Email", "E-mail"),
    ("Phone number", "Número de telefone"),
    ("Build the content", "Montar o conteúdo"),
    ("Kind of QR content", "Tipo de conteúdo QR"),
    ("Web address", "Endereço web"),
    ("Network name", "Nome da rede"),
    ("Password", "Senha"),
    ("WPA / WPA2", "WPA / WPA2"),
    ("WEP", "WEP"),
    ("No password", "Sem senha"),
    ("Hidden network", "Rede oculta"),
    ("Name", "Nome"),
    ("Organization", "Organização"),
    ("Phone", "Telefone"),
    ("Email address", "Endereço de e-mail"),
    ("Address", "Endereço"),
    ("Subject", "Assunto"),
    ("Message", "Mensagem"),
    ("Use this content", "Usar este conteúdo"),
    (
        "Replace the QR content with what you entered",
        "Substitui o conteúdo do QR pelo que você digitou",
    ),
    (
        "Unsaved changes from your last session were found:",
        "Foram encontradas alterações não salvas da sua última sessão:",
    ),
    ("Restore", "Restaurar"),
    (
        "Reopen the design from your last session as an unsaved copy",
        "Reabre o desenho da última sessão como uma cópia não salva",
    ),
    ("Delete the recovered copy", "Excluir a cópia recuperada"),
    ("Template gallery", "Galeria de modelos"),
    ("Search", "Pesquisar"),
    ("Search templates", "Pesquisar modelos"),
    (
        "Nothing saved yet. Use File → Save as template… to add one.",
        "Nada salvo ainda. Use Arquivo → Salvar como modelo… para adicionar um.",
    ),
    ("Print on a sheet", "Imprimir em folha"),
    ("Paper", "Papel"),
    ("Resolution", "Resolução"),
    ("Columns", "Colunas"),
    ("Rows", "Linhas"),
    ("Page margin", "Margem da página"),
    (
        "Page margin in millimeters",
        "Margem da página em milímetros",
    ),
    ("How many labels", "Quantas etiquetas"),
    ("Number of labels", "Número de etiquetas"),
    ("Fit as many as possible", "Encaixar o máximo possível"),
    (
        "Choose the most columns and rows of this label size that fit the page",
        "Escolhe o maior número de colunas e linhas deste tamanho de etiqueta que cabe na página",
    ),
    (
        "The selected printer does not list this paper. You can still save a PDF.",
        "A impressora selecionada não lista este papel. Ainda é possível salvar um PDF.",
    ),
    ("Save as PDF", "Salvar como PDF"),
    (
        "Save the sheet as a PDF file",
        "Salvar a folha como arquivo PDF",
    ),
    ("Print sheet", "Imprimir folha"),
    (
        "Send the sheet to the selected printer",
        "Enviar a folha à impressora selecionada",
    ),
    ("labels per page", "etiquetas por página"),
    ("page", "página"),
    ("pages", "páginas"),
    ("Print a number range", "Imprimir um intervalo numérico"),
    (
        "Put ${serial} in text, barcode, or QR content. Use ${serial:4} for numbers padded with zeros, like 0007. Add a prefix by typing it before the number, for example INV-${serial:4}.",
        "Coloque ${serial} no texto, no código de barras ou no conteúdo QR. Use ${serial:4} para números completados com zeros, como 0007. Para adicionar um prefixo, digite-o antes do número, por exemplo INV-${serial:4}.",
    ),
    ("First number", "Primeiro número"),
    ("Step", "Passo"),
    ("Step between numbers", "Incremento entre os números"),
    ("Serials", "Números de série"),
    (
        "This design has no ${serial} yet, so every label would be the same.",
        "Este desenho ainda não tem ${serial}, então todas as etiquetas seriam iguais.",
    ),
    ("Print labels:", "Imprimir etiquetas:"),
    (
        "Every label is checked first; nothing prints if one has a problem.",
        "Todas as etiquetas são verificadas antes; nada é impresso se alguma tiver problema.",
    ),
    ("Template gallery…", "Galeria de modelos…"),
    (
        "Browse the built-in templates and your own with previews",
        "Navegar pelos modelos incluídos e pelos seus, com pré-visualização",
    ),
    ("Print on a sheet…", "Imprimir em folha…"),
    ("Print a number range…", "Imprimir um intervalo numérico…"),
    (
        "Print labels numbered by ${serial} with a start, step, and count",
        "Imprime etiquetas numeradas por ${serial} com início, incremento e quantidade",
    ),
    ("Address book", "Catálogo de endereços"),
    (
        "Nothing saved yet. Select a text object and choose Save to address book.",
        "Nada salvo ainda. Selecione um objeto de texto e escolha Salvar no catálogo de endereços.",
    ),
    ("Remove this address", "Remover este endereço"),
    ("Symbols", "Símbolos"),
    ("Your logos", "Seus logotipos"),
    ("Remove this logo", "Remover este logotipo"),
    ("Symbols and logos", "Símbolos e logotipos"),
    (
        "Auto-length (continuous roll)",
        "Comprimento automático (rolo contínuo)",
    ),
    (
        "Print only as long as the content needs, plus a bottom margin. Use it with continuous label rolls.",
        "Imprime apenas o comprimento que o conteúdo exige, mais uma margem inferior. Use com rolos de etiqueta contínuos.",
    ),
    ("Bottom margin", "Margem inferior"),
    (
        "Bottom margin in millimeters",
        "Margem inferior em milímetros",
    ),
    ("Printed length", "Comprimento impresso"),
    ("Save to address book", "Salvar no catálogo de endereços"),
    (
        "Keep this text, named after its first line, in your address book",
        "Guarda este texto no catálogo de endereços, com o nome da primeira linha",
    ),
    ("Font", "Fonte"),
    (
        "This font is not installed on this computer, so the built-in font is used.",
        "Esta fonte não está instalada neste computador, então a fonte incluída é usada.",
    ),
    (
        "Add a font from a .ttf or .otf file",
        "Adicionar uma fonte de um arquivo .ttf ou .otf",
    ),
    ("Save as logo", "Salvar como logotipo"),
    (
        "Keep this image under Symbols and logos so you can add it to any label",
        "Guarda esta imagem em Símbolos e logotipos para adicioná-la a qualquer etiqueta",
    ),
    ("Prints as", "Impresso como"),
    ("SSCC helper", "Assistente de SSCC"),
    (
        "An SSCC numbers one pallet or parcel: extension digit, your GS1 company prefix, and a serial reference. The check digit is added for you.",
        "Um SSCC numera um palete ou volume: dígito de extensão, seu prefixo de empresa GS1 e uma referência de série. O dígito verificador é adicionado para você.",
    ),
    ("Extension digit", "Dígito de extensão"),
    ("Company prefix", "Prefixo da empresa"),
    ("Serial reference", "Referência de série"),
    ("Use this SSCC", "Usar este SSCC"),
    (
        "Replace the barcode content with (00) and the SSCC",
        "Substitui o conteúdo do código de barras por (00) e o SSCC",
    ),
    (
        "The logistics barcode for pallets and cartons. Type GS1 data such as (01)09506000134352(10)LOT7.",
        "O código de barras logístico para paletes e caixas. Digite dados GS1 como (01)09506000134352(10)LOT7.",
    ),
    (
        "A small square symbol for GS1 data such as (01)09506000134352(10)LOT7. Put a batch or serial last.",
        "Um pequeno símbolo quadrado para dados GS1 como (01)09506000134352(10)LOT7. Coloque lote ou série por último.",
    ),
    ("Rotate 90° when printing", "Girar 90° ao imprimir"),
    (
        "For wide content: design the label turned on its side so the text reads straight, and it is rotated 90° when it prints, to fit the label stock as loaded.",
        "Para conteúdo largo: crie a etiqueta virada de lado para o texto ficar na horizontal, e ela é girada 90° na impressão para caber na mídia como está carregada.",
    ),
    (
        "Rotated 90° counterclockwise to print on",
        "Girada 90° no sentido anti-horário na impressão em",
    ),
    (
        "Rotated 90° clockwise to print on",
        "Girada 90° no sentido horário na impressão em",
    ),
    ("Rotate the other way", "Girar no outro sentido"),
    (
        "Which way the design faces on the printed label. Check “As printed” beside the canvas.",
        "Para que lado o desenho fica na etiqueta impressa. Veja “Como impresso” ao lado da área de desenho.",
    ),
    (
        "Not available with rotated printing.",
        "Indisponível com impressão girada.",
    ),
    ("Rotated printing.", "Impressão girada."),
    (
        "You are designing the label on its side. When it prints, it is rotated 90° counterclockwise to fit",
        "Você está criando a etiqueta de lado. Na impressão, ela é girada 90° no sentido antiorario para caber em",
    ),
    (
        "You are designing the label on its side. When it prints, it is rotated 90° clockwise to fit",
        "Você está criando a etiqueta de lado. Na impressão, ela é girada 90° no sentido horário para caber em",
    ),
    (
        "See “As printed” in the corner.",
        "Veja “Como impresso” no canto.",
    ),
    ("As printed", "Como impresso"),
    (
        "Rotated printing: Print rotates it 90° to fit",
        "Impressão girada: Imprimir gira 90° para caber em",
    ),
    ("Default (DejaVu Sans)", "Padrão (DejaVu Sans)"),
    (
        "Built in · prints the same everywhere",
        "Incluída · imprime igual em qualquer lugar",
    ),
    ("Your fonts", "Suas fontes"),
    ("On this computer", "Neste computador"),
    ("Search fonts", "Pesquisar fontes"),
    ("No fonts match.", "Nenhuma fonte corresponde."),
    (
        "This font has no bold style. Choose a bold font instead.",
        "Esta fonte não tem estilo negrito. Escolha uma fonte em negrito.",
    ),
    (
        "Another computer needs this font installed to print the label the same way.",
        "Outro computador precisa ter esta fonte instalada para imprimir a etiqueta da mesma forma.",
    ),
    (
        "Condensed (Noto Sans Condensed)",
        "Condensada (Noto Sans Condensed)",
    ),
    (
        "Monospace (DejaVu Sans Mono)",
        "Monoespaçada (DejaVu Sans Mono)",
    ),
    ("Serif (DejaVu Serif)", "Com serifa (DejaVu Serif)"),
    (
        "Headline (Noto Sans Display ExtraCondensed Black)",
        "Título (Noto Sans Display ExtraCondensed Black)",
    ),
    ("Rounded (Varela Round)", "Arredondada (Varela Round)"),
    ("Choose a font", "Escolher uma fonte"),
    // Label footer
    ("Label footer", "Rodapé da etiqueta"),
    (
        "The footer QR code was left out because there is not enough blank space at the bottom of this label for it. The message still prints.",
        "O código QR do rodapé foi omitido porque não há espaço em branco suficiente na parte inferior desta etiqueta. A mensagem ainda é impressa.",
    ),
    ("Print a footer message", "Imprimir uma mensagem no rodapé"),
    ("Footer message", "Mensagem do rodapé"),
    ("QR code link or text", "Link ou texto do código QR"),
    ("Footer QR code content", "Conteúdo do código QR do rodapé"),
    (
        "Enter a message to print the footer. The QR code prints only with a message.",
        "Digite uma mensagem para imprimir o rodapé. O código QR só é impresso com uma mensagem.",
    ),
    (
        "Scan a test print with your phone before printing a batch.",
        "Leia uma impressão de teste com o celular antes de imprimir um lote.",
    ),
    ("Reset footer", "Redefinir rodapé"),
    (
        "The QR text is too long to encode. Shorten it.",
        "O texto do QR é longo demais para codificar. Encurte-o.",
    ),
    (
        "The footer QR code was left out because it would be large on this short label. The message still prints.",
        "O código QR do rodapé foi omitido porque ficaria grande nesta etiqueta curta. A mensagem ainda é impressa.",
    ),
    // 0.15.0: designer footer, overlap warning, symbols
    (
        "Add a QR code before the message",
        "Adicionar um código QR antes da mensagem",
    ),
    (
        "Turn the footer off and restore the default message, QR code link, and alignment",
        "Desativa o rodapé e restaura a mensagem, o link do código QR e o alinhamento padrão",
    ),
    (
        "The footer was left out: part of the design is in the blank space it needs at the bottom of the label. Move objects up, choose another alignment, or turn the footer off. The label size is unchanged.",
        "O rodapé foi omitido: parte do desenho está no espaço em branco de que ele precisa na parte inferior da etiqueta. Mova os objetos para cima, escolha outro alinhamento ou desative o rodapé. O tamanho da etiqueta não muda.",
    ),
    (
        "The footer was left out: the label is too small for it inside the printable area.",
        "O rodapé foi omitido: a etiqueta é pequena demais para ele dentro da área imprimível.",
    ),
    (
        "Adds a small message, and if you like a QR code, along the bottom of labels you design here when you print them. Imported shipping labels never get a footer.",
        "Adiciona uma pequena mensagem, e se quiser um código QR, na parte inferior das etiquetas criadas aqui quando você as imprime. Etiquetas de envio importadas nunca recebem rodapé.",
    ),
    (
        "Choose where the whole footer sits along the bottom edge. Pick a side where your design leaves blank space.",
        "Escolha onde o rodapé inteiro fica ao longo da borda inferior. Escolha um lado em que o desenho deixe espaço em branco.",
    ),
    (
        "The label size and printable area never change. If that spot is not blank or is outside the printable area, the QR code, or the whole footer, is left out and a note says why. Exports do not include the footer.",
        "O tamanho da etiqueta e a área imprimível nunca mudam. Se o local não estiver em branco ou estiver fora da área imprimível, o código QR, ou o rodapé inteiro, é omitido e uma nota explica o motivo. As exportações não incluem o rodapé.",
    ),
    (
        "Put the whole footer, QR code included, at the bottom-left",
        "Coloca o rodapé inteiro, com o código QR, no canto inferior esquerdo",
    ),
    (
        "Put the whole footer, QR code included, at the bottom center",
        "Coloca o rodapé inteiro, com o código QR, na parte inferior central",
    ),
    (
        "Put the whole footer, QR code included, at the bottom-right",
        "Coloca o rodapé inteiro, com o código QR, no canto inferior direito",
    ),
    (
        "The footer fits: the canvas shows it where it will print.",
        "O rodapé cabe: a área de desenho mostra onde ele será impresso.",
    ),
    ("Footer", "Rodapé"),
    (
        "Show the label footer settings in the properties panel",
        "Mostra as configurações do rodapé no painel de propriedades",
    ),
    (
        "Print is off while a barcode or QR code overlaps another object. Move or resize them so they no longer touch, and Print turns back on.",
        "Imprimir fica desativado enquanto um código de barras ou QR se sobrepõe a outro objeto. Mova ou redimensione até não se tocarem, e Imprimir volta a funcionar.",
    ),
    (
        "Overlap: these codes touch another object, so Print is off until they are apart. Move or resize them:",
        "Sobreposição: estes códigos tocam outro objeto, então Imprimir fica desativado até separá-los. Mova ou redimensione:",
    ),
    ("This side up", "Este lado para cima"),
    ("Keep dry", "Manter seco"),
    ("Recycling", "Reciclagem"),
    ("Hazard", "Perigo"),
    ("Do not stack", "Não empilhar"),
    ("Keep cool", "Manter refrigerado"),
    ("Keep out of sunlight", "Proteger da luz solar"),
    ("Package", "Pacote"),
    // Interface reorganization
    (
        "Check every barcode and QR code for content, size, clear space, overlap, and clipping",
        "Verifica conteúdo, tamanho, área livre, sobreposição e cortes de todos os códigos de barras e QR",
    ),
    (
        "Choose a printer on the Printer tab first. Stock profiles belong to a printer.",
        "Primeiro escolha uma impressora na aba Impressora. Os perfis de etiquetas pertencem a uma impressora.",
    ),
    ("Compact layout", "Layout compacto"),
    ("Hide other notes", "Ocultar outras notas"),
    ("Label footer…", "Rodapé da etiqueta…"),
    ("Label footer (on)…", "Rodapé da etiqueta (ativado)…"),
    (
        "Labels you print are listed here, so you can open or reprint them.",
        "As etiquetas que você imprimir são listadas aqui, para abri-las ou reimprimi-las.",
    ),
    ("More notes", "Mais notas"),
    (
        "Tighter spacing, so more fits on a small screen",
        "Espaçamento menor, para caber mais em telas pequenas",
    ),
    ("Zoom to 100%", "Zoom em 100%"),
    ("Printer", "Impressora"),
    ("Automation", "Automação"),
    (
        "Place copies of this label on one page of any paper size your printer supports, for an office printer or a sheet of sticky labels. ${serial} counts up from one label to the next.",
        "Coloca cópias desta etiqueta em uma página de qualquer tamanho de papel aceito pela impressora, para uma impressora de escritório ou uma folha de etiquetas adesivas. ${serial} avança de uma etiqueta para a próxima.",
    ),
    ("Printer paper size", "Tamanho de papel da impressora"),
    ("Custom size", "Tamanho personalizado"),
    (
        "Place several labels on one page of any paper size",
        "Coloca várias etiquetas em uma página de qualquer tamanho de papel",
    ),
    (
        "Choose the paper or labels loaded in the printer. Custom uses the output dimensions.",
        "Escolha o papel ou as etiquetas carregados na impressora. Personalizado usa as dimensões de saída.",
    ),
    (
        "Choose a printer and paper size, check alignment, and save it all as a stock profile you can load later.",
        "Escolha impressora e tamanho do papel, confira o alinhamento e salve tudo como um perfil de etiquetas para carregar depois.",
    ),
    ("Use the paper size", "Usar o tamanho do papel"),
    ("Choose printer", "Escolher impressora"),
    ("Looking for printers…", "Procurando impressoras…"),
    (
        "No printers found. Add a printer in your system settings, then refresh.",
        "Nenhuma impressora encontrada. Adicione uma nas configurações do sistema e atualize.",
    ),
    (
        "Choose a printer first.",
        "Primeiro escolha uma impressora.",
    ),
    ("Paper or label size", "Tamanho do papel ou etiqueta"),
    ("Custom dimensions", "Dimensões personalizadas"),
    (
        "This printer does not list its paper sizes. Configure them in its driver.",
        "Esta impressora não lista os tamanhos de papel. Configure-os no driver.",
    ),
    ("Saves:", "Salva:"),
    (
        "For example: 4 × 6 shipping labels",
        "Por exemplo: etiquetas de envio 4 × 6",
    ),
    ("Replace stock profile", "Substituir perfil de etiquetas"),
    ("Stock profile saved", "Perfil de etiquetas salvo"),
    (
        "A profile with this name already exists for this printer. Saving replaces it.",
        "Já existe um perfil com este nome para esta impressora. Salvar o substitui.",
    ),
    (
        "You have reached the limit of saved stock profiles. Delete one to add another.",
        "Você atingiu o limite de perfis de etiquetas salvos. Exclua um para adicionar outro.",
    ),
    (
        "A stock profile remembers a printer with its paper size, resolution, and alignment. Load one to switch to all of it at once.",
        "Um perfil de etiquetas lembra uma impressora com tamanho do papel, resolução e alinhamento. Carregue um para trocar tudo de uma vez.",
    ),
    (
        "No saved stock yet. Set up the printer and paper, then save them below.",
        "Nenhum perfil salvo ainda. Configure a impressora e o papel e salve abaixo.",
    ),
    ("Load", "Carregar"),
    (
        "This printer is not connected",
        "Esta impressora não está conectada",
    ),
    ("Delete stock profile?", "Excluir perfil de etiquetas?"),
    ("Stock profile deleted", "Perfil de etiquetas excluído"),
    (
        "Choose the printer you will print on.",
        "Escolha a impressora em que vai imprimir.",
    ),
    (
        "Choose the size loaded in the printer. Label printers list their label sizes; office printers list every paper size they support, such as Letter, Legal, or A4.",
        "Escolha o tamanho carregado na impressora. Impressoras de etiquetas listam os tamanhos de etiqueta; impressoras de escritório listam todos os papéis aceitos, como Carta, Ofício ou A4.",
    ),
    (
        "Optional. Print one test page and compare its 1 mm border to the edges. If it is off, move it with the offsets.",
        "Opcional. Imprima uma página de teste e compare a borda de 1 mm com as bordas. Se estiver desalinhada, ajuste com os deslocamentos.",
    ),
    (
        "Name this setup so you can switch back to it in one click from Label stock.",
        "Dê um nome a esta configuração para voltar a ela com um clique em Mídia de etiquetas.",
    ),
    (
        "It is now the active profile. Switch profiles any time from Active profile at the top of Print Center.",
        "Agora é o perfil ativo. Troque de perfil quando quiser em Perfil ativo, no topo da Central de impressão.",
    ),
    ("Finish", "Concluir"),
    ("Set up another", "Configurar outro"),
    ("Active profile:", "Perfil ativo:"),
    ("Stock profile updated", "Perfil de etiquetas atualizado"),
    ("None", "Nenhum"),
    (
        "Changed since it was loaded",
        "Alterado desde que foi carregado",
    ),
    ("Update profile", "Atualizar perfil"),
    ("Active", "Ativo"),
    (
        "Save the current printer, paper, resolution, and alignment into this profile",
        "Salva neste perfil a impressora, o papel, a resolução e o alinhamento atuais",
    ),
    (
        "Changed since it was loaded. Update profile saves the changes.",
        "Alterado desde que foi carregado. Atualizar perfil salva as mudanças.",
    ),
    ("Saved and active:", "Salvo e ativo:"),
    (
        "Save the current setup as a new profile",
        "Salvar a configuração atual como novo perfil",
    ),
    ("Unsaved", "Não salvo"),
    ("rotated printing", "impressão girada"),
    ("{count} objects", "{count} objetos"),
    ("1 copy", "1 cópia"),
    ("{count} copies", "{count} cópias"),
    ("Printer media: {media}", "Mídia da impressora: {media}"),
    ("Not selected", "Não selecionada"),
    ("Custom — matches output", "Personalizada — igual à saída"),
    (
        "{count} imported labels queued",
        "{count} etiquetas importadas na fila",
    ),
    (
        "Print queue · {count} labels",
        "Fila de impressão · {count} etiquetas",
    ),
    ("Label {n} of {total}", "Etiqueta {n} de {total}"),
    ("Queued labels", "Etiquetas na fila"),
    (
        "Print all {count} labels in order",
        "Imprimir todas as {count} etiquetas em ordem",
    ),
    ("Recently opened", "Abertos recentemente"),
    ("of {total}", "de {total}"),
    (
        "Advanced layout & resolution",
        "Layout e resolução avançados",
    ),
    (
        "Demo workspace · All sample labels are fictional",
        "Área de demonstração · Todas as etiquetas de exemplo são fictícias",
    ),
    ("Automatic", "Automático"),
    ("Manual", "Manual"),
    ("Full page", "Página inteira"),
    ("Preview", "Pré-visualização"),
    ("01  EXTRACT", "01  EXTRAIR"),
    ("02  PAPER & LAYOUT", "02  PAPEL E LAYOUT"),
    ("03  PRINT & EXPORT", "03  IMPRIMIR E EXPORTAR"),
    (
        "Automatically detect the label region",
        "Detectar automaticamente a área da etiqueta",
    ),
    (
        "Manually adjust the crop on the original document",
        "Ajustar manualmente o recorte no documento original",
    ),
    (
        "Use the entire page without cropping",
        "Usar a página inteira sem recorte",
    ),
    (
        "Paper boundary · Final output uses the full-resolution render",
        "Limite do papel · A saída final usa a renderização em resolução completa",
    ),
    (
        "Original document · Green boundary is the crop · Crop before rotating",
        "Documento original · A borda verde é o recorte · Recorte antes de girar",
    ),
    (
        "Likely thermal label printer",
        "Provável impressora térmica de etiquetas",
    ),
    (
        "Likely label printer · check media",
        "Provável impressora de etiquetas · confira a mídia",
    ),
    (
        "Supports label-sized media · verify printer type",
        "Aceita mídia no tamanho de etiqueta · confira o tipo de impressora",
    ),
    (
        "Printer type unknown · check its driver and paper",
        "Tipo de impressora desconhecido · confira o driver e o papel",
    ),
    (
        "Margins & image enhancement",
        "Margens e melhoria de imagem",
    ),
    (
        "Print through the printer driver",
        "Imprimir pelo driver da impressora",
    ),
    (
        "Recommended. The printer's driver handles the label size and printing.",
        "Recomendado. O driver da impressora cuida do tamanho da etiqueta e da impressão.",
    ),
    ("Print using raw TSPL", "Imprimir com TSPL bruto"),
    (
        "Raw TSPL: verify printer compatibility and loaded label size.",
        "TSPL bruto: confira a compatibilidade da impressora e o tamanho da etiqueta carregada.",
    ),
    (
        "For TSPL printers such as many 4 × 6 shipping printers. Requires a raw CUPS queue. The printer keeps its own gap calibration.",
        "Para impressoras TSPL, como muitas impressoras de envio 4 × 6. Requer uma fila CUPS bruta. A impressora mantém a própria calibração de espaçamento.",
    ),
    (
        "For TSPL printers such as many 4 × 6 shipping printers. Requires a printer that accepts RAW jobs. The printer keeps its own gap calibration.",
        "Para impressoras TSPL, como muitas impressoras de envio 4 × 6. Requer uma impressora que aceite trabalhos RAW. A impressora mantém a própria calibração de espaçamento.",
    ),
    (
        "Sample design · editable text, barcode, and QR code",
        "Desenho de exemplo · texto, código de barras e código QR editáveis",
    ),
    // 0.20.0: status and error messages, printing terms, and sample labels
    (
        "Could not create the settings folder",
        "Não foi possível criar a pasta de configurações",
    ),
    (
        "Could not save the address book",
        "Não foi possível salvar o catálogo de endereços",
    ),
    (
        "An address needs a name and some text",
        "Um endereço precisa de um nome e de algum texto",
    ),
    (
        "The name can have {MAX_NAME} characters and the address {MAX_ADDRESS}",
        "O nome pode ter {MAX_NAME} caracteres e o endereço {MAX_ADDRESS}",
    ),
    (
        "The address book is full ({MAX_ENTRIES}). Remove an entry first",
        "O catálogo de endereços está cheio ({MAX_ENTRIES}). Remova uma entrada primeiro",
    ),
    (
        "No settings folder is available",
        "Nenhuma pasta de configurações disponível",
    ),
    (
        "has several pages, so it was not printed automatically. Review it in the queue.",
        "tem várias páginas, por isso não foi impresso automaticamente. Revise-o na fila.",
    ),
    (
        "needs a review, so it was not printed automatically. Check the crop in the queue.",
        "precisa de revisão, por isso não foi impresso automaticamente. Confira o recorte na fila.",
    ),
    (
        "No application settings folder",
        "Nenhuma pasta de configurações do aplicativo",
    ),
    (
        "The desktop does not provide a status tray. Enable a StatusNotifier/AppIndicator extension.",
        "A área de trabalho não oferece bandeja de status. Ative uma extensão StatusNotifier/AppIndicator.",
    ),
    (
        "ThermalPrint · automatic printing off",
        "ThermalPrint · impressão automática desativada",
    ),
    (
        "ThermalPrint · automatic printing paused",
        "ThermalPrint · impressão automática pausada",
    ),
    (
        "ThermalPrint · watching for labels",
        "ThermalPrint · monitorando etiquetas",
    ),
    (
        "No desktop configuration folder",
        "Nenhuma pasta de configuração da área de trabalho",
    ),
    (
        "Startup is disabled in Windows. Enable ThermalPrint in Settings → Apps → Startup.",
        "A inicialização está desativada no Windows. Ative o ThermalPrint em Configurações → Aplicativos → Inicialização.",
    ),
    (
        "Cannot open startup settings: {code}",
        "Não é possível abrir as configurações de inicialização: {code}",
    ),
    (
        "Cannot update startup settings: {result}",
        "Não é possível atualizar as configurações de inicialização: {result}",
    ),
    (
        "The file is larger than {value} MB",
        "O arquivo é maior que {value} MB",
    ),
    (
        "Could not read the header row",
        "Não foi possível ler a linha de cabeçalho",
    ),
    (
        "The first row must name the columns",
        "A primeira linha deve nomear as colunas",
    ),
    (
        "More than {MAX_COLUMNS} columns",
        "Mais de {MAX_COLUMNS} colunas",
    ),
    (
        "Column {value} has no name",
        "A coluna {value} não tem nome",
    ),
    (
        "Two columns are named \"{header}\"",
        "Duas colunas se chamam “{header}”",
    ),
    (
        "Could not read a data row",
        "Não foi possível ler uma linha de dados",
    ),
    (
        "More than {MAX_ROWS} rows. Split the file into smaller batches",
        "Mais de {MAX_ROWS} linhas. Divida o arquivo em lotes menores",
    ),
    (
        "The file has a header but no data rows",
        "O arquivo tem cabeçalho, mas nenhuma linha de dados",
    ),
    ("Row", "Linha"),
    (
        "Invalid alignment-test geometry",
        "Geometria do teste de alinhamento inválida",
    ),
    (
        "The alignment test is too large at {dpi} DPI. Choose a lower resolution",
        "O teste de alinhamento é grande demais a {dpi} DPI. Escolha uma resolução menor",
    ),
    (
        "The printer's unprintable margins leave no room for an alignment pattern",
        "As margens não imprimíveis da impressora não deixam espaço para um padrão de alinhamento",
    ),
    (
        "The printer's unprintable margins leave no room for the alignment cross",
        "As margens não imprimíveis da impressora não deixam espaço para a cruz de alinhamento",
    ),
    ("Invalid line spacing", "Espaçamento entre linhas inválido"),
    ("Invalid image contrast", "Contraste de imagem inválido"),
    (
        "Invalid barcode text size",
        "Tamanho do texto do código de barras inválido",
    ),
    ("Invalid font name", "Nome de fonte inválido"),
    ("QR logo is too large", "O logotipo do QR é grande demais"),
    ("Invalid QR logo size", "Tamanho do logotipo do QR inválido"),
    ("Text", "Texto"),
    ("Barcode", "Código de barras"),
    ("Rectangle", "Retângulo"),
    ("Ellipse", "Elipse"),
    ("Line", "Linha"),
    ("Horizontal divider", "Divisor horizontal"),
    ("Vertical divider", "Divisor vertical"),
    ("Image", "Imagem"),
    ("Untitled label", "Etiqueta sem título"),
    (
        "Unsupported .thermalprint version {version}",
        "Versão {version} de .thermalprint não compatível",
    ),
    (
        "Design exceeds document limits",
        "O desenho excede os limites do documento",
    ),
    (
        "Invalid label dimensions",
        "Dimensões de etiqueta inválidas",
    ),
    ("Invalid grid size", "Tamanho de grade inválido"),
    ("Invalid bottom margin", "Margem inferior inválida"),
    ("Invalid design object", "Objeto de desenho inválido"),
    ("Invalid text object", "Objeto de texto inválido"),
    (
        "Barcode data is too long",
        "Os dados do código de barras são longos demais",
    ),
    ("Invalid line width", "Espessura de linha inválida"),
    (
        "Embedded image exceeds the 9 MB limit",
        "A imagem incorporada excede o limite de 9 MB",
    ),
    (
        "Design file exceeds 16 MB",
        "O arquivo de desenho excede 16 MB",
    ),
    (
        "CUSTOM SHIPPING LABEL · NOT POSTAGE",
        "ENVIO PERSONALIZADO · NÃO É POSTAGEM",
    ),
    (
        "FROM\nYour name\nStreet address\nCity, region ZIP",
        "DE\nSeu nome\nRua e número\nCidade, UF, CEP",
    ),
    (
        "SHIP TO\nRecipient name\nStreet address\nCity, region ZIP",
        "PARA\nNome do destinatário\nRua e número\nCidade, UF, CEP",
    ),
    (
        "Add your own reference or QR code. This label is not carrier postage.",
        "Adicione sua referência ou um código QR. Esta etiqueta não é postagem.",
    ),
    (
        "Your name\nStreet address\nCity, region ZIP",
        "Seu nome\nRua e número\nCidade, UF, CEP",
    ),
    ("PRODUCT NAME", "NOME DO PRODUTO"),
    ("INVENTORY ITEM", "ITEM DE ESTOQUE"),
    ("ASSET NAME", "NOME DO PATRIMÔNIO"),
    ("AISLE A · BIN 01", "CORREDOR A · CAIXA 01"),
    ("$9.99", "R$ 9,99"),
    ("YOUR NAME", "SEU NOME"),
    ("CABLE A-01", "CABO A-01"),
    ("PRODUCT", "PRODUTO"),
    ("FRAGILE\nHANDLE WITH CARE", "FRÁGIL\nMANUSEIE COM CUIDADO"),
    (
        "Barcode data is empty",
        "Os dados do código de barras estão vazios",
    ),
    (
        "Code 128 currently accepts printable ASCII",
        "O Code 128 aceita atualmente ASCII imprimível",
    ),
    (
        "UPC-A requires 11 or 12 digits",
        "UPC-A exige 11 ou 12 dígitos",
    ),
    (
        "EAN-8 requires 7 digits, or 8 including the check digit",
        "EAN-8 exige 7 dígitos, ou 8 com o dígito verificador",
    ),
    (
        "ITF requires an even number of digits",
        "ITF exige um número par de dígitos",
    ),
    (
        "Codabar must start and end with A, B, C, or D and use digits or - $ : / . + between",
        "O Codabar deve começar e terminar com A, B, C ou D e usar dígitos ou - $ : / . + entre eles",
    ),
    ("Data Matrix is a 2D symbol", "Data Matrix é um símbolo 2D"),
    (
        "Data Matrix data cannot be encoded: {e}",
        "Não é possível codificar os dados Data Matrix: {e}",
    ),
    (
        "Data Matrix is too small; enlarge the object or use shorter data",
        "O Data Matrix é pequeno demais; amplie o objeto ou use menos dados",
    ),
    (
        "Barcode is too narrow at {dpi} DPI. Widen it or use a shorter value.",
        "O código de barras é estreito demais a {dpi} DPI. Alargue-o ou use um valor mais curto.",
    ),
    ("The image is larger than 9 MB", "A imagem é maior que 9 MB"),
    (
        "The image could not be read",
        "Não foi possível ler a imagem",
    ),
    (
        "The logo is too detailed; use a simpler image",
        "O logotipo é detalhado demais; use uma imagem mais simples",
    ),
    (
        "QR data cannot be encoded",
        "Não é possível codificar os dados QR",
    ),
    (
        "QR code is too small; enlarge the object",
        "O código QR é pequeno demais; amplie o objeto",
    ),
    (
        "QR code is too small for a logo; enlarge the object or remove the logo",
        "O código QR é pequeno demais para um logotipo; amplie o objeto ou remova o logotipo",
    ),
    (
        "The QR logo could not be read",
        "Não foi possível ler o logotipo do QR",
    ),
    ("Image exceeds 9 MB", "A imagem excede 9 MB"),
    (
        "Object exceeds render limit",
        "O objeto excede o limite de renderização",
    ),
    (
        "Rotated object exceeds render limit",
        "O objeto girado excede o limite de renderização",
    ),
    (
        "This design has no barcodes or QR codes.",
        "Este desenho não tem códigos de barras nem códigos QR.",
    ),
    (
        "A code or other object extends beyond the label. Move it inside the paper.",
        "Um código ou outro objeto ultrapassa a etiqueta. Mova-o para dentro do papel.",
    ),
    (
        "{count} code(s) passed content, size, and clear-space checks at {dpi} DPI. Check a physical print with your scanner.",
        "{count} código(s) passaram nas verificações de conteúdo, tamanho e área livre a {dpi} DPI. Confira uma impressão com seu leitor.",
    ),
    (
        "{value} #{id} overlaps another object. Move the objects apart to preserve the code and its clear space.",
        "{value} #{id} se sobrepõe a outro objeto. Afaste os objetos para preservar o código e sua área livre.",
    ),
    ("Choose 203, 300, or 600 DPI", "Escolha 203, 300 ou 600 DPI"),
    (
        "The label is too large at {dpi} DPI. Choose a lower resolution",
        "A etiqueta é grande demais a {dpi} DPI. Escolha uma resolução menor",
    ),
    (
        "{value} #{id} extends past paper edge",
        "{value} #{id} ultrapassa a borda do papel",
    ),
    (
        "Create a label or choose a template",
        "Crie uma etiqueta ou escolha um modelo",
    ),
    (
        "Label matched to the stock profile: {width} × {length} mm",
        "Etiqueta ajustada ao perfil de etiquetas: {width} × {length} mm",
    ),
    (
        "Locked objects cannot be deleted. Unlock them first.",
        "Objetos bloqueados não podem ser excluídos. Desbloqueie-os primeiro.",
    ),
    ("Saved {value}", "{value} salvo"),
    ("Save failed: {error}", "Falha ao salvar: {error}"),
    ("ThermalPrint design", "Desenho do ThermalPrint"),
    ("Template replaced", "Modelo substituído"),
    ("Saved as a template", "Salvo como modelo"),
    (
        "Could not save the template: {error}",
        "Não foi possível salvar o modelo: {error}",
    ),
    (
        "Could not open the template: {error}",
        "Não foi possível abrir o modelo: {error}",
    ),
    (
        "Design restored · save to keep it",
        "Desenho restaurado · salve para mantê-lo",
    ),
    (
        "Template opened · save to keep your label",
        "Modelo aberto · salve para manter sua etiqueta",
    ),
    (
        "Past label opened as a copy · save to keep it",
        "Etiqueta anterior aberta como cópia · salve para mantê-la",
    ),
    ("Design opened", "Desenho aberto"),
    (
        "Cannot open design: {error}",
        "Não é possível abrir o desenho: {error}",
    ),
    (
        "Operation failed unexpectedly",
        "A operação falhou inesperadamente",
    ),
    ("Exporting design…", "Exportando desenho…"),
    ("Exported {value}", "{value} exportado"),
    (
        "Choose a printer in Print Center",
        "Escolha uma impressora na Central de impressão",
    ),
    ("Submitting design to CUPS…", "Enviando desenho ao CUPS…"),
    (
        "Submitting design to Windows…",
        "Enviando desenho ao Windows…",
    ),
    ("Template removed", "Modelo removido"),
    ("Preparing sheet…", "Preparando folha…"),
    (
        "Saved {count} sheet(s) as PDF",
        "{count} folha(s) salva(s) como PDF",
    ),
    (
        "Stopped at sheet {value} of {count}: {e}",
        "Parou na folha {value} de {count}: {e}",
    ),
    (
        "Submitted {count} sheet(s). Use Job status to check the queue.",
        "{count} folha(s) enviada(s). Use Status do trabalho para verificar a fila.",
    ),
    ("Printing number range…", "Imprimindo intervalo numérico…"),
    (
        "{file} · {count} rows · {count2} columns",
        "{file} · {count} linhas · {count2} colunas",
    ),
    (
        "This design has no ${column} placeholders yet. Type them into a text, barcode, or QR object, for example ${Name}.",
        "Este desenho ainda não tem campos ${column}. Digite-os em um texto, código de barras ou QR, por exemplo ${Name}.",
    ),
    (
        "The design uses ${{name}} but the file has no column with that name.",
        "O desenho usa ${{name}}, mas o arquivo não tem coluna com esse nome.",
    ),
    ("Columns not used: {value}", "Colunas não usadas: {value}"),
    ("of {count}", "de {count}"),
    (
        "Print {count} labels{suffix}",
        "Imprimir {count} etiquetas{suffix}",
    ),
    (" × {copies} copies", " × {copies} cópias"),
    ("Printing batch…", "Imprimindo lote…"),
    ("batch of", "lote de"),
    ("Nothing was printed. {value}", "Nada foi impresso. {value}"),
    (
        "Stopped at {noun} {index} of {total}: {error}",
        "Parou em: {noun} {index} de {total}: {error}",
    ),
    (
        "Submitted {total} labels. Use Job status to check the queue.",
        "{total} etiquetas enviadas. Use Status do trabalho para verificar a fila.",
    ),
    ("Design preview: {e}", "Pré-visualização do desenho: {e}"),
    ("PDF document", "Documento PDF"),
    ("PNG image", "Imagem PNG"),
    ("SVG vector", "Vetor SVG"),
    ("ZPL label", "Etiqueta ZPL"),
    ("TSPL label", "Etiqueta TSPL"),
    (
        "Requires a ZPL-compatible printer that accepts RAW jobs.",
        "Requer uma impressora compatível com ZPL que aceite trabalhos RAW.",
    ),
    (
        "This label is the printer stock turned on its side. Keep designing it this way and rotate it 90° when it prints. Ctrl+Z undoes this change.",
        "Esta etiqueta é a mídia da impressora virada de lado. Continue criando assim e gire 90° na impressão. Ctrl+Z desfaz a alteração.",
    ),
    (
        "Rotated printing: the label is rotated 90° when it prints",
        "Impressão girada: a etiqueta é girada 90° ao imprimir",
    ),
    (
        "Label matched to printer media: {width} × {height} mm",
        "Etiqueta ajustada à mídia da impressora: {width} × {height} mm",
    ),
    ("Address removed", "Endereço removido"),
    (
        "Saved {name} to the address book",
        "{name} salvo no catálogo de endereços",
    ),
    (
        "Could not save the address: {error}",
        "Não foi possível salvar o endereço: {error}",
    ),
    (
        "Could not read the logo: {error}",
        "Não foi possível ler o logotipo: {error}",
    ),
    ("Logo removed", "Logotipo removido"),
    (
        "Logo added to the QR code · the code now uses High error correction",
        "Logotipo adicionado ao código QR · agora usa correção de erros Alta",
    ),
    (
        "Could not use that logo: {error}",
        "Não foi possível usar esse logotipo: {error}",
    ),
    (
        "Saved to your logos · find it under Symbols and logos",
        "Salvo nos seus logotipos · está em Símbolos e logotipos",
    ),
    (
        "Could not save the logo: {error}",
        "Não foi possível salvar o logotipo: {error}",
    ),
    ("Your text", "Seu texto"),
    (
        "Name\nStreet address\nCity, region ZIP",
        "Nome\nRua e número\nCidade, UF, CEP",
    ),
    (
        "Image could not be read or exceeds 9 MB",
        "Não foi possível ler a imagem, ou ela excede 9 MB",
    ),
    ("Select an object", "Selecione um objeto"),
    ("{count} objects selected", "{count} objetos selecionados"),
    ("Auto", "Auto"),
    ("Font {name} added", "Fonte {name} adicionada"),
    ("Original", "Original"),
    ("Black and white", "Preto e branco"),
    ("Dithered", "Pontilhado"),
    (
        "Draw the picture as it is and let the printer convert it",
        "Desenha a imagem como está e deixa a impressora convertê-la",
    ),
    (
        "Every pixel becomes black or white. Good for logos and line art",
        "Cada pixel vira preto ou branco. Bom para logotipos e desenhos de traço",
    ),
    (
        "Shading made of black dots. Good for photos",
        "Sombreamento feito de pontos pretos. Bom para fotos",
    ),
    (
        "Check digit {digit} is added when printed",
        "O dígito verificador {digit} é adicionado na impressão",
    ),
    (
        "The check digit is correct",
        "O dígito verificador está correto",
    ),
    (
        "Wrong check digit: it should be {digit}",
        "Dígito verificador errado: deveria ser {digit}",
    ),
    (
        "A compact barcode for letters, digits, and product references.",
        "Um código de barras compacto para letras, dígitos e referências de produto.",
    ),
    (
        "A barcode for uppercase letters, digits, and a limited set of symbols.",
        "Um código de barras para letras maiúsculas, dígitos e alguns símbolos.",
    ),
    (
        "A denser alternative to Code 39 for letters, digits, and symbols.",
        "Uma alternativa mais densa ao Code 39 para letras, dígitos e símbolos.",
    ),
    (
        "A short retail barcode for small packages. Enter 7 digits, or 8 with the check digit.",
        "Um código comercial curto para embalagens pequenas. Digite 7 dígitos, ou 8 com o verificador.",
    ),
    (
        "Digits only, in pairs. Common on shipping cartons.",
        "Somente dígitos, em pares. Comum em caixas de envio.",
    ),
    (
        "Digits and a few symbols, framed by A–D. Used in libraries and blood banks.",
        "Dígitos e alguns símbolos, delimitados por A–D. Usado em bibliotecas e bancos de sangue.",
    ),
    (
        "A small square 2D symbol for tiny parts and labels. Keep the object roughly square.",
        "Um pequeno símbolo 2D quadrado para peças e etiquetas minúsculas. Mantenha o objeto quase quadrado.",
    ),
    (
        "No clear content found. Full page preserved; choose a crop manually.",
        "Nenhum conteúdo nítido encontrado. Página inteira preservada; recorte manualmente.",
    ),
    (
        "Whitespace trimmed with a safety buffer. Check all edges and barcode quiet zones before printing.",
        "Espaços em branco aparados com folga de segurança. Confira todas as bordas e áreas livres dos códigos antes de imprimir.",
    ),
    (
        "Likely shipping label selected; separate instructions are excluded from the processed preview and print. Check every edge and barcode quiet zone before confirming.",
        "Provável etiqueta de envio selecionada; instruções separadas ficam fora da pré-visualização e da impressão. Confira cada borda e área livre antes de confirmar.",
    ),
    (
        "Separate content groups found. Full page preserved. Select a candidate and confirm that all shipping information and barcode quiet zones remain.",
        "Grupos de conteúdo separados encontrados. Página inteira preservada. Selecione uma área e confirme que todos os dados de envio e áreas livres permanecem.",
    ),
    (
        "Document exceeds the 256 MB import limit",
        "O documento excede o limite de importação de 256 MB",
    ),
    (
        "Cannot render PDF. Encrypted or damaged PDFs may need to be re-exported",
        "Não é possível renderizar o PDF. PDFs criptografados ou danificados podem precisar ser exportados de novo",
    ),
    (
        "Cannot render PDF. Install libpdfium.so or Poppler utilities (pdfinfo and pdftoppm). Encrypted or damaged PDFs may need to be re-exported.",
        "Não é possível renderizar o PDF. Instale libpdfium.so ou os utilitários Poppler (pdfinfo e pdftoppm). PDFs criptografados ou danificados podem precisar ser exportados de novo.",
    ),
    (
        "Unsupported or damaged image",
        "Imagem não compatível ou danificada",
    ),
    (
        "Image exceeds the 45 megapixel limit",
        "A imagem excede o limite de 45 megapixels",
    ),
    (
        "Missing application directory",
        "Pasta do aplicativo ausente",
    ),
    (
        "Could not load PDFium",
        "Não foi possível carregar o PDFium",
    ),
    (
        "Page is outside the document",
        "A página está fora do documento",
    ),
    (
        "PDF page exceeds the 45 megapixel render limit",
        "A página PDF excede o limite de renderização de 45 megapixels",
    ),
    (
        "PDF has no page count",
        "O PDF não informa o número de páginas",
    ),
    (
        "Missing PDF page dimensions",
        "Dimensões da página PDF ausentes",
    ),
    (
        "PDF page exceeds the render limit",
        "A página PDF excede o limite de renderização",
    ),
    (
        "PDF render failed: {value}",
        "Falha ao renderizar o PDF: {value}",
    ),
    ("Label exceeds 50 MB", "A etiqueta excede 50 MB"),
    (
        "Cannot read automatic print reservations",
        "Não é possível ler as reservas de impressão automática",
    ),
    ("No reservation folder", "Nenhuma pasta de reservas"),
    (
        "This label was already submitted or needs review after an interrupted print. Review it and use Print manually if another copy is wanted.",
        "Esta etiqueta já foi enviada ou precisa de revisão após uma impressão interrompida. Revise-a e imprima manualmente se quiser outra cópia.",
    ),
    (
        "Automatic print history is full. Review and clear duplicate protection in Print Center.",
        "O histórico de impressão automática está cheio. Revise e limpe a proteção contra duplicatas na Central de impressão.",
    ),
    (
        "Automatic print history is full",
        "O histórico de impressão automática está cheio",
    ),
    (
        "Resolve clipping before exporting",
        "Resolva o corte de conteúdo antes de exportar",
    ),
    (
        "Choose a .pdf, .png, or .svg filename",
        "Escolha um nome de arquivo .pdf, .png ou .svg",
    ),
    (
        "Choose a .ttf or .otf font file",
        "Escolha um arquivo de fonte .ttf ou .otf",
    ),
    (
        "The font file could not be read",
        "Não foi possível ler o arquivo de fonte",
    ),
    (
        "The font file is larger than 20 MB",
        "O arquivo de fonte é maior que 20 MB",
    ),
    (
        "This is not a usable font: {e}",
        "Esta fonte não pode ser usada: {e}",
    ),
    (
        "The font file name is not usable",
        "O nome do arquivo de fonte não pode ser usado",
    ),
    (
        "Could not create the fonts folder",
        "Não foi possível criar a pasta de fontes",
    ),
    (
        "You already have {MAX_FONTS} fonts. Remove one first",
        "Você já tem {MAX_FONTS} fontes. Remova uma primeiro",
    ),
    (
        "Could not store the font",
        "Não foi possível armazenar a fonte",
    ),
    (
        "({ai}) is not a supported GS1 identifier",
        "({ai}) não é um identificador GS1 compatível",
    ),
    (
        "({ai}) must be digits only",
        "({ai}) deve conter apenas dígitos",
    ),
    (
        "({ai}) needs {len} digits{value}",
        "({ai}) exige {len} dígitos{value}",
    ),
    (
        ", or {value} without the check digit",
        ", ou {value} sem o dígito verificador",
    ),
    (
        "({ai}) has a wrong check digit",
        "({ai}) tem um dígito verificador errado",
    ),
    (
        "({ai}) must be a date as YYMMDD",
        "({ai}) deve ser uma data no formato AAMMDD",
    ),
    (
        "({ai}) needs 1 to {max} digits",
        "({ai}) exige de 1 a {max} dígitos",
    ),
    (
        "({ai}) needs 1 to {max} characters",
        "({ai}) exige de 1 a {max} caracteres",
    ),
    (
        "({ai}) accepts letters, digits, and symbols but no spaces or brackets",
        "({ai}) aceita letras, dígitos e símbolos, mas não espaços nem parênteses",
    ),
    (
        "Enter GS1 data such as (01)09506000134352(10)LOT7",
        "Digite dados GS1 como (01)09506000134352(10)LOT7",
    ),
    (
        "GS1 data must look like (01)09506000134352(10)LOT7",
        "Os dados GS1 devem ser como (01)09506000134352(10)LOT7",
    ),
    ("A bracket is not closed", "Há um parêntese sem fechar"),
    ("({ai}) appears twice", "({ai}) aparece duas vezes"),
    (
        "In a GS1 Data Matrix, put the variable-length field (such as batch or serial) last",
        "Em um GS1 Data Matrix, coloque o campo de tamanho variável (como lote ou série) por último",
    ),
    (
        "The extension digit is 0 to 9",
        "O dígito de extensão vai de 0 a 9",
    ),
    (
        "The company prefix is 6 to 12 digits",
        "O prefixo da empresa tem de 6 a 12 dígitos",
    ),
    (
        "The serial reference is digits only",
        "A referência de série contém apenas dígitos",
    ),
    (
        "The serial reference can have at most {room} digits with this prefix",
        "A referência de série pode ter no máximo {room} dígitos com este prefixo",
    ),
    ("About {term}", "Sobre {term}"),
    (
        "A little printing clarity",
        "Um pouco de clareza sobre impressão",
    ),
    (
        "Plain-language explanations, all in one place.",
        "Explicações em linguagem simples, tudo em um só lugar.",
    ),
    (
        "Search terms or explanations…",
        "Pesquisar termos ou explicações…",
    ),
    (
        "Show all printing terms",
        "Mostrar todos os termos de impressão",
    ),
    ("No matching terms", "Nenhum termo correspondente"),
    (
        "Try a word such as printer, image, or barcode, or clear the search.",
        "Tente uma palavra como impressora, imagem ou código de barras, ou limpe a pesquisa.",
    ),
    ("Open in your browser: {url}", "Abrir no navegador: {url}"),
    ("Imported label", "Etiqueta importada"),
    (
        "History path has no folder",
        "O caminho do histórico não tem pasta",
    ),
    ("No history folder", "Nenhuma pasta de histórico"),
    (
        "Printer media dimensions are invalid",
        "As dimensões da mídia da impressora são inválidas",
    ),
    (
        "The output is too large at {dpi} DPI. Choose a lower resolution",
        "A saída é grande demais a {dpi} DPI. Escolha uma resolução menor",
    ),
    (
        "Invalid paper or scaling settings",
        "Configurações de papel ou escala inválidas",
    ),
    (
        "Margins leave no printable area",
        "As margens não deixam área imprimível",
    ),
    (
        "{width_mm} mm too wide and {height_mm} mm too tall",
        "{width_mm} mm largo demais e {height_mm} mm alto demais",
    ),
    ("{width_mm} mm too wide", "{width_mm} mm largo demais"),
    ("{height_mm} mm too tall", "{height_mm} mm alto demais"),
    (
        "Content is reduced to {value}% of its source size. Small text and barcode modules may become unreadable.",
        "O conteúdo é reduzido a {value}% do tamanho original. Textos pequenos e barras podem ficar ilegíveis.",
    ),
    (
        "Source pixels are enlarged. Increasing resolution cannot recover missing barcode detail.",
        "Os pixels de origem são ampliados. Aumentar a resolução não recupera detalhes perdidos do código de barras.",
    ),
    (
        "Image physical size is estimated at 300 DPI. Verify dimensions when using Actual size.",
        "O tamanho físico da imagem é estimado a 300 DPI. Confira as dimensões ao usar Tamanho real.",
    ),
    (
        "Black-and-white thresholding is enabled. Inspect fine bars before printing.",
        "O limiar de preto e branco está ativado. Confira as barras finas antes de imprimir.",
    ),
    ("Open Windows printer", "Abrir a impressora do Windows"),
    ("Query Windows printer", "Consultar a impressora do Windows"),
    (
        "Read Windows printer information",
        "Ler as informações da impressora do Windows",
    ),
    (
        "Enumerate Windows printers",
        "Listar as impressoras do Windows",
    ),
    (
        "Printer driver did not return print settings",
        "O driver não retornou as configurações de impressão",
    ),
    (
        "Could not load printer settings",
        "Não foi possível carregar as configurações da impressora",
    ),
    (
        "Select a size advertised by the Windows printer",
        "Selecione um tamanho oferecido pela impressora do Windows",
    ),
    (
        "Selected printer resolution is no longer supported",
        "A resolução selecionada não é mais compatível",
    ),
    (
        "Invalid printer resolution",
        "Resolução de impressora inválida",
    ),
    (
        "Printer driver rejected the print settings",
        "O driver rejeitou as configurações de impressão",
    ),
    (
        "Create Windows printer device context",
        "Criar o contexto de dispositivo da impressora do Windows",
    ),
    (
        "Printer driver did not report a usable resolution",
        "O driver não informou uma resolução utilizável",
    ),
    (
        "Selected media is {width_mm} × {height_mm} mm, but the Windows driver configured {actual_w} × {actual_h} mm. Check the selected label size and driver paper setting.",
        "A mídia selecionada tem {width_mm} × {height_mm} mm, mas o driver do Windows configurou {actual_w} × {actual_h} mm. Confira o tamanho da etiqueta e o papel no driver.",
    ),
    (
        "Windows printer driver returned invalid printable-area metrics",
        "O driver do Windows retornou medidas inválidas da área imprimível",
    ),
    (
        "Printer driver changed the requested resolution",
        "O driver alterou a resolução solicitada",
    ),
    (
        "Printer selection has changed. Refresh printers and try again.",
        "A impressora selecionada mudou. Atualize as impressoras e tente de novo.",
    ),
    (
        "Copies must be between 1 and 999",
        "As cópias devem estar entre 1 e 999",
    ),
    (
        "Printing blocked: content would be clipped",
        "Impressão bloqueada: o conteúdo seria cortado",
    ),
    (
        "Printing blocked: content extends {value} mm beyond printable width and {value2} mm beyond printable height (left {value3}, right {value4}, top {value5}, bottom {value6}). Reduce scale, move content inward, or choose media with a larger printable area.",
        "Impressão bloqueada: o conteúdo ultrapassa em {value} mm a largura imprimível e em {value2} mm a altura imprimível (esquerda {value3}, direita {value4}, topo {value5}, base {value6}). Reduza a escala, mova o conteúdo para dentro ou escolha uma mídia com área imprimível maior.",
    ),
    (
        "Start Windows print job",
        "Iniciar o trabalho de impressão do Windows",
    ),
    ("Start label page", "Iniciar a página da etiqueta"),
    (
        "Send label raster to printer driver",
        "Enviar a imagem da etiqueta ao driver",
    ),
    ("Finish label page", "Finalizar a página da etiqueta"),
    (
        "Submit Windows print job",
        "Enviar o trabalho de impressão do Windows",
    ),
    (
        "Job {id} submitted to the Windows print queue",
        "Trabalho {id} enviado à fila de impressão do Windows",
    ),
    ("Offline", "Offline"),
    ("Paused", "Pausada"),
    ("Out of paper", "Sem papel"),
    ("Paper jam", "Atolamento de papel"),
    ("Printer error", "Erro na impressora"),
    ("Available", "Disponível"),
    (
        "{printer}: {state}\nPending jobs: {cJobs}",
        "{printer}: {state}\nTrabalhos pendentes: {cJobs}",
    ),
    (
        "Start raw {name} print job",
        "Iniciar o trabalho {name} bruto",
    ),
    ("Start raw {name} label", "Iniciar a etiqueta {name} bruta"),
    ("Write raw {name} label", "Gravar a etiqueta {name} bruta"),
    (
        "Printer accepted only {written} of {len} {name} bytes",
        "A impressora aceitou apenas {written} de {len} bytes {name}",
    ),
    (
        "Finish raw {name} label",
        "Finalizar a etiqueta {name} bruta",
    ),
    ("Submit raw {name} job", "Enviar o trabalho {name} bruto"),
    (
        "{copies} {name} copies submitted in job {id}",
        "{copies} cópias {name} enviadas no trabalho {id}",
    ),
    (
        "Output is {width} × {height} mm; printer media is {w} × {h} mm. Choose matching media or change the output dimensions.",
        "A saída tem {width} × {height} mm; a mídia da impressora tem {w} × {h} mm. Escolha uma mídia correspondente ou altere as dimensões de saída.",
    ),
    ("Select media", "Selecionar mídia"),
    (
        "Custom — match output dimensions",
        "Personalizada — igual às dimensões de saída",
    ),
    (
        "{code} — driver-defined size",
        "{code} — tamanho definido pelo driver",
    ),
    (
        "The selected printer does not support custom media",
        "A impressora selecionada não aceita mídia personalizada",
    ),
    (
        "Custom media dimensions are invalid",
        "As dimensões da mídia personalizada são inválidas",
    ),
    (
        "The printer did not report dimensions for the selected media",
        "A impressora não informou as dimensões da mídia selecionada",
    ),
    (
        "{program} failed. Check that CUPS is running and its client utilities are installed.",
        "{program} falhou. Verifique se o CUPS está em execução e se os utilitários de cliente estão instalados.",
    ),
    (
        "Printing is not connected. In a terminal run: sudo snap connect thermalprint:cups cups:cups (install the cups Snap first if needed)",
        "A impressão não está conectada. Em um terminal, execute: sudo snap connect thermalprint:cups cups:cups (instale antes o Snap cups, se necessário)",
    ),
    (
        "This printer queue is paused or offline in CUPS",
        "Esta fila de impressora está pausada ou offline no CUPS",
    ),
    (
        "This printer did not answer. It may be off or disconnected",
        "Esta impressora não respondeu. Ela pode estar desligada ou desconectada",
    ),
    (
        "Select an advertised printer media size. If the driver exposes no media, configure a label queue in CUPS first.",
        "Selecione um tamanho oferecido pela impressora. Se o driver não oferecer nenhum, configure antes uma fila de etiquetas no CUPS.",
    ),
    (
        "CUPS did not accept the job",
        "O CUPS não aceitou o trabalho",
    ),
    (
        "CUPS rejected the job: {value}",
        "O CUPS rejeitou o trabalho: {value}",
    ),
    ("Job submitted to CUPS", "Trabalho enviado ao CUPS"),
    (
        "No pending jobs. This does not confirm physical delivery.",
        "Nenhum trabalho pendente. Isso não confirma a entrega física.",
    ),
    (
        "Printer selection changed",
        "A impressora selecionada mudou",
    ),
    (
        "CUPS rejected raw {name}: {value}",
        "O CUPS rejeitou o {name} bruto: {value}",
    ),
    (
        "{copies} {name} copies submitted. Last job: {last}",
        "{copies} cópias {name} enviadas. Último trabalho: {last}",
    ),
    (
        "Could not start {program}",
        "Não foi possível iniciar {program}",
    ),
    (
        "{program} did not answer within {value} seconds",
        "{program} não respondeu em {value} segundos",
    ),
    (
        "Enter a phone number with digits only, such as +1 555 0100",
        "Digite um telefone apenas com dígitos, como +1 555 0100",
    ),
    (
        "Enter a web address without spaces",
        "Digite um endereço web sem espaços",
    ),
    (
        "Only http and https addresses are supported",
        "Somente endereços http e https são aceitos",
    ),
    ("Enter the network name", "Digite o nome da rede"),
    (
        "Enter the password, or choose an open network",
        "Digite a senha ou escolha uma rede aberta",
    ),
    (
        "Enter a name for the contact card",
        "Digite um nome para o cartão de contato",
    ),
    (
        "The email address does not look right",
        "O endereço de e-mail não parece correto",
    ),
    (
        "Enter a valid email address",
        "Digite um endereço de e-mail válido",
    ),
    (
        "Could not create the recovery folder",
        "Não foi possível criar a pasta de recuperação",
    ),
    (
        "Could not store the recovery copy",
        "Não foi possível armazenar a cópia de recuperação",
    ),
    (
        "The sheet settings are not valid numbers",
        "As configurações da folha não são números válidos",
    ),
    (
        "The paper size is not valid",
        "O tamanho do papel é inválido",
    ),
    (
        "Use 1 to 50 columns and rows",
        "Use de 1 a 50 colunas e linhas",
    ),
    (
        "{columns}×{rows} labels of {label_w} × {label_h} mm do not fit on a {pw} × {ph} mm page with these margins",
        "{columns}×{rows} etiquetas de {label_w} × {label_h} mm não cabem em uma página de {pw} × {ph} mm com estas margens",
    ),
    (
        "There are no labels to place",
        "Não há etiquetas para posicionar",
    ),
    (
        "Every label on a sheet must have the same size",
        "Todas as etiquetas de uma folha devem ter o mesmo tamanho",
    ),
    (
        "The sheet is too large at {dpi} DPI. Choose a lower resolution",
        "A folha é grande demais a {dpi} DPI. Escolha uma resolução menor",
    ),
    (
        "Could not create the logos folder",
        "Não foi possível criar a pasta de logotipos",
    ),
    (
        "You already have {MAX_LOGOS} saved logos. Remove one first",
        "Você já tem {MAX_LOGOS} logotipos salvos. Remova um primeiro",
    ),
    (
        "That file is not one of your logos",
        "Esse arquivo não é um dos seus logotipos",
    ),
    (
        "Could not remove the logo",
        "Não foi possível remover o logotipo",
    ),
    (
        "Resolve clipping before TSPL output",
        "Resolva o corte de conteúdo antes da saída TSPL",
    ),
    (
        "Design and prepare thermal labels for Windows 11.",
        "Crie e prepare etiquetas térmicas no Windows 11.",
    ),
    (
        "Copy ThermalPrint version information",
        "Copiar informações da versão do ThermalPrint",
    ),
    (
        "{title}. {subtitle}. Opens in your browser",
        "{title}. {subtitle}. Abre no navegador",
    ),
    (
        "Label with an object near the edge",
        "Etiqueta com um objeto perto da borda",
    ),
    ("TOO CLOSE TO THE EDGE", "PERTO DEMAIS DA BORDA"),
    (
        "Label with a safe margin",
        "Etiqueta com margem de segurança",
    ),
    ("NEAR THE EDGE", "PERTO DA BORDA"),
    ("Photo label", "Etiqueta com foto"),
    ("Scan to track", "Leia para rastrear"),
    ("Demo thermal printer", "Impressora de demonstração"),
    ("Office inkjet", "Impressora de escritório"),
    ("Square 4 × 4", "Quadrada 4 × 4"),
    ("Legal paper", "Papel Ofício"),
    (
        "Demo thermal printer · example queue",
        "Impressora térmica de demonstração · fila de exemplo",
    ),
    (
        "Northline · shipping label",
        "Northline · etiqueta de envio",
    ),
    (
        "SMALL BATCH GOODS / ORDER TP-1048",
        "PRODUÇÃO ARTESANAL / PEDIDO TP-1048",
    ),
    (
        "FROM\nNorthline Studio\n42 Demo Lane\nExample City, CA 00000",
        "DE\nNorthline Studio\nRua da Amostra, 42\nCidade Exemplo - 00000-000",
    ),
    ("SHIP TO", "DESTINATÁRIO"),
    (
        "Alex Morgan\n123 Example Street\nSample City, CA 00000",
        "Alex Silva\nRua Exemplo, 123\nVila Modelo - 00000-000",
    ),
    ("DEMO LABEL / NOT POSTAGE", "ETIQUETA DEMO / SEM POSTAGEM"),
    ("Fragile carton", "Caixa frágil"),
    (
        "Handle with care · this side up · order TP-1048",
        "Manuseie com cuidado · este lado para cima · pedido TP-1048",
    ),
    ("Customer label", "Etiqueta de cliente"),
    ("Ship to: ${Name}", "Para: ${Name}"),
    ("Shelf tag", "Etiqueta de prateleira"),
    ("Close window", "Fechar janela"),
    ("Restore window", "Restaurar janela"),
    ("Maximize window", "Maximizar janela"),
    ("Minimize window", "Minimizar janela"),
    (
        "Background printing needs a tray icon: {error}",
        "A impressão em segundo plano precisa de um ícone na bandeja: {error}",
    ),
    (
        "The desktop status tray is not ready.",
        "A bandeja de status da área de trabalho não está pronta.",
    ),
    (
        "Cannot create a tray icon. Enable your desktop's tray support and try again: {error}",
        "Não é possível criar o ícone na bandeja. Ative o suporte à bandeja da área de trabalho e tente de novo: {error}",
    ),
    (
        "Cannot disable startup: {error}",
        "Não é possível desativar a inicialização: {error}",
    ),
    (
        "Cannot update startup: {error}",
        "Não é possível atualizar a inicialização: {error}",
    ),
    (
        "Duplicate protection cleared",
        "Proteção contra duplicatas limpa",
    ),
    ("Driver code: {m}", "Código do driver: {m}"),
    (
        "{printer} · {copies} copies · {width_mm} × {height_mm} mm · {dpi} DPI · {media}",
        "{printer} · {copies} cópias · {width_mm} × {height_mm} mm · {dpi} DPI · {media}",
    ),
    (
        "The recorded printer is unavailable. Open the label and choose a printer.",
        "A impressora registrada não está disponível. Abra a etiqueta e escolha uma impressora.",
    ),
    ("Reprinting label…", "Reimprimindo etiqueta…"),
    (
        "Open this saved design for review before sending raw {value} again.",
        "Abra este desenho salvo para revisão antes de enviar {value} bruto novamente.",
    ),
    (
        "Saved design is unavailable",
        "O desenho salvo não está disponível",
    ),
    (
        "The saved design changed. Open it for review before printing.",
        "O desenho salvo mudou. Abra-o para revisão antes de imprimir.",
    ),
    (
        "Source label is unavailable",
        "A etiqueta de origem não está disponível",
    ),
    (
        "The source label changed. Open it for review before printing.",
        "A etiqueta de origem mudou. Abra-a para revisão antes de imprimir.",
    ),
    (
        "Ready · Your documents stay on this computer",
        "Pronto · Seus documentos ficam neste computador",
    ),
    (
        "Processing failed unexpectedly. Try another document.",
        "O processamento falhou inesperadamente. Tente outro documento.",
    ),
    (
        "Could not read the printer list",
        "Não foi possível ler a lista de impressoras",
    ),
    (
        "Rendering document at 300 DPI…",
        "Renderizando documento a 300 DPI…",
    ),
    ("Choose shipping labels…", "Escolha etiquetas de envio…"),
    ("Labels", "Etiquetas"),
    (
        "Watch folder is off · {error}",
        "Pasta monitorada desativada · {error}",
    ),
    (
        "The watch folder is readable again",
        "A pasta monitorada voltou a ser legível",
    ),
    (
        "{while_closed} label(s) saved while ThermalPrint was closed were added from the watch folder and will print automatically. Press Cancel or Pause auto-print to stop them.",
        "{while_closed} etiqueta(s) salva(s) com o ThermalPrint fechado foram adicionadas da pasta monitorada e serão impressas automaticamente. Clique em Cancelar ou Pausar impressão automática para impedir.",
    ),
    (
        "{while_closed} label(s) saved while ThermalPrint was closed were added from the watch folder.",
        "{while_closed} etiqueta(s) salva(s) com o ThermalPrint fechado foram adicionadas da pasta monitorada.",
    ),
    (
        "{count} new label(s) from the watch folder are waiting in Import & Convert",
        "{count} nova(s) etiqueta(s) da pasta monitorada aguardam em Importar e converter",
    ),
    (
        "Cannot read the watch folder, still trying · {error}",
        "Não é possível ler a pasta monitorada, tentando ainda · {error}",
    ),
    ("Select printer media", "Selecione a mídia da impressora"),
    (
        "Review every queued label before printing all",
        "Revise todas as etiquetas da fila antes de imprimir tudo",
    ),
    (
        "Submitting labels to CUPS in order…",
        "Enviando etiquetas ao CUPS em ordem…",
    ),
    (
        "Submitting labels to Windows in order…",
        "Enviando etiquetas ao Windows em ordem…",
    ),
    (
        "All labels submitted to CUPS in order",
        "Todas as etiquetas foram enviadas ao CUPS em ordem",
    ),
    (
        "All labels submitted to Windows in order",
        "Todas as etiquetas foram enviadas ao Windows em ordem",
    ),
    (
        "{count} label(s) failed and stayed in the queue · first, label {value}: {e}",
        "{count} etiqueta(s) falharam e continuam na fila · a primeira, etiqueta {value}: {e}",
    ),
    (
        "Stopped at label {value}: {e}",
        "Parou na etiqueta {value}: {e}",
    ),
    ("Preparing label…", "Preparando etiqueta…"),
    (
        "Printer switched to {name} for labels from the watch folder",
        "Impressora alterada para {name} para as etiquetas da pasta monitorada",
    ),
    (
        "Label {value} of {count} ready for review",
        "Etiqueta {value} de {count} pronta para revisão",
    ),
    (
        "Printed automatically · {name} · {detail}",
        "Impressa automaticamente · {name} · {detail}",
    ),
    (
        "Printed automatically: {name}",
        "Impressa automaticamente: {name}",
    ),
    (
        "Adjust layout to resolve clipping",
        "Ajuste o layout para evitar cortes",
    ),
    (
        "Label ready · Inspect barcode detail before printing",
        "Etiqueta pronta · Confira os códigos de barras antes de imprimir",
    ),
    (
        "Could not list printers: {e}",
        "Não foi possível listar as impressoras: {e}",
    ),
    (
        "No printers found. Add a label printer in your system settings; export is available.",
        "Nenhuma impressora encontrada. Adicione uma impressora de etiquetas nas configurações do sistema; a exportação está disponível.",
    ),
    ("CUPS printers refreshed", "Impressoras CUPS atualizadas"),
    (
        "Windows printers refreshed",
        "Impressoras do Windows atualizadas",
    ),
    (
        "{detail} · {submitted}/{total} submitted",
        "{detail} · {submitted}/{total} enviadas",
    ),
    ("Ready", "Pronto"),
    (
        "Could not save preferences: {e}",
        "Não foi possível salvar as preferências: {e}",
    ),
    ("Select a CUPS printer", "Selecione uma impressora CUPS"),
    (
        "Select a Windows printer",
        "Selecione uma impressora do Windows",
    ),
    ("Submitting to CUPS…", "Enviando ao CUPS…"),
    ("Submitting to Windows…", "Enviando ao Windows…"),
    (
        "Submitted · {submitted}. Use Job status to check the queue.",
        "Enviado · {submitted}. Use Status do trabalho para verificar a fila.",
    ),
    (
        "Cannot update print history: {error}",
        "Não é possível atualizar o histórico de impressão: {error}",
    ),
    (
        "Printed, but could not move a label to Processed · {e}",
        "Impressa, mas não foi possível mover uma etiqueta para Processed · {e}",
    ),
    (
        "{count} label(s) moved to {value}",
        "{count} etiqueta(s) movida(s) para {value}",
    ),
    ("no printer is selected", "nenhuma impressora selecionada"),
    (
        "the selected printer is not available",
        "a impressora selecionada não está disponível",
    ),
    ("no printer media is selected", "nenhuma mídia selecionada"),
    (
        "Automatic printing is paused, so {name} was not printed.",
        "A impressão automática está pausada, por isso {name} não foi impresso.",
    ),
    (
        "{name} was not printed automatically · {reason}",
        "{name} não foi impresso automaticamente · {reason}",
    ),
    (
        "Cannot check duplicate labels: {e}",
        "Não é possível verificar etiquetas duplicadas: {e}",
    ),
    (
        "{name} matches a label already submitted or awaiting review. Use Print manually for another copy.",
        "{name} corresponde a uma etiqueta já enviada ou aguardando revisão. Imprima manualmente para outra cópia.",
    ),
    (
        "Automatic printing is limited to {per_minute} labels per minute; the rest are waiting.",
        "A impressão automática está limitada a {per_minute} etiquetas por minuto; as demais aguardam.",
    ),
    (
        "Printing {name} automatically…",
        "Imprimindo {name} automaticamente…",
    ),
    (
        "The label changed during its countdown. Review it before printing.",
        "A etiqueta mudou durante a contagem regressiva. Revise-a antes de imprimir.",
    ),
    (
        "Automatic printing paused · {reason}",
        "Impressão automática pausada · {reason}",
    ),
    (
        "Automatic printing is paused · {reason}",
        "A impressão automática está pausada · {reason}",
    ),
    (
        "Automatic printing is paused. {waiting} waiting label(s) stay in the queue.",
        "A impressão automática está pausada. {waiting} etiqueta(s) em espera continuam na fila.",
    ),
    (
        "Automatic printing is paused.",
        "A impressão automática está pausada.",
    ),
    (
        "Automatic printing resumed.",
        "Impressão automática retomada.",
    ),
    (
        "Nothing to undo: the files were already moved or replaced",
        "Nada a desfazer: os arquivos já foram movidos ou substituídos",
    ),
    (
        "{count} label(s) moved back to the watch folder and added to the queue",
        "{count} etiqueta(s) devolvida(s) à pasta monitorada e adicionada(s) à fila",
    ),
    (
        "Submitting alignment test…",
        "Enviando teste de alinhamento…",
    ),
    (
        "Alignment test submitted · {value}",
        "Teste de alinhamento enviado · {value}",
    ),
    ("Exporting label…", "Exportando etiqueta…"),
    (
        "{count} label(s) were still in the queue when you last closed the app.",
        "{count} etiqueta(s) ainda estavam na fila quando você fechou o aplicativo.",
    ),
    (
        "That label is no longer available. Add the file again with Add labels…",
        "Essa etiqueta não está mais disponível. Adicione o arquivo de novo com Adicionar etiquetas…",
    ),
    (
        "Open a past label to review it. Nothing prints until you press Print.",
        "Abra uma etiqueta anterior para revisá-la. Nada é impresso até você clicar em Imprimir.",
    ),
    ("Driver default", "Padrão do driver"),
    (
        "Check Windows print queue status",
        "Verificar o status da fila do Windows",
    ),
    ("Checking CUPS queue…", "Verificando a fila do CUPS…"),
    (
        "Checking Windows print queue…",
        "Verificando a fila do Windows…",
    ),
    (
        "Windows accepted the job. Check the printed label and scan its barcode.",
        "O Windows aceitou o trabalho. Confira a etiqueta impressa e leia o código de barras.",
    ),
    (
        "Label {value} of {count}: {name}",
        "Etiqueta {value} de {count}: {name}",
    ),
    ("Review", "Revisar"),
    ("Region {value}", "Área {value}"),
    (
        "Queue all {count} detected regions",
        "Enfileirar todas as {count} áreas detectadas",
    ),
    (
        "Review each detected region before printing all",
        "Revise cada área detectada antes de imprimir tudo",
    ),
    (
        "Refresh available Windows printers",
        "Atualizar impressoras do Windows disponíveis",
    ),
    (
        "{value}: {copies} × {width_mm} × {height_mm} mm · {printer} · {dpi} dpi",
        "{value}: {copies} × {width_mm} × {height_mm} mm · {printer} · {dpi} dpi",
    ),
    (
        "Check jobs submitted to the selected Windows printer",
        "Verificar os trabalhos enviados à impressora do Windows selecionada",
    ),
    (
        "Automatic print cancelled. The label stays in the queue.",
        "Impressão automática cancelada. A etiqueta continua na fila.",
    ),
    (
        "Could not create the templates folder",
        "Não foi possível criar a pasta de modelos",
    ),
    (
        "You already have {MAX_TEMPLATES} templates. Remove one first",
        "Você já tem {MAX_TEMPLATES} modelos. Remova um primeiro",
    ),
    (
        "That file is not one of your templates",
        "Esse arquivo não é um dos seus modelos",
    ),
    (
        "Could not remove the template",
        "Não foi possível remover o modelo",
    ),
    ("Cannot read {value}", "Não é possível ler {value}"),
    ("Cannot create {value}", "Não é possível criar {value}"),
    (
        "Cannot move {value} to {value2}",
        "Não é possível mover {value} para {value2}",
    ),
    (
        "Cannot move {value} back to {value2}",
        "Não é possível mover {value} de volta para {value2}",
    ),
    (
        "The Snap can read your home folder only. For folders on other drives, run: sudo snap connect thermalprint:removable-media",
        "O Snap só lê sua pasta pessoal. Para pastas em outras unidades, execute: sudo snap connect thermalprint:removable-media",
    ),
    (
        "The Snap cannot read hidden folders. Choose a folder such as Downloads.",
        "O Snap não lê pastas ocultas. Escolha uma pasta como Downloads.",
    ),
    ("{value} is not a folder", "{value} não é uma pasta"),
    (
        "Resolve clipping before ZPL output",
        "Resolva o corte de conteúdo antes da saída ZPL",
    ),
    ("Start with an empty canvas", "Comece com a área em branco"),
    (
        "Custom shipment address layout",
        "Layout personalizado de endereço de envio",
    ),
    ("Compact sender details", "Dados compactos do remetente"),
    ("Product name and Code 128", "Nome do produto e Code 128"),
    ("Item and stock code", "Item e código de estoque"),
    ("Scannable URL or text", "URL ou texto legível por leitor"),
    ("Asset name and code", "Nome e código do patrimônio"),
    ("Large location text", "Texto grande de localização"),
    ("Product and price", "Produto e preço"),
    ("Large centered name", "Nome grande centralizado"),
    ("Handling warning", "Aviso de manuseio"),
    (
        "Windows manages printers, drivers, and queued jobs. After submitting a job, check the physical output.",
        "O Windows gerencia impressoras, drivers e trabalhos na fila. Após enviar um trabalho, confira a impressão.",
    ),
    (
        "Common UNIX Printing System: the printing service on Linux and macOS. It manages printers, drivers, and queued jobs. Accepted by CUPS means the job was submitted, not that paper has printed.",
        "Common UNIX Printing System: o serviço de impressão do Linux e do macOS. Gerencia impressoras, drivers e filas. Aceito pelo CUPS significa que o trabalho foi enviado, não que o papel foi impresso.",
    ),
    (
        "Dots per inch: the resolution used to render or print a label. Match your printer’s supported resolution for sharp text and barcodes.",
        "Pontos por polegada: a resolução usada para gerar ou imprimir uma etiqueta. Use a resolução da sua impressora para texto e códigos nítidos.",
    ),
    (
        "Portable Document Format: a document format that preserves page size and layout, useful for sharing and printing labels.",
        "Portable Document Format: um formato que preserva o tamanho e o layout da página, útil para compartilhar e imprimir etiquetas.",
    ),
    (
        "Portable Network Graphics: a lossless image format that preserves sharp text and barcode edges.",
        "Portable Network Graphics: um formato de imagem sem perdas que mantém nítidos o texto e as bordas dos códigos.",
    ),
    (
        "Scalable Vector Graphics: an image format that keeps shapes and text sharp when resized.",
        "Scalable Vector Graphics: um formato de imagem que mantém formas e texto nítidos ao redimensionar.",
    ),
    (
        "Zebra Programming Language: printer commands for compatible label printers. Raw ZPL bypasses normal driver processing and requires a compatible printer and queue.",
        "Zebra Programming Language: comandos para impressoras de etiquetas compatíveis. O ZPL bruto ignora o processamento normal do driver e exige impressora e fila compatíveis.",
    ),
    (
        "Quick Response code: a square barcode that can store a web address or text and be scanned with a phone or compatible scanner.",
        "Código Quick Response: um código quadrado que guarda um endereço web ou texto e pode ser lido por celular ou leitor compatível.",
    ),
    (
        "European Article Number: a retail product barcode standard. EAN-13 uses 13 digits, including a check digit.",
        "European Article Number: um padrão de código de barras para o varejo. O EAN-13 usa 13 dígitos, incluindo o verificador.",
    ),
    (
        "Universal Product Code: a retail product barcode standard. UPC-A uses 12 digits, including a check digit.",
        "Universal Product Code: um padrão de código de barras para o varejo. O UPC-A usa 12 dígitos, incluindo o verificador.",
    ),
    (
        "Stock keeping unit: your own identifier for a product or inventory item.",
        "Stock keeping unit: seu próprio identificador de produto ou item de estoque.",
    ),
    (
        "A compressed photo format. Compression can blur barcode edges; prefer PDF or PNG when available.",
        "Um formato de foto compactado. A compactação pode borrar as bordas dos códigos; prefira PDF ou PNG quando possível.",
    ),
    (
        "Tagged Image File Format: an image format often used for scanned documents.",
        "Tagged Image File Format: um formato de imagem muito usado em documentos digitalizados.",
    ),
    (
        "Bitmap: a raster image format that stores an image as pixels.",
        "Bitmap: um formato raster que armazena a imagem como pixels.",
    ),
    (
        "An image format that supports compressed pictures. Lossy compression can soften fine barcode detail.",
        "Um formato de imagem com compactação. A compactação com perdas pode suavizar detalhes finos do código de barras.",
    ),
    ("Windows print queue", "Fila de impressão do Windows"),
    ("Printers & quality", "Impressoras e qualidade"),
    ("Documents & images", "Documentos e imagens"),
    ("Barcodes & inventory", "Códigos de barras e estoque"),
    ("Add Rectangle", "Adicionar retângulo"),
    ("Add Ellipse", "Adicionar elipse"),
    ("Add Line", "Adicionar linha"),
    ("Add Horizontal divider", "Adicionar divisor horizontal"),
    ("Add Vertical divider", "Adicionar divisor vertical"),
    ("Add text", "Adicionar texto"),
    ("Add address", "Adicionar endereço"),
    ("Add Code 128", "Adicionar Code 128"),
    ("Add QR code", "Adicionar código QR"),
    ("Add image / logo...", "Adicionar imagem ou logotipo..."),
    ("Choose a label template", "Escolher um modelo de etiqueta"),
    ("numbers", "números"),
    ("row", "linha"),
    ("label", "etiqueta"),
    (
        "Content is {exceeds} for the printable area. Printing is blocked. Use Fit, rotate, reduce scale, or choose larger paper.",
        "O conteúdo ultrapassa a área imprimível: {exceeds}. A impressão está bloqueada. Use Ajustar, gire, reduza a escala ou escolha um papel maior.",
    ),
    ("Printed with ThermalPrint", "Impresso com ThermalPrint"),
    ("Round label (die cut)", "Etiqueta redonda (corte circular)"),
    (
        "Round stickers such as 2 in circle thermal labels: the label is the largest circle inside the canvas, the canvas becomes square, and everything outside the circle prints white.",
        "Adesivos redondos como as etiquetas térmicas circulares de 2 polegadas: a etiqueta é o maior círculo dentro da tela, a tela fica quadrada e tudo o que está fora do círculo é impresso em branco.",
    ),
    (
        "Round label: the circle is the printed area",
        "Etiqueta redonda: o círculo é a área impressa",
    ),
    (
        "These objects reach outside the round label and will print white:",
        "Estes objetos ultrapassam a etiqueta redonda e serão impressos em branco:",
    ),
    ("Diameter", "Diâmetro"),
    (
        "Label diameter in millimeters",
        "Diâmetro da etiqueta em milímetros",
    ),
    ("Common sizes", "Tamanhos comuns"),
    ("Round 2 in", "Redonda de 2 polegadas"),
    (
        "Round product sticker with a QR code",
        "Adesivo redondo de produto com código QR",
    ),
    ("Curve text along an arc", "Curvar o texto num arco"),
    (
        "Set the letters on a circle, as on the rim of a round label",
        "Coloca as letras num círculo, como na borda de uma etiqueta redonda",
    ),
    ("Radius", "Raio"),
    ("Radius in millimeters", "Raio em milímetros"),
    ("From", "De"),
    ("Start angle in degrees", "Ângulo inicial em graus"),
    ("To", "Até"),
    ("End angle in degrees", "Ângulo final em graus"),
    (
        "Angles run clockwise from the top. The text is centered between From and To and shrinks if it does not fit.",
        "Os ângulos avançam no sentido horário a partir do topo. O texto é centrado entre De e Até e diminui se não couber.",
    ),
    ("Invalid curve radius", "Raio de curva inválido"),
    ("Invalid curve angle", "Ângulo de curva inválido"),
    (
        "The curve needs an arc of at least 1 degree",
        "A curva precisa de um arco de pelo menos 1 grau",
    ),
    (
        "The curve radius is too small to print at this resolution",
        "O raio da curva é demasiado pequeno para imprimir nesta resolução",
    ),
    ("Round rim text", "Texto na borda"),
    (
        "Round sticker with lettering along the rim",
        "Adesivo redondo com texto na borda",
    ),
    (
        "Alignment, wrapping, shrink to fit, and italic do not apply to curved text.",
        "O alinhamento, a quebra de linha, a redução para caber e o itálico não se aplicam ao texto curvo.",
    ),
    (
        "Copies of this label to print",
        "Cópias desta etiqueta para imprimir",
    ),
    (
        "How many copies of this label to print. Labels printed automatically always print one copy.",
        "Quantas cópias desta etiqueta imprimir. As etiquetas impressas automaticamente sempre imprimem uma cópia.",
    ),
    ("Labels & design", "Etiquetas e design"),
    ("Curved text", "Texto curvo"),
    (
        "Text set on a circle: a radius and start and end angles place the letters along an arc, as around the rim of a round label.",
        "Texto sobre um círculo: um raio e ângulos inicial e final colocam as letras num arco, como na borda de uma etiqueta redonda.",
    ),
    (
        "Batch print from a spreadsheet",
        "Imprimir em lote de uma planilha",
    ),
    (
        "Batch print from a spreadsheet…",
        "Imprimir em lote de uma planilha…",
    ),
    ("Choose spreadsheet…", "Escolher planilha…"),
    ("Spreadsheets", "Planilhas"),
    ("Sheet", "Planilha"),
    (
        "Open an Excel or LibreOffice workbook, or a CSV file. The first row names the columns. Column names are not case-sensitive; ${serial} counts up from the design's serial number.",
        "Abra uma pasta de trabalho do Excel ou do LibreOffice, ou um arquivo CSV. A primeira linha nomeia as colunas. Os nomes das colunas não diferenciam maiúsculas de minúsculas; ${serial} conta a partir do número de série do design.",
    ),
    (
        "The workbook has no worksheets",
        "A pasta de trabalho não tem planilhas",
    ),
    (
        "This is not an Excel or LibreOffice workbook, or it is damaged or protected with a password",
        "Não é uma pasta de trabalho do Excel ou do LibreOffice, ou está danificada ou protegida por senha",
    ),
    (
        "Could not read the sheet {sheet}: {error}",
        "Não foi possível ler a planilha {sheet}: {error}",
    ),
    (
        "Continue numbering after each print",
        "Continuar a numeração após cada impressão",
    ),
    (
        "After printing, ${serial} moves past the last number printed, so the next print starts where this one ended. A saved design is updated by itself when it has no other changes.",
        "Depois de imprimir, ${serial} passa do último número impresso, então a próxima impressão começa onde esta terminou. Um design salvo é atualizado sozinho quando não tem outras alterações.",
    ),
    (
        "Afterwards the design continues at {value}.",
        "Depois, o design continua em {value}.",
    ),
    (
        "Next serial number: {value}",
        "Próximo número de série: {value}",
    ),
    ("Gap between columns", "Espaço entre colunas"),
    (
        "Gap between columns in millimeters",
        "Espaço entre colunas em milímetros",
    ),
    ("Gap between rows", "Espaço entre linhas"),
    (
        "Gap between rows in millimeters",
        "Espaço entre linhas em milímetros",
    ),
    ("Find by product number…", "Buscar pelo número do produto…"),
    (
        "For example 30252, DK-1201, or 5160",
        "Por exemplo 30252, DK-1201 ou 5160",
    ),
    ("Search label stock", "Buscar etiquetas"),
    (
        "No stock matches. Type the size into Width and Height instead.",
        "Nenhuma etiqueta corresponde. Digite o tamanho em Largura e Altura.",
    ),
    (
        "Set the label size from the product number on the box of DYMO, Brother, Avery, and common thermal labels",
        "Define o tamanho da etiqueta pelo número do produto na caixa de etiquetas DYMO, Brother, Avery e térmicas comuns",
    ),
    (
        "Label size set for {stock}: {size}",
        "Tamanho de etiqueta definido para {stock}: {size}",
    ),
    (
        "{stock}: {count} labels on a sheet. Use Print on a sheet to print them.",
        "{stock}: {count} etiquetas por folha. Use Imprimir em folha para imprimi-las.",
    ),
    ("Large address", "Endereço grande"),
    ("Shipping", "Envio"),
    ("Multi-purpose", "Multiuso"),
    ("File folder", "Pasta de arquivo"),
    ("Name badge", "Crachá"),
    ("Square", "Quadrada"),
    ("Round", "Redonda"),
    ("Continuous roll", "Rolo contínuo"),
    ("Barcode and product", "Código de barras e produto"),
    ("Full sheet", "Folha inteira"),
    (
        "The ZPL file is larger than 16 MB",
        "O arquivo ZPL tem mais de 16 MB",
    ),
    (
        "The ZPL file has no labels",
        "O arquivo ZPL não tem etiquetas",
    ),
    (
        "The ZPL file uses the graphic {name}, which it never stores",
        "O arquivo ZPL usa o gráfico {name}, que nunca armazena",
    ),
    (
        "This ZPL label uses a barcode type ThermalPrint cannot draw yet (^{name}). Print it from the carrier's PDF instead.",
        "Esta etiqueta ZPL usa um tipo de código de barras que o ThermalPrint ainda não consegue desenhar (^{name}). Imprima-a pelo PDF da transportadora.",
    ),
    (
        "This ZPL file uses stored formats (^DF and ^XF), which ThermalPrint cannot open. Save the label from the carrier as a finished label instead.",
        "Este arquivo ZPL usa formatos armazenados (^DF e ^XF), que o ThermalPrint não consegue abrir. Salve a etiqueta da transportadora como etiqueta pronta.",
    ),
    (
        "A barcode in the ZPL file cannot be drawn: {error}",
        "Não é possível desenhar um código de barras do arquivo ZPL: {error}",
    ),
    (
        "A graphic in the ZPL file has no size",
        "Um gráfico do arquivo ZPL não tem tamanho",
    ),
    (
        "A graphic in the ZPL file is damaged",
        "Um gráfico do arquivo ZPL está danificado",
    ),
    (
        "A MaxiCode in the ZPL file is missing its postal code, country, or service class",
        "Falta o código postal, o país ou a classe de serviço de um MaxiCode do arquivo ZPL",
    ),
    (
        "MaxiCode cannot encode the character {value}",
        "O MaxiCode não consegue codificar o caractere {value}",
    ),
    (
        "MaxiCode country and service class have three digits",
        "O país e a classe de serviço do MaxiCode têm três dígitos",
    ),
    (
        "MaxiCode modes 2 and 3 need a postal code, country, and service class",
        "Os modos 2 e 3 do MaxiCode precisam de código postal, país e classe de serviço",
    ),
    (
        "The MaxiCode message is too long for one symbol",
        "A mensagem MaxiCode é longa demais para um símbolo",
    ),
    (
        "The MaxiCode postal code has a character it cannot carry",
        "O código postal do MaxiCode tem um caractere que ele não aceita",
    ),
    ("Arrange", "Organizar"),
    ("Content", "Conteúdo"),
    ("Flip", "Inverter"),
    ("More below", "Mais abaixo"),
    ("No printer", "Nenhuma impressora"),
    ("Open…", "Abrir…"),
    ("Position and size", "Posição e tamanho"),
    ("Print all options", "Opções de Imprimir tudo"),
    ("Print this label", "Imprimir esta etiqueta"),
    ("Tools", "Ferramentas"),
    ("Horizontally", "Horizontalmente"),
    ("Vertically", "Verticalmente"),
    ("Hide this note", "Ocultar esta nota"),
    (
        "A message can carry up to 10 files.",
        "Uma mensagem pode levar até 10 arquivos.",
    ),
    ("AI assistant", "Assistente de IA"),
    (
        "AI changes reverted. Ctrl+Z brings them back.",
        "Alterações da IA revertidas. Ctrl+Z as traz de volta.",
    ),
    ("AI settings", "Configurações de IA"),
    ("API key", "Chave de API"),
    (
        "Add a QR code for https://example.com in the bottom right corner",
        "Adicione um QR code para https://example.com no canto inferior direito",
    ),
    ("Add another AI", "Adicionar outra IA"),
    ("Advanced", "Avançado"),
    (
        "An AI app on this computer",
        "Um app de IA neste computador",
    ),
    (
        "Attach files: pictures, PDFs, text, CSV, spreadsheets or ZPL. You can also drop files on the window.",
        "Anexar arquivos: imagens, PDFs, texto, CSV, planilhas ou ZPL. Você também pode soltar arquivos na janela.",
    ),
    (
        "Center everything and make the title bold",
        "Centralize tudo e deixe o título em negrito",
    ),
    ("Changing the label…", "Alterando a etiqueta…"),
    ("Choose what you use", "Escolha o que você usa"),
    ("Choose your AI app", "Escolha seu app de IA"),
    (
        "Claude Code, Codex, Antigravity CLI or GitHub Copilot, already signed in",
        "Claude Code, Codex, Antigravity CLI ou GitHub Copilot, já com login feito",
    ),
    ("Close the AI assistant", "Fechar o assistente de IA"),
    ("Command", "Comando"),
    ("Connect your own AI", "Conecte sua própria IA"),
    ("Connect {name}", "Conectar {name}"),
    ("Connect", "Conectar"),
    (
        "Connected to {name}. The AI assistant is ready.",
        "Conectado a {name}. O assistente de IA está pronto.",
    ),
    (
        "Connected, but there are no models yet. Download a model in your AI program, then press Connect again.",
        "Conectado, mas ainda não há modelos. Baixe um modelo no seu programa de IA e clique em Conectar de novo.",
    ),
    (
        "Connected, but your account doesn't offer the model \"{model}\". Open Advanced and choose a model from the list.",
        "Conectado, mas sua conta não oferece o modelo \"{model}\". Abra Avançado e escolha um modelo da lista.",
    ),
    ("Connecting…", "Conectando…"),
    ("Copy this reply", "Copiar esta resposta"),
    ("Copy", "Copiar"),
    ("Cut", "Recortar"),
    ("Paste", "Colar"),
    (
        "Describe a label in your own words and your AI makes it here. Use the AI service you already pay for: Claude, OpenAI, Gemini, Grok, a local model, or an AI command line tool. Set one up and test its connection to turn on the chat.",
        "Descreva uma etiqueta com suas palavras e sua IA a cria aqui. Use o serviço de IA que você já paga: Claude, OpenAI, Gemini, Grok, um modelo local ou uma ferramenta de IA de linha de comando. Configure um e teste a conexão para ativar o chat.",
    ),
    (
        "Describe a label or a change… (Enter sends, Shift+Enter adds a line)",
        "Descreva uma etiqueta ou uma alteração… (Enter envia, Shift+Enter adiciona uma linha)",
    ),
    ("Don't print", "Não imprimir"),
    (
        "Done. The changes are on the label.",
        "Pronto. As alterações estão na etiqueta.",
    ),
    ("Done.", "Pronto."),
    ("Files for the AI", "Arquivos para a IA"),
    (
        "Found {tool}. The AI assistant is ready.",
        "{tool} encontrado. O assistente de IA está pronto.",
    ),
    ("From Anthropic", "Da Anthropic"),
    ("From Google", "Do Google"),
    ("From xAI", "Da xAI"),
    (
        "GPT models, including Codex models",
        "Modelos GPT, incluindo os do Codex",
    ),
    ("Get your key", "Obtenha sua chave"),
    ("Local AI or another service", "IA local ou outro serviço"),
    (
        "Local AI runs on this computer for free; start Ollama or LM Studio and download a model that supports tools first. For other services, enter their address under Advanced.",
        "A IA local roda de graça neste computador; primeiro abra o Ollama ou o LM Studio e baixe um modelo que suporte ferramentas. Para outros serviços, digite o endereço em Avançado.",
    ),
    ("Looking things up…", "Pesquisando…"),
    (
        "Make a 2 × 1 inch label with the product name and a Code 128 barcode for SKU-1042",
        "Crie uma etiqueta de 2 × 1 polegadas com o nome do produto e um código de barras Code 128 para SKU-1042",
    ),
    (
        "Make sure it is installed and signed in",
        "Verifique se está instalado e com login feito",
    ),
    ("Message to the AI", "Mensagem para a IA"),
    ("Model", "Modelo"),
    ("New chat", "Nova conversa"),
    (
        "Ollama, LM Studio, OpenRouter and others",
        "Ollama, LM Studio, OpenRouter e outros",
    ),
    (
        "Open a terminal, start the app once and sign in with your account. ThermalPrint then uses it with your subscription, with no API key.",
        "Abra um terminal, inicie o app uma vez e faça login com sua conta. Depois o ThermalPrint o usa com sua assinatura, sem chave de API.",
    ),
    (
        "Open the {name} key page",
        "Abrir a página de chaves do {name}",
    ),
    ("Paste your key first.", "Cole sua chave primeiro."),
    ("Paste your key here", "Cole sua chave aqui"),
    ("Paste your key", "Cole sua chave"),
    (
        "Paste your key, if the service needs one",
        "Cole sua chave, se o serviço pedir",
    ),
    (
        "Pick the AI you want to use. An AI on this computer can be free; the others use your own account. You can add more later.",
        "Escolha a IA que você quer usar. Uma IA neste computador pode ser gratuita; as outras usam sua própria conta. Você pode adicionar outras depois.",
    ),
    ("Reading the label…", "Lendo a etiqueta…"),
    ("Remove key", "Remover chave"),
    ("Remove this AI", "Remover esta IA"),
    ("Remove this file", "Remover este arquivo"),
    (
        "Requests go to {provider} under your own account and costs.",
        "As solicitações vão para {provider}, na sua própria conta e com seus custos.",
    ),
    (
        "Return the label to how it was before the AI's first change in this chat. Your own edits since then are undone too; Ctrl+Z brings everything back.",
        "Volta a etiqueta para como estava antes da primeira alteração da IA nesta conversa. Suas próprias edições desde então também são desfeitas; Ctrl+Z traz tudo de volta.",
    ),
    (
        "Revert all AI changes",
        "Reverter todas as alterações da IA",
    ),
    ("Saved key {key}", "Chave salva {key}"),
    ("Send", "Enviar"),
    (
        "Sent {copies} copies to the printer",
        "{copies} cópias enviadas à impressora",
    ),
    ("Set up an AI service…", "Configurar um serviço de IA…"),
    (
        "Sign in, create a key, and copy it.",
        "Faça login, crie uma chave e copie-a.",
    ),
    (
        "Stop the AI. Changes already made stay on the label.",
        "Parar a IA. As alterações já feitas ficam na etiqueta.",
    ),
    ("Stop", "Parar"),
    ("Stopped.", "Parado."),
    (
        "The AI wants to print {copies} copies on {printer}.",
        "A IA quer imprimir {copies} cópias em {printer}.",
    ),
    (
        "The chat turns on once an AI service passes Test connection",
        "O chat é ativado quando um serviço de IA passa no teste de conexão",
    ),
    (
        "ThermalPrint couldn't reach {address}. Make sure the AI program is running, then try again.",
        "O ThermalPrint não conseguiu acessar {address}. Verifique se o programa de IA está aberto e tente de novo.",
    ),
    (
        "ThermalPrint couldn't reach {name}. Check your internet connection and try again.",
        "O ThermalPrint não conseguiu acessar {name}. Verifique sua conexão com a internet e tente de novo.",
    ),
    (
        "ThermalPrint couldn't start {name}. Install it, open it once in a terminal to sign in, then press Connect again.",
        "O ThermalPrint não conseguiu iniciar {name}. Instale-o, abra-o uma vez em um terminal para fazer login e clique em Conectar de novo.",
    ),
    (
        "ThermalPrint couldn't find {name}. Install it, or give its full path in AI settings, then try again.",
        "O ThermalPrint não encontrou {name}. Instale-o ou informe o caminho completo nas configurações de IA e tente de novo.",
    ),
    (
        "You're not signed in to {name}. Press Sign in, finish signing in in the window that opens, then press Connect again.",
        "Você não entrou no {name}. Pressione Entrar, termine na janela que abrir e clique em Conectar de novo.",
    ),
    (
        "ThermalPrint sends the request on standard input. {mcp_config} is a file that connects ThermalPrint's MCP server, {thermalprint} is the ThermalPrint command and {label} is the label file.",
        "O ThermalPrint envia a solicitação pela entrada padrão. {mcp_config} é um arquivo que conecta o servidor MCP do ThermalPrint, {thermalprint} é o comando do ThermalPrint e {label} é o arquivo da etiqueta.",
    ),
    ("Thinking…", "Pensando…"),
    (
        "This computer has no password store ThermalPrint can use, so the key is kept only until ThermalPrint closes.",
        "Este computador não tem um cofre de senhas que o ThermalPrint possa usar, então a chave só fica guardada até o ThermalPrint fechar.",
    ),
    (
        "This key isn't allowed to use {name} yet. Check the key's permissions or billing on the {name} website.",
        "Esta chave ainda não pode usar o {name}. Verifique as permissões da chave ou o faturamento no site do {name}.",
    ),
    (
        "This key isn't valid. Copy it again from the {name} website and paste it here.",
        "Esta chave não é válida. Copie-a de novo do site do {name} e cole aqui.",
    ),
    (
        "This model can't read one of the attached files. Remove the attachment, or choose a model that reads pictures and PDFs. ({name}: {message})",
        "Este modelo não consegue ler um dos arquivos anexados. Remova o anexo ou escolha um modelo que leia imagens e PDFs. ({name}: {message})",
    ),
    ("Try asking:", "Experimente pedir:"),
    ("Updated the label", "Etiqueta atualizada"),
    ("Use this AI in the assistant", "Usar esta IA no assistente"),
    (
        "Waiting for you to confirm printing…",
        "Aguardando você confirmar a impressão…",
    ),
    ("Which AI do you use?", "Qual IA você usa?"),
    ("Writing…", "Escrevendo…"),
    ("Your AI services", "Seus serviços de IA"),
    (
        "Your requests and the label go straight from this computer to the AI you choose, under your own account, and that service bills you for what you use. Nothing goes to ThermalPrint. Keys are kept in your system's password store.",
        "Suas solicitações e a etiqueta vão direto deste computador para a IA escolhida, na sua própria conta, e esse serviço cobra pelo que você usar. Nada vai para o ThermalPrint. As chaves ficam no cofre de senhas do sistema.",
    ),
    (
        "Your {name} account is out of credit or busy right now. Check your plan on the {name} website, or wait a minute and try again.",
        "Sua conta do {name} está sem crédito ou ocupada agora. Verifique seu plano no site do {name} ou espere um minuto e tente de novo.",
    ),
    ("command line", "linha de comando"),
    ("used by the assistant", "usada pelo assistente"),
    ("{name} answered: {message}", "{name} respondeu: {message}"),
    (
        "{name} doesn't offer the model \"{model}\". Choose another model under Advanced.",
        "O {name} não oferece o modelo \"{model}\". Escolha outro modelo em Avançado.",
    ),
    (
        "{name} is having trouble right now. Try again in a few minutes.",
        "O {name} está com problemas agora. Tente de novo em alguns minutos.",
    ),
    ("✓ Connected and ready.", "✓ Conectado e pronto."),
    (
        "✓ The assistant uses this AI.",
        "✓ O assistente usa esta IA.",
    ),
    ("Claude (Anthropic)", "Claude (Anthropic)"),
    ("OpenAI (GPT, Codex models)", "OpenAI (modelos GPT e Codex)"),
    ("Gemini (Google)", "Gemini (Google)"),
    ("Grok (xAI)", "Grok (xAI)"),
    (
        "OpenAI-compatible or local",
        "Compatível com OpenAI ou local",
    ),
    (
        "AI command line tool",
        "Ferramenta de IA de linha de comando",
    ),
    (
        "Enter the command that runs the AI tool.",
        "Digite o comando que inicia a ferramenta de IA.",
    ),
    ("Choose a model.", "Escolha um modelo."),
    ("Add your API key.", "Adicione sua chave de API."),
    ("Picture", "Imagem"),
    ("PDF", "PDF"),
    ("Ask AI", "Pedir à IA"),
    (
        "Open the AI assistant: describe a label in your own words and your own AI makes it",
        "Abrir o assistente de IA: descreva uma etiqueta com suas palavras e sua própria IA a cria",
    ),
    (
        "The microphone did not respond.",
        "O microfone não respondeu.",
    ),
    (
        "The recording is too short. Speak a little longer before pressing Done.",
        "A gravação é curta demais. Fale um pouco mais antes de clicar em Pronto.",
    ),
    (
        "No sound was recorded. Check that ThermalPrint may use the microphone in System Settings → Privacy & Security → Microphone, and that the right microphone is chosen in System Settings → Sound.",
        "Nenhum som foi gravado. Verifique se o ThermalPrint pode usar o microfone em Ajustes do Sistema → Privacidade e Segurança → Microfone, e se o microfone certo está escolhido em Ajustes do Sistema → Som.",
    ),
    (
        "No sound was recorded. Check that ThermalPrint may use the microphone in Settings → Privacy & security → Microphone, and that the right microphone is chosen in Settings → System → Sound.",
        "Nenhum som foi gravado. Verifique se o ThermalPrint pode usar o microfone em Configurações → Privacidade e segurança → Microfone, e se o microfone certo está escolhido em Configurações → Sistema → Som.",
    ),
    (
        "No sound was recorded. Check that the microphone is on and chosen as the input in your system's sound settings.",
        "Nenhum som foi gravado. Verifique se o microfone está ligado e escolhido como entrada nas configurações de som do sistema.",
    ),
    (
        "No words were recognized. Try again a little closer to the microphone.",
        "Nenhuma palavra foi reconhecida. Tente de novo um pouco mais perto do microfone.",
    ),
    (
        "No microphone was found. Connect one, or choose it as the input in your system's sound settings.",
        "Nenhum microfone foi encontrado. Conecte um ou escolha-o como entrada nas configurações de som do sistema.",
    ),
    (
        "The microphone could not be opened.",
        "Não foi possível abrir o microfone.",
    ),
    (
        "The sound system could not be reached. Voice typing needs PipeWire or PulseAudio, which most Linux desktops use. In the Snap, also run: sudo snap connect thermalprint:audio-record",
        "Não foi possível acessar o sistema de som. O ditado por voz precisa do PipeWire ou do PulseAudio, usados pela maioria dos desktops Linux. No Snap, execute também: sudo snap connect thermalprint:audio-record",
    ),
    ("■ Done {time}", "■ Pronto {time}"),
    (
        "Stop recording and write down what you said. Escape throws the recording away.",
        "Parar a gravação e escrever o que você disse. Esc descarta a gravação.",
    ),
    (
        "Writing down what you said…",
        "Escrevendo o que você disse…",
    ),
    (
        "Dictate your message instead of typing it. What you say is sent to {name} to turn it into text, and you can check it before sending.",
        "Dite sua mensagem em vez de digitá-la. O que você fala é enviado para {name} para virar texto, e você pode conferir antes de enviar.",
    ),
    ("Speech model", "Modelo de fala"),
    (
        "For voice typing: the model that turns speech into text. Leave it empty for OpenAI's default; for other services, enter one they offer to turn voice typing on.",
        "Para o ditado por voz: o modelo que transforma fala em texto. Deixe vazio para o padrão da OpenAI; em outros serviços, digite um que eles ofereçam para ativar o ditado.",
    ),
    (
        "Changed the label settings",
        "Configurações da etiqueta alteradas",
    ),
    (
        "Started a new label: {name} ({size})",
        "Nova etiqueta: {name} ({size})",
    ),
    ("Added {names}", "Adicionado: {names}"),
    ("Changed {names}", "Alterado: {names}"),
    ("Removed {names}", "Removido: {names}"),
    ("Moved {names}", "Movido: {names}"),
    ("Aligned {names}", "Alinhado: {names}"),
    ("Spaced out {names}", "Distribuído: {names}"),
    (
        "FRAGILE · HANDLE WITH CARE",
        "FRÁGIL · MANUSEAR COM CUIDADO",
    ),
    (
        "Make the order number bold, and turn the bottom line into a FRAGILE warning in a box.",
        "Deixe o número do pedido em negrito e transforme a linha de baixo em um aviso de FRÁGIL dentro de uma caixa.",
    ),
    (
        "Done. The order line is bold, and the bottom line now reads FRAGILE · HANDLE WITH CARE in 11 pt bold, inside a box across the label. The barcode and the address didn't move. Want me to print one?",
        "Pronto. A linha do pedido está em negrito e a de baixo agora diz FRÁGIL · MANUSEAR COM CUIDADO em negrito de 11 pt, dentro de uma caixa na largura da etiqueta. O código de barras e o endereço não mudaram. Quer que eu imprima uma?",
    ),
    ("Print 3 copies", "Imprima 3 cópias"),
    ("Sign in…", "Entrar…"),
    (
        "Opens a terminal window that signs you in to this AI app",
        "Abre uma janela de terminal para você entrar neste app de IA",
    ),
    (
        "Finish signing in in the window that opened, then press Connect.",
        "Termine de entrar na janela que abriu e depois pressione Conectar.",
    ),
    ("Sign in to {name}", "Entrar no {name}"),
    (
        "You're not signed in to {name}. Press Sign in, finish signing in in the window that opens, then send your message again.",
        "Você não entrou no {name}. Pressione Entrar, termine na janela que abrir e envie sua mensagem de novo.",
    ),
    (
        "{name} can't use ThermalPrint's tools because your organization's Copilot policy turns off MCP servers. Ask your GitHub organization's admin to allow MCP servers in Copilot, or use another AI.",
        "{name} não pode usar as ferramentas do ThermalPrint porque a política do Copilot da sua organização desativa os servidores MCP. Peça ao administrador da sua organização no GitHub para permitir servidores MCP no Copilot, ou use outra IA.",
    ),
    (
        "GitHub said your account can't use {name}. Check that your GitHub account has a Copilot plan. If Copilot comes from your work or school, ask the organization's admin to turn on Copilot CLI.",
        "O GitHub informou que sua conta não pode usar o {name}. Verifique se sua conta do GitHub tem um plano do Copilot. Se o Copilot vem do seu trabalho ou escola, peça ao administrador da organização para ativar o Copilot CLI.",
    ),
    (
        "{name} doesn't accept classic GitHub tokens (ghp_…). Remove the COPILOT_GITHUB_TOKEN setting from your computer, or replace it with a fine-grained token that has the Copilot Requests permission, then press Sign in.",
        "{name} não aceita tokens clássicos do GitHub (ghp_…). Remova a configuração COPILOT_GITHUB_TOKEN do seu computador, ou troque por um token refinado com a permissão Copilot Requests, e clique em Entrar.",
    ),
    (
        "{name} is installed as the Snap package \"{snap}\", which is sealed off from the rest of the computer, so it can't reach ThermalPrint. Install GitHub's own Copilot CLI instead (in a terminal: npm install -g @github/copilot), then try again.",
        "O {name} está instalado como o pacote Snap \"{snap}\", que fica isolado do resto do computador e por isso não alcança o ThermalPrint. Instale no lugar o Copilot CLI do GitHub (no terminal: npm install -g @github/copilot) e tente de novo.",
    ),
    (
        "{name} is installed as the Snap package \"{snap}\", which is sealed off from the rest of the computer, so it can't reach ThermalPrint. Install {name} another way, such as with its own installer or npm, then try again.",
        "O {name} está instalado como o pacote Snap \"{snap}\", que fica isolado do resto do computador e por isso não alcança o ThermalPrint. Instale o {name} de outra forma, por exemplo com o instalador dele ou com npm, e tente de novo.",
    ),
    (
        "Your {name} plan has used up this month's requests. Wait for it to reset, raise the limit in your GitHub Copilot settings, or use another AI.",
        "Seu plano do {name} usou todos os pedidos deste mês. Espere renovar, aumente o limite nas configurações do GitHub Copilot ou use outra IA.",
    ),
    (
        "Google no longer lets personal Google accounts use Gemini CLI, so signing in again won't help. Switch to Antigravity CLI, Google's replacement, under An AI app on this computer, or use the Gemini card in AI settings with a key from Google AI Studio.",
        "O Google não permite mais usar o Gemini CLI com contas pessoais do Google, então entrar de novo não resolve. Mude para o Antigravity CLI, o substituto do Google, em Um app de IA neste computador, ou use o cartão Gemini nas configurações de IA com uma chave do Google AI Studio.",
    ),
    ("Hide labels", "Ocultar nomes"),
    ("Hide the button labels", "Ocultar os nomes dos botões"),
    ("Show the button labels", "Mostrar os nomes dos botões"),
    ("The app's own default", "Padrão do próprio app"),
    ("{model} (recommended)", "{model} (recomendado)"),
    (
        "Leave it on the app's default, or pick a model your plan includes.",
        "Deixe no padrão do app ou escolha um modelo incluído no seu plano.",
    ),
    (
        "The recommended model is chosen for you. After Connect, the list shows every model your account offers.",
        "O modelo recomendado já vem escolhido. Depois de Conectar, a lista mostra todos os modelos que sua conta oferece.",
    ),
    (
        "The list shows every model your account offers. Changing it needs Connect again.",
        "A lista mostra todos os modelos que sua conta oferece. Se mudar, pressione Conectar de novo.",
    ),
    ("The download was cancelled.", "O download foi cancelado."),
    (
        "The downloaded speech model is damaged. Please try again.",
        "O modelo de voz baixado está danificado. Tente de novo.",
    ),
    (
        "The speech model isn't downloaded yet.",
        "O modelo de voz ainda não foi baixado.",
    ),
    (
        "Could not reach the download server: {error}",
        "Não foi possível acessar o servidor de download: {error}",
    ),
    (
        "The download server answered with error {status}.",
        "O servidor de download respondeu com o erro {status}.",
    ),
    (
        "Downloading the speech model. Recording starts when it's ready.",
        "Baixando o modelo de voz. A gravação começa quando ele estiver pronto.",
    ),
    (
        "Dictate your message instead of typing it. Speech is recognized on this computer, so it works with every AI and what you say never leaves this computer. You can check the text before sending.",
        "Dite sua mensagem em vez de digitá-la. A voz é reconhecida neste computador, então funciona com qualquer IA e o que você diz nunca sai dele. Você pode revisar o texto antes de enviar.",
    ),
    ("Turn on voice typing", "Ativar o ditado por voz"),
    ("Not now", "Agora não"),
    ("Voice typing", "Ditado por voz"),
    (
        "On this computer (free, private)",
        "Neste computador (grátis, privado)",
    ),
    ("With a connected AI", "Com uma IA conectada"),
    (
        "Connect OpenAI, Gemini or Grok, or an OpenAI-compatible service with a speech model, to use its speech service instead.",
        "Conecte OpenAI, Gemini ou Grok, ou um serviço compatível com OpenAI com modelo de voz, para usar o serviço de voz dele.",
    ),
    (
        "What you say is sent to that service to turn it into text, under your account.",
        "O que você diz é enviado a esse serviço para virar texto, na sua conta.",
    ),
    ("Delete the model", "Excluir o modelo"),
    (
        "Frees the space. It is downloaded again the next time you dictate.",
        "Libera o espaço. Ele é baixado de novo na próxima vez que você ditar.",
    ),
    (
        "Speech is recognized right on this computer: it's free, works with every AI and what you say never leaves this computer. It needs a one-time download of a speech model ({size} MB).",
        "A voz é reconhecida neste próprio computador: é grátis, funciona com qualquer IA e o que você diz nunca sai dele. É preciso baixar uma única vez um modelo de voz ({size} MB).",
    ),
    ("Download ({size} MB)", "Baixar ({size} MB)"),
    ("Use {name} instead", "Usar {name} em vez disso"),
    ("With {name}", "Com {name}"),
    (
        "✓ The speech model is on this computer ({size} MB). It works with every AI, and nothing you say leaves this computer.",
        "✓ O modelo de voz está neste computador ({size} MB). Funciona com qualquer IA e nada do que você diz sai dele.",
    ),
    ("Other model…", "Outro modelo…"),
    ("Model name", "Nome do modelo"),
    (
        "The first time you press the microphone button, ThermalPrint offers to download its speech model ({size} MB, once). After that, it works with every AI, offline, and nothing you say leaves this computer.",
        "Na primeira vez que você tocar no botão do microfone, o ThermalPrint oferece baixar o modelo de voz ({size} MB, uma única vez). Depois disso funciona com qualquer IA, offline, e nada do que você diz sai deste computador.",
    ),
    (
        "\"With a connected AI\" needs OpenAI, Gemini or Grok: Claude and AI apps on this computer can't turn speech into text.",
        "\"Com uma IA conectada\" precisa de OpenAI, Gemini ou Grok: o Claude e os apps de IA deste computador não convertem voz em texto.",
    ),
    ("Add one…", "Adicionar um…"),
    (
        "Close window · ThermalPrint keeps running in the tray",
        "Fechar janela · O ThermalPrint continua na bandeja",
    ),
    (
        "Keep ThermalPrint running?",
        "Manter o ThermalPrint em execução?",
    ),
    ("Keep running in the tray", "Continuar na bandeja"),
    ("Quit ThermalPrint", "Sair do ThermalPrint"),
    (
        "Background printing is on, so closing the window keeps ThermalPrint running in the tray to print labels that arrive in the watch folder.",
        "A impressão em segundo plano está ativada, então ao fechar a janela o ThermalPrint continua na bandeja para imprimir as etiquetas que chegarem à pasta monitorada.",
    ),
    (
        "To quit later, choose Quit in the tray menu or in the main menu. You can turn background printing off in Import & Convert, on the Automation tab.",
        "Para sair depois, escolha Sair no menu da bandeja ou no menu principal. Você pode desativar a impressão em segundo plano em Importar e converter, na aba Automação.",
    ),
    (
        "Your {name} sign-in has run out. Open AI settings and press Connect next to {name}.",
        "Sua sessão do {name} expirou. Abra as configurações de IA e clique em Conectar ao lado de {name}.",
    ),
    ("Added a picture", "Imagem adicionada"),
    ("Connecting your services…", "Conectando seus serviços…"),
    ("Adding the picture…", "Adicionando a imagem…"),
    ("Your AI", "Sua IA"),
    ("Connected services", "Serviços conectados"),
    ("Using {service}…", "Usando {service}…"),
    (
        "Let the AI use your other apps while it works on labels, with every AI you set up. It uses a service only when you ask for it.",
        "Deixe a IA usar seus outros aplicativos enquanto trabalha nas etiquetas, com qualquer IA que você configurar. Ela só usa um serviço quando você pede.",
    ),
    ("Signing in…", "Entrando…"),
    ("✓ Connected", "✓ Conectado"),
    ("Connected, turned off", "Conectado, desativado"),
    ("Not connected", "Não conectado"),
    ("Remove this service", "Remover este serviço"),
    ("Sign out", "Sair"),
    (
        "Forget the sign-in on this computer",
        "Esquecer o login neste computador",
    ),
    ("Use with AI", "Usar com a IA"),
    ("Sign in in your browser", "Entrar no navegador"),
    (
        "Finish signing in in your browser, then come back here.",
        "Termine de entrar no navegador e volte aqui.",
    ),
    ("Open the page again", "Abrir a página de novo"),
    ("Add a service", "Adicionar um serviço"),
    (
        "Services are reached straight from this computer, under your own account, and only while they're connected. Sign-ins are kept in your system's password store.",
        "Os serviços são acessados diretamente deste computador, com sua própria conta, e só enquanto estiverem conectados. Os logins ficam no armazenamento de senhas do sistema.",
    ),
    (
        "Any service that offers an MCP server on the web. Its website gives the address, which often ends in /mcp.",
        "Qualquer serviço que ofereça um servidor MCP na web. O site dele informa o endereço, que costuma terminar em /mcp.",
    ),
    ("Such as My Shop", "Por exemplo, Minha loja"),
    ("Key (optional)", "Chave (opcional)"),
    (
        "Only if the service gave you one",
        "Só se o serviço lhe deu uma",
    ),
    ("Add and connect", "Adicionar e conectar"),
    (
        "Enter the server's address, starting with https://",
        "Digite o endereço do servidor, começando com https://",
    ),
    (
        "✓ {name} is connected. Ask the AI to use it, such as \"put my {name} logo on this label\".",
        "✓ {name} está conectado. Peça à IA para usá-lo, por exemplo: \"coloque meu logo do {name} nesta etiqueta\".",
    ),
    (
        "✓ {name} is connected with your key.",
        "✓ {name} está conectado com sua chave.",
    ),
    (
        "Find your Canva designs and put them on labels, or let the AI make new designs in your Canva account.",
        "Encontre seus designs do Canva e coloque-os em etiquetas, ou deixe a IA criar novos designs na sua conta do Canva.",
    ),
    (
        "Compare shipping rates, buy USPS, UPS, FedEx and other carrier labels, track packages, and print the labels on your thermal printer at 4 x 6 in. The AI asks before it buys a label.",
        "Compare tarifas de envio, compre etiquetas da USPS, UPS, FedEx e outras transportadoras, rastreie pacotes e imprima as etiquetas na sua impressora térmica em 4 x 6 in. A IA pergunta antes de comprar uma etiqueta.",
    ),
    (
        "Read your store's orders and products to make packing slips, shipping, product, price and barcode labels. The AI only reads your store; it never changes it.",
        "Lê os pedidos e produtos da sua loja para fazer guias de remessa e etiquetas de envio, produto, preço e código de barras. A IA só lê a sua loja; nunca a altera.",
    ),
    (
        "Read the items, prices, SKUs and stock in your Square catalog to make price tags, shelf labels and barcode stickers. The AI only reads your account; it never changes it.",
        "Lê os itens, preços, SKUs e estoque do seu catálogo Square para fazer etiquetas de preço, de prateleira e de código de barras. A IA só lê a sua conta; nunca a altera.",
    ),
    (
        "Fill batch labels from the rows of your Airtable bases, such as addresses, inventory, asset tags or name badges.",
        "Preencha etiquetas em lote com as linhas das suas bases do Airtable, como endereços, inventário, etiquetas de patrimônio ou crachás.",
    ),
    ("Free account works", "Conta gratuita funciona"),
    (
        "Free account works; you pay only for the labels you buy",
        "Conta gratuita funciona; você paga só as etiquetas que compra",
    ),
    (
        "Connecting is free; you need a Shopify store (its free trial works)",
        "Conectar é grátis; você precisa de uma loja Shopify (o teste grátis serve)",
    ),
    (
        "ThermalPrint is free. If a service needs a paid plan, you pay the service, never ThermalPrint.",
        "O ThermalPrint é gratuito. Se um serviço precisar de um plano pago, você paga o serviço, nunca o ThermalPrint.",
    ),
    (
        "Enter your store and its app's keys",
        "Digite sua loja e as chaves do app dela",
    ),
    (
        "Shopify asks for a small app of your own, made once in your store. It's free and takes about five minutes:",
        "A Shopify pede um pequeno app seu, criado uma vez na sua loja. É grátis e leva uns cinco minutos:",
    ),
    (
        "1. Open the Shopify Dev Dashboard (dev.shopify.com) with your store's account and create an app named ThermalPrint.",
        "1. Abra o Dev Dashboard da Shopify (dev.shopify.com) com a conta da sua loja e crie um app chamado ThermalPrint.",
    ),
    (
        "2. Create a version of the app with the scopes read_orders and read_products, and release it.",
        "2. Crie uma versão do app com as permissões read_orders e read_products e publique-a.",
    ),
    (
        "3. On the app's overview page, press Install app and choose your store.",
        "3. Na página de visão geral do app, pressione Install app e escolha sua loja.",
    ),
    (
        "4. Copy the Client ID and Client secret from the app's Settings and paste them here.",
        "4. Copie o Client ID e o Client secret das configurações (Settings) do app e cole-os aqui.",
    ),
    ("Open the Dev Dashboard", "Abrir o Dev Dashboard"),
    ("Step-by-step guide", "Guia passo a passo"),
    ("Store", "Loja"),
    ("Client ID", "Client ID"),
    ("Client secret", "Client secret"),
    (
        "Or an Admin API access token (shpat_…)",
        "Ou um token de acesso da Admin API (shpat_…)",
    ),
    (
        "The AI wants to print {copies} copies of a label from a connected service on {printer}.",
        "A IA quer imprimir {copies} cópias de uma etiqueta de um serviço conectado em {printer}.",
    ),
];

const IT: &[(&str, &str)] = &[
    ("Check label", "Controlla etichetta"),
    (
        "Compare barcodes in the original and prepared label",
        "Confronta i codici a barre nell’originale e nell’etichetta preparata",
    ),
    ("Checking barcodes…", "Controllo dei codici a barre…"),
    (
        "{matched} matched, {missing} missing or unreadable. Check the crop and label size.",
        "Corrispondenze: {matched}. Mancanti o illeggibili: {missing}. Controlla il ritaglio e le dimensioni dell’etichetta.",
    ),
    (
        "Matching barcode values ({count}). Scan a test print to confirm.",
        "Valori dei codici a barre corrispondenti ({count}). Scansiona una stampa di prova per confermare.",
    ),
    (
        "No barcode could be read in the original. The label could not be verified.",
        "Non è stato possibile leggere alcun codice a barre nell’originale. L’etichetta non ha potuto essere verificata.",
    ),
    ("Show code locations", "Mostra la posizione dei codici"),
    (
        "Label Check could not finish. Try again.",
        "Impossibile completare il controllo dell’etichetta. Riprova.",
    ),
    ("Assist Crop", "Ritaglio assistito"),
    (
        "Use local text recognition to suggest a shipping label region",
        "Usa il riconoscimento locale del testo per suggerire un’area dell’etichetta di spedizione",
    ),
    (
        "Looking for shipping label text…",
        "Ricerca del testo dell’etichetta di spedizione…",
    ),
    (
        "The blue outline on the original page shows the suggested crop.",
        "Il contorno blu sulla pagina originale mostra il ritaglio suggerito.",
    ),
    ("Use suggested crop", "Usa ritaglio suggerito"),
    ("Dismiss suggestion", "Ignora suggerimento"),
    (
        "No clear shipping label found. Choose a region or adjust the crop manually.",
        "Nessuna etichetta di spedizione chiaramente riconoscibile. Scegli un’area o regola il ritaglio manualmente.",
    ),
    (
        "Install Tesseract with English language data and make it available on PATH to use Assist Crop.",
        "Installa Tesseract con i dati per l’inglese e aggiungilo al PATH per usare il ritaglio assistito.",
    ),
    (
        "Tesseract could not read the page. Check that its English language data is installed.",
        "Tesseract non ha potuto leggere la pagina. Verifica che i dati per l’inglese siano installati.",
    ),
    (
        "Could not read the OCR result.",
        "Impossibile leggere il risultato del riconoscimento del testo.",
    ),
    ("No matches", "Nessun risultato"),
    ("Open ThermalPrint", "Apri ThermalPrint"),
    ("Check barcodes", "Controlla codici"),
    ("Background printing", "Stampa in background"),
    (
        "Keep running when the window is closed",
        "Continua l’esecuzione quando la finestra è chiusa",
    ),
    (
        "The tray menu opens ThermalPrint, pauses automatic printing, or quits. Your computer must be awake.",
        "Il menu nell’area di notifica apre ThermalPrint, sospende la stampa automatica o chiude l’app. Il computer deve essere acceso e attivo.",
    ),
    ("Start at login", "Avvia all’accesso"),
    (
        "Automatic printing checks file contents to prevent repeat prints, even after a file is renamed.",
        "La stampa automatica controlla il contenuto dei file per evitare stampe ripetute, anche se un file viene rinominato.",
    ),
    (
        "Clear duplicate protection…",
        "Cancella protezione dai duplicati…",
    ),
    (
        "Clear duplicate protection?",
        "Cancellare la protezione dai duplicati?",
    ),
    (
        "Previously printed files can print automatically again if they arrive in the watch folder.",
        "I file già stampati potranno essere stampati di nuovo automaticamente se arrivano nella cartella monitorata.",
    ),
    (
        "Clear duplicate protection",
        "Cancella protezione dai duplicati",
    ),
    (
        "Printer setup assistant",
        "Configurazione guidata della stampante",
    ),
    (
        "Set up printer and label stock",
        "Configura stampante ed etichette",
    ),
    ("Next", "Avanti"),
    ("Print one test label", "Stampa un’etichetta di prova"),
    ("Close assistant", "Chiudi configurazione guidata"),
    ("Saved label stock", "Etichette salvate"),
    ("Stock profile name", "Nome del profilo etichette"),
    ("Save stock profile", "Salva profilo etichette"),
    ("Reprint…", "Ristampa…"),
    (
        "Review and reprint with the recorded settings",
        "Controlla e ristampa con le impostazioni registrate",
    ),
    ("Reprint label?", "Ristampare l’etichetta?"),
    (
        "This sends another print job using the recorded settings.",
        "Viene inviato un altro lavoro di stampa con le impostazioni registrate.",
    ),
    ("Reprint", "Ristampa"),
    ("Cable flag", "Bandierina per cavi"),
    (
        "Matching cable IDs on both sides of a fold",
        "Identificativi uguali sui due lati della piega",
    ),
    ("Price and barcode", "Prezzo e codice a barre"),
    (
        "Product, price, and scannable stock code",
        "Prodotto, prezzo e codice di magazzino leggibile",
    ),
    ("Shelf barcode", "Codice scaffale"),
    (
        "Shelf location with a stock barcode",
        "Posizione a scaffale con codice a barre di magazzino",
    ),
    ("Small product QR", "QR prodotto piccolo"),
    (
        "Compact product details and QR code",
        "Dati compatti del prodotto e codice QR",
    ),
    ("Printing", "Stampa di"),
    (
        "Print labels automatically?",
        "Stampare le etichette automaticamente?",
    ),
    (
        "Every label that lands in the watch folder will print by itself, without you pressing Print. A folder used only for labels is safest.",
        "Ogni etichetta che arriva nella cartella monitorata verrà stampata da sola, senza che tu prema Stampa. La scelta più sicura è una cartella usata solo per le etichette.",
    ),
    (
        "This looks like your Downloads folder: an invoice or any other PDF saved there could print too. A separate folder just for labels is safer.",
        "Sembra la tua cartella Download: anche una fattura o un altro PDF salvato lì potrebbe essere stampato. È più sicuro usare una cartella separata solo per le etichette.",
    ),
    (
        "Only single-page labels whose crop needs no review print. Each one waits 5 seconds with a Cancel button, and Pause stops everything.",
        "Vengono stampate solo le etichette di una pagina il cui ritaglio non richiede controllo. Ognuna attende 5 secondi con un pulsante Annulla, e Pausa ferma tutto.",
    ),
    ("Turn on", "Attiva"),
    ("auto-print paused", "stampa automatica in pausa"),
    ("auto-print on", "stampa automatica attiva"),
    ("Resume auto-print", "Riprendi stampa automatica"),
    ("Pause auto-print", "Sospendi stampa automatica"),
    (
        "Stop or restart printing labels by themselves. Waiting labels stay in the queue.",
        "Ferma o riavvia la stampa automatica delle etichette. Le etichette in attesa restano in coda.",
    ),
    (
        "Print labels automatically",
        "Stampa le etichette automaticamente",
    ),
    (
        "Print labels that land in this folder by themselves. Only single-page labels whose crop needs no review print; the rest wait in the queue. Off until you turn it on.",
        "Stampa da sole le etichette che arrivano in questa cartella. Vengono stampate solo le etichette di una pagina il cui ritaglio non richiede controllo; le altre attendono in coda. Disattivato finché non lo attivi.",
    ),
    ("Only files named", "Solo file con nome"),
    (
        "Leave empty to print every label. Use * for any letters and ? for one letter; separate several names with commas.",
        "Lascia vuoto per stampare tutte le etichette. Usa * per qualsiasi sequenza di caratteri e ? per un solo carattere; separa più nomi con virgole.",
    ),
    (
        "File names that print automatically",
        "Nomi dei file stampati automaticamente",
    ),
    ("Most per minute", "Massimo al minuto"),
    (
        "A burst of files cannot print more labels than this in one minute; the rest wait.",
        "Un arrivo di molti file non può stampare più etichette di così in un minuto; le altre attendono.",
    ),
    (
        "Most labels printed automatically per minute",
        "Numero massimo di etichette stampate automaticamente al minuto",
    ),
    ("Safe margin", "Margine di sicurezza"),
    (
        "Keep content this far from the label's edge. It is shaded on the canvas and objects inside it are flagged, even when the printer's driver reports no unprintable border. It is remembered for each printer.",
        "Mantieni il contenuto a questa distanza dal bordo dell’etichetta. La zona è ombreggiata nell’area di disegno e gli oggetti al suo interno vengono segnalati, anche quando il driver della stampante non indica alcun bordo non stampabile. Il valore viene ricordato per ogni stampante.",
    ),
    (
        "Safe margin in millimeters",
        "Margine di sicurezza in millimetri",
    ),
    (
        "These objects reach into the unprintable border or your safe margin and may be cut off:",
        "Questi oggetti entrano nel bordo non stampabile o nel margine di sicurezza e potrebbero essere tagliati:",
    ),
    (
        "Choose a printer in Print Center to see its unprintable border, or set a safe margin in the View menu.",
        "Scegli una stampante nel Centro stampa per vederne il bordo non stampabile, oppure imposta un margine di sicurezza nel menu Visualizza.",
    ),
    (
        "Select printer media in Print Center to see its unprintable border, or set a safe margin in the View menu.",
        "Seleziona il supporto della stampante nel Centro stampa per vederne il bordo non stampabile, oppure imposta un margine di sicurezza nel menu Visualizza.",
    ),
    (
        "Choose media that matches this label's size to see the printer's unprintable border, or set a safe margin in the View menu.",
        "Scegli un supporto che corrisponda alle dimensioni di questa etichetta per vedere il bordo non stampabile della stampante, oppure imposta un margine di sicurezza nel menu Visualizza.",
    ),
    (
        "The printer's driver reports no unprintable border for this media. Set a safe margin in the View menu to keep content away from the edge.",
        "Il driver della stampante non indica alcun bordo non stampabile per questo supporto. Imposta un margine di sicurezza nel menu Visualizza per tenere il contenuto lontano dal bordo.",
    ),
    (
        "Keeps designs this far from the label's edge. Use it when your printer cuts off the edges but its driver reports no unprintable border. It is remembered for each printer.",
        "Mantiene i disegni a questa distanza dal bordo dell’etichetta. Usalo quando la stampante taglia i bordi ma il driver non indica alcun bordo non stampabile. Il valore viene ricordato per ogni stampante.",
    ),
    ("Logo in the center", "Logo al centro"),
    (
        "A logo hides part of the code. ThermalPrint keeps it small enough, and uses the highest error correction, so phones can still scan it.",
        "Un logo nasconde parte del codice. ThermalPrint lo mantiene abbastanza piccolo e usa la massima correzione degli errori, così i telefoni riescono ancora a leggerlo.",
    ),
    ("Add logo…", "Aggiungi logo…"),
    ("Change logo…", "Cambia logo…"),
    ("Remove logo", "Rimuovi logo"),
    ("Choose a saved logo", "Scegli un logo salvato"),
    ("Logo size", "Dimensione del logo"),
    (
        "The share of the code's width that is cleared for the logo",
        "La porzione della larghezza del codice liberata per il logo",
    ),
    (
        "Largest size that scans reliably:",
        "Dimensione massima con lettura affidabile:",
    ),
    (
        "Error correction is set to High while a logo is used.",
        "La correzione degli errori è impostata su Alta quando si usa un logo.",
    ),
    (
        "The code is small for a logo. Make it at least this wide:",
        "Il codice è piccolo per un logo. Rendilo largo almeno:",
    ),
    ("No printer selected", "Nessuna stampante selezionata"),
    (
        "No recent documents yet. Labels you open will appear here.",
        "Nessun documento recente. Le etichette che apri compariranno qui.",
    ),
    ("Reviewed", "Controllata"),
    (
        "Print this label (Ctrl+P)",
        "Stampa questa etichetta (Ctrl+P)",
    ),
    ("Add a label first", "Aggiungi prima un’etichetta"),
    (
        "The preview is still being prepared",
        "L’anteprima è ancora in preparazione",
    ),
    (
        "The label would be clipped. Adjust the layout",
        "L’etichetta verrebbe tagliata. Modifica il layout",
    ),
    (
        "Tick Reviewed once you have checked the crop",
        "Spunta Controllata dopo aver verificato il ritaglio",
    ),
    (
        "Wait for the current operation to finish",
        "Attendi il termine dell’operazione in corso",
    ),
    ("Undo", "Annulla"),
    ("Dismiss", "Ignora"),
    ("Watching", "Monitoraggio di"),
    ("Hide this", "Nascondi"),
    ("Turn watching back on", "Riattiva il monitoraggio"),
    ("Recent messages", "Messaggi recenti"),
    ("Show recent messages", "Mostra messaggi recenti"),
    ("Add from Processed…", "Aggiungi da Processed…"),
    (
        "Keep going if a label fails",
        "Continua se un’etichetta non riesce",
    ),
    ("Open Import & Convert", "Apri Importa e converti"),
    ("Messages", "Messaggi"),
    ("Will print", "Verrà stampato"),
    (
        "Labels added from now on count as reviewed, so Print all does not wait for you to check each crop. Turn this on only for labels whose layout you trust.",
        "Le etichette aggiunte da ora in poi risultano già controllate, così Stampa tutto non aspetta che tu verifichi ogni ritaglio. Attivalo solo per etichette di cui ti fidi del layout.",
    ),
    (
        "Choose labels from the Processed folder to print them again",
        "Scegli le etichette dalla cartella Processed per stamparle di nuovo",
    ),
    (
        "Print all skips a label that fails and continues with the rest. Failed labels stay in the queue.",
        "Stampa tutto salta le etichette che non riescono e continua con le altre. Le etichette non riuscite restano in coda.",
    ),
    ("Nothing yet", "Ancora niente"),
    ("Current printer", "Stampante attuale"),
    (
        "Printer for watched labels",
        "Stampante per le etichette monitorate",
    ),
    (
        "Skip review for automatic crops",
        "Salta il controllo per i ritagli automatici",
    ),
    ("Get ready to print", "Preparati a stampare"),
    (
        "Choose your label printer in Import & Convert",
        "Scegli la stampante per etichette in Importa e converti",
    ),
    (
        "Add your label printer in your system settings, then reopen the app",
        "Aggiungi la stampante per etichette nelle impostazioni di sistema, poi riapri l’app",
    ),
    (
        "Choose the label size your printer has loaded",
        "Scegli il formato di etichetta caricato nella stampante",
    ),
    (
        "Optional: watch a folder such as Downloads so new labels appear by themselves",
        "Facoltativo: monitora una cartella, ad esempio Download, per far comparire da sole le nuove etichette",
    ),
    ("Restore your last queue?", "Ripristinare l’ultima coda?"),
    (
        "Move printed labels to a Processed folder",
        "Sposta le etichette stampate in una cartella Processed",
    ),
    (
        "After printing, labels from the watch folder are removed from the queue and moved into a Processed folder inside it. Labels added from elsewhere are not moved.",
        "Dopo la stampa, le etichette della cartella monitorata vengono rimosse dalla coda e spostate in una cartella Processed al suo interno. Le etichette aggiunte da altre posizioni non vengono spostate.",
    ),
    (
        "Name processed labels by date and recipient",
        "Rinomina le etichette elaborate per data e destinatario",
    ),
    (
        "Moved labels are renamed to the print date and the ship-to name, such as 2026-12-14_Jane_Doe.pdf. Spaces in the name become underscores. A label whose name cannot be read keeps its own file name.",
        "Le etichette spostate vengono rinominate con la data di stampa e il nome del destinatario, ad esempio 2026-12-14_Jane_Doe.pdf. Gli spazi nel nome diventano trattini bassi. Un'etichetta il cui nome non si può leggere mantiene il proprio nome di file.",
    ),
    ("About ThermalPrint", "Informazioni su ThermalPrint"),
    ("Add labels…", "Aggiungi etichette…"),
    (
        "Advanced driver resolution",
        "Risoluzione avanzata del driver",
    ),
    ("Copies", "Copie"),
    ("Height", "Altezza"),
    ("Width", "Larghezza"),
    ("W", "L"),
    ("H", "A"),
    (
        "Import PDF or image labels (Ctrl+O)",
        "Importa etichette PDF o immagine (Ctrl+O)",
    ),
    ("Printing service: CUPS", "Servizio di stampa: CUPS"),
    (
        "Refresh available CUPS printers",
        "Aggiorna le stampanti CUPS disponibili",
    ),
    ("Rendering DPI", "DPI di rendering"),
    ("Save", "Salva"),
    ("Serial variable", "Variabile seriale"),
    (
        "Swap label width and height",
        "Scambia larghezza e altezza dell’etichetta",
    ),
    (
        "Swap portrait / landscape",
        "Scambia verticale / orizzontale",
    ),
    ("Templates", "Modelli"),
    ("Zoom in", "Ingrandisci"),
    ("Zoom out", "Riduci"),
    (
        "A successful submission means CUPS accepted the job; check physical output and barcode readability.",
        "Un invio riuscito significa che CUPS ha accettato il lavoro; controlla la stampa fisica e la leggibilità dei codici a barre.",
    ),
    ("Actual size", "Dimensioni reali"),
    (
        "Add new PDF and image labels automatically when they appear in a folder, such as Downloads. Files already there when you turn this on are ignored; labels saved while ThermalPrint is closed are added when it opens.",
        "Aggiunge automaticamente le nuove etichette PDF e immagine quando compaiono in una cartella, ad esempio Download. I file già presenti al momento dell’attivazione vengono ignorati; le etichette salvate mentre ThermalPrint è chiuso vengono aggiunte alla sua apertura.",
    ),
    ("Alignment", "Allineamento"),
    ("Back", "Indietro"),
    ("Backward", "Porta indietro"),
    (
        "Barcode or QR code content",
        "Contenuto del codice a barre o QR",
    ),
    (
        "Black-and-white threshold (advanced)",
        "Soglia bianco e nero (avanzata)",
    ),
    ("Bold", "Grassetto"),
    ("Cancel", "Annulla"),
    ("Center", "Centro"),
    (
        "Check CUPS job status",
        "Controlla lo stato del lavoro CUPS",
    ),
    (
        "Check jobs submitted to the selected CUPS printer",
        "Controlla i lavori inviati alla stampante CUPS selezionata",
    ),
    (
        "Check jobs submitted to the selected printer",
        "Controlla i lavori inviati alla stampante selezionata",
    ),
    (
        "Check the original crop, then confirm it in the left panel.",
        "Controlla il ritaglio originale, poi confermalo nel pannello a sinistra.",
    ),
    (
        "Choose a printer in Print Center first.",
        "Scegli prima una stampante nel Centro stampa.",
    ),
    (
        "Choose a printer in Print Center to print this design. Export is available without a printer.",
        "Scegli una stampante nel Centro stampa per stampare questo disegno. L’esportazione è disponibile anche senza stampante.",
    ),
    ("Choose folder…", "Scegli cartella…"),
    ("Clear", "Cancella"),
    ("Clear history", "Cancella cronologia"),
    ("Close", "Chiudi"),
    (
        "Copy version information",
        "Copia informazioni sulla versione",
    ),
    ("Credits and license", "Crediti e licenza"),
    ("Custom scale", "Scala personalizzata"),
    (
        "Default processing preserves tones. Thresholding can damage fine barcode detail.",
        "L’elaborazione predefinita conserva i toni. La soglia può danneggiare i dettagli sottili dei codici a barre.",
    ),
    ("Delete", "Elimina"),
    (
        "Delete all selected objects",
        "Elimina tutti gli oggetti selezionati",
    ),
    ("Delete selected", "Elimina selezionati"),
    ("Delete selected objects", "Elimina gli oggetti selezionati"),
    (
        "Design a custom label or prepare a downloaded shipping label.",
        "Crea un’etichetta personalizzata o prepara un’etichetta di spedizione scaricata.",
    ),
    (
        "Design and prepare thermal labels for Linux.",
        "Crea e prepara etichette termiche per Linux.",
    ),
    (
        "Design and prepare thermal labels for macOS.",
        "Crea e prepara etichette termiche per macOS.",
    ),
    ("Discard", "Scarta"),
    (
        "Drag to draw. Drag inside to move; drag a corner to resize. Crop coordinates refer to the original page.",
        "Trascina per disegnare. Trascina all’interno per spostare; trascina un angolo per ridimensionare. Le coordinate del ritaglio si riferiscono alla pagina originale.",
    ),
    (
        "Drag to move · square to resize · circle to rotate · Shift: 15°",
        "Trascina per spostare · quadrato: ridimensiona · cerchio: ruota · Maiusc: 15°",
    ),
    (
        "Drag to rotate freely. Hold Shift to snap to 15°.",
        "Trascina per ruotare liberamente. Tieni premuto Maiusc per scatti di 15°.",
    ),
    (
        "Driver default resolution",
        "Risoluzione predefinita del driver",
    ),
    (
        "Drop PDFs or images to build a print queue",
        "Trascina qui PDF o immagini per creare una coda di stampa",
    ),
    (
        "Drop a downloaded label anywhere.",
        "Trascina un’etichetta scaricata in un punto qualsiasi.",
    ),
    ("Duplicate", "Duplica"),
    (
        "Duplicate selected objects (Ctrl+D)",
        "Duplica gli oggetti selezionati (Ctrl+D)",
    ),
    (
        "Embedded image. Resize with W/H or the canvas handle.",
        "Immagine incorporata. Ridimensiona con L/A o con la maniglia nell’area di disegno.",
    ),
    (
        "Enter your real product code or reference",
        "Inserisci il codice o il riferimento reale del prodotto",
    ),
    (
        "Every row is checked first; nothing prints if a row has a problem.",
        "Ogni riga viene controllata prima; non si stampa nulla se una riga ha un problema.",
    ),
    ("Explore ThermalPrint", "Scopri ThermalPrint"),
    ("Export", "Esporta"),
    (
        "Export the prepared label as PDF",
        "Esporta l’etichetta preparata in PDF",
    ),
    (
        "Export the prepared label as PNG",
        "Esporta l’etichetta preparata in PNG",
    ),
    ("File", "File"),
    ("Filled", "Pieno"),
    (
        "Fit label to canvas and reset panning",
        "Adatta l’etichetta all’area di disegno e reimposta la posizione",
    ),
    (
        "Fit label to the preview area",
        "Adatta l’etichetta all’area di anteprima",
    ),
    ("Fit within paper", "Adatta al foglio"),
    ("Focus canvas", "Concentrati sull’area di disegno"),
    ("Font size in points", "Dimensione del carattere in punti"),
    ("Forward", "Porta avanti"),
    (
        "From any marketplace or carrier. No account needed.",
        "Da qualsiasi marketplace o corriere. Nessun account richiesto.",
    ),
    (
        "Hide navigation and properties to expand the canvas",
        "Nascondi navigazione e proprietà per ampliare l’area di disegno",
    ),
    ("Horizontal", "Orizzontale"),
    (
        "Horizontal print offset in millimeters",
        "Scostamento di stampa orizzontale in millimetri",
    ),
    (
        "I checked the crop and barcode edges",
        "Ho controllato il ritaglio e i bordi dei codici a barre",
    ),
    (
        "If the loaded paper matches the printer media, match the output below. Otherwise select media that matches the label size you want.",
        "Se la carta caricata corrisponde al supporto della stampante, adatta il formato di uscita qui sotto. Altrimenti seleziona un supporto del formato di etichetta desiderato.",
    ),
    (
        "If the loaded paper matches the printer media, use the button below. To keep the current label size, choose matching media in Print Center instead.",
        "Se la carta caricata corrisponde al supporto della stampante, usa il pulsante qui sotto. Per mantenere il formato attuale dell’etichetta, scegli invece un supporto corrispondente nel Centro stampa.",
    ),
    ("Job status", "Stato del lavoro"),
    ("Label", "Etichetta"),
    (
        "Label height in millimeters",
        "Altezza dell’etichetta in millimetri",
    ),
    ("Label name", "Nome dell’etichetta"),
    (
        "Label setup (no selection)",
        "Impostazioni etichetta (nessuna selezione)",
    ),
    ("Label stock", "Tipo di etichette"),
    (
        "Label width in millimeters",
        "Larghezza dell’etichetta in millimetri",
    ),
    ("Labels, ready to go.", "Etichette pronte all’uso."),
    ("Left", "Sinistra"),
    ("MIT License", "Licenza MIT"),
    ("Main menu", "Menu principale"),
    (
        "Match label to printer media",
        "Adatta l’etichetta al supporto della stampante",
    ),
    (
        "Match output to printer media",
        "Adatta l’uscita al supporto della stampante",
    ),
    ("More from the author", "Altro dall’autore"),
    (
        "Move label earlier in the print queue",
        "Sposta l’etichetta più avanti nella coda di stampa",
    ),
    (
        "Move label later in the print queue",
        "Sposta l’etichetta più indietro nella coda di stampa",
    ),
    (
        "Move object one layer backward",
        "Sposta l’oggetto indietro di un livello",
    ),
    (
        "Move object one layer forward",
        "Sposta l’oggetto avanti di un livello",
    ),
    ("New label", "Nuova etichetta"),
    ("No folder chosen", "Nessuna cartella scelta"),
    (
        "No printer selected. Export is available without a printer.",
        "Nessuna stampante selezionata. L’esportazione è disponibile anche senza stampante.",
    ),
    ("Object", "Oggetto"),
    (
        "Object height in millimeters",
        "Altezza dell’oggetto in millimetri",
    ),
    (
        "Object horizontal position in millimeters",
        "Posizione orizzontale dell’oggetto in millimetri",
    ),
    ("Object text", "Testo dell’oggetto"),
    (
        "Object vertical position in millimeters",
        "Posizione verticale dell’oggetto in millimetri",
    ),
    (
        "Object width in millimeters",
        "Larghezza dell’oggetto in millimetri",
    ),
    ("Open", "Apri"),
    (
        "Open a saved label design",
        "Apri un disegno di etichetta salvato",
    ),
    ("Open import queue", "Apri coda di importazione"),
    (
        "Open imported labels for review",
        "Apri le etichette importate per il controllo",
    ),
    (
        "Open this label for review",
        "Apri questa etichetta per il controllo",
    ),
    ("Original / crop", "Originale / ritaglio"),
    (
        "Output label proportions",
        "Proporzioni dell’etichetta in uscita",
    ),
    ("Output label size", "Formato dell’etichetta in uscita"),
    ("Output settings", "Impostazioni di uscita"),
    ("Page", "Pagina"),
    ("Prepare your label", "Prepara la tua etichetta"),
    ("Preview row", "Riga in anteprima"),
    ("Preview row number", "Numero della riga in anteprima"),
    (
        "Preview the final label as it will print",
        "Visualizza l’anteprima dell’etichetta finale come verrà stampata",
    ),
    ("Print", "Stampa"),
    ("Print Center", "Centro stampa"),
    ("Print alignment test", "Prova di allineamento"),
    ("Print label   Ctrl+P", "Stampa etichetta   Ctrl+P"),
    (
        "Print label using the selected printer",
        "Stampa l’etichetta con la stampante selezionata",
    ),
    (
        "Print one label per row of a spreadsheet, filling ${column} placeholders",
        "Stampa un’etichetta per ogni riga di un foglio di calcolo, compilando i segnaposto ${column}",
    ),
    ("Print using raw ZPL", "Stampa con ZPL raw"),
    ("Printer & media", "Stampante e supporto"),
    ("Printer queue", "Coda della stampante"),
    ("Printer resolution", "Risoluzione della stampante"),
    ("Printer status", "Stato della stampante"),
    ("Printing terms", "Termini di stampa"),
    (
        "Prints a ruler label with a 1 mm border so you can measure the offset",
        "Stampa un’etichetta con righello e bordo di 1 mm per misurare lo scostamento",
    ),
    ("Properties", "Proprietà"),
    ("Properties panel", "Pannello proprietà"),
    (
        "Put ${column} placeholders in text, barcode, and QR content. Each row of your spreadsheet becomes one label.",
        "Inserisci i segnaposto ${column} nel testo, nel codice a barre e nel contenuto QR. Ogni riga del foglio di calcolo diventa un’etichetta.",
    ),
    ("QR code content", "Contenuto del codice QR"),
    ("QR content", "Contenuto QR"),
    ("Queue & diagnostics", "Coda e diagnostica"),
    ("Quit", "Esci"),
    (
        "Raw ZPL: verify printer compatibility and loaded label size.",
        "ZPL raw: verifica la compatibilità della stampante e il formato di etichetta caricato.",
    ),
    ("Recent documents", "Documenti recenti"),
    ("Recent prints", "Stampe recenti"),
    ("Redo (Ctrl+Y)", "Ripeti (Ctrl+Y)"),
    ("Refresh printers", "Aggiorna stampanti"),
    (
        "Remove this label from the import queue",
        "Rimuovi questa etichetta dalla coda di importazione",
    ),
    (
        "Requires a ZPL-compatible printer and raw CUPS queue.",
        "Richiede una stampante compatibile con ZPL e una coda CUPS raw.",
    ),
    ("Reset offset", "Azzera scostamento"),
    (
        "Reset the crop to use the entire original page",
        "Reimposta il ritaglio per usare l’intera pagina originale",
    ),
    ("Reset to entire page", "Ripristina pagina intera"),
    ("Right", "Destra"),
    ("Rotate", "Ruota"),
    ("Rotation", "Rotazione"),
    ("Save as…", "Salva con nome…"),
    ("Save changes?", "Salvare le modifiche?"),
    ("Save design (Ctrl+S)", "Salva disegno (Ctrl+S)"),
    (
        "Save your changes to keep them, or discard them to continue.",
        "Salva le modifiche per conservarle, oppure scartale per continuare.",
    ),
    (
        "Select an object on the canvas.",
        "Seleziona un oggetto nell’area di disegno.",
    ),
    ("Select label object", "Seleziona oggetto dell’etichetta"),
    (
        "Select printer media in Print Center before printing.",
        "Seleziona il supporto della stampante nel Centro stampa prima di stampare.",
    ),
    (
        "Set the canvas dimensions to the selected printer stock. Object sizes and positions are preserved; Ctrl+Z undoes this change.",
        "Imposta le dimensioni dell’area di disegno su quelle del supporto della stampante selezionata. Dimensioni e posizioni degli oggetti vengono conservate; Ctrl+Z annulla la modifica.",
    ),
    (
        "Set up your printer and check your next print run.",
        "Configura la stampante e controlla la prossima stampa.",
    ),
    (
        "Settings above are remembered for each printer. Use the offset if labels print slightly off-center.",
        "Le impostazioni qui sopra vengono ricordate per ogni stampante. Usa lo scostamento se le etichette escono leggermente decentrate.",
    ),
    (
        "Shape stroke width in millimeters",
        "Spessore del contorno della forma in millimetri",
    ),
    (
        "Shift-click to select multiple objects. Use Ctrl+C/V, Ctrl+D, Delete, Ctrl+Z/Y.",
        "Maiusc+clic per selezionare più oggetti. Usa Ctrl+C/V, Ctrl+D, Canc, Ctrl+Z/Y.",
    ),
    ("Show grid", "Mostra griglia"),
    ("Show value below bars", "Mostra il valore sotto le barre"),
    ("Snap to grid", "Aggancia alla griglia"),
    (
        "Text · ${date} and ${serial} are dynamic",
        "Testo · ${date} e ${serial} sono dinamici",
    ),
    ("Thermal label", "Etichetta termica"),
    (
        "These dimensions control the output and stock preview. Match them to the printer media size above.",
        "Queste dimensioni determinano l’uscita e l’anteprima del supporto. Falle corrispondere al formato del supporto della stampante qui sopra.",
    ),
    (
        "This row cannot be previewed. Printing will report the problem.",
        "Impossibile visualizzare l’anteprima di questa riga. La stampa segnalerà il problema.",
    ),
    ("Undo (Ctrl+Z)", "Annulla (Ctrl+Z)"),
    (
        "Update the output width and height to match the selected printer stock",
        "Aggiorna larghezza e altezza di uscita in base al supporto della stampante selezionata",
    ),
    ("Vertical", "Verticale"),
    (
        "Vertical print offset in millimeters",
        "Scostamento di stampa verticale in millimetri",
    ),
    ("View", "Visualizza"),
    (
        "View the next label (Alt+Right)",
        "Visualizza l’etichetta successiva (Alt+Freccia destra)",
    ),
    (
        "View the original document and adjust the crop",
        "Visualizza il documento originale e regola il ritaglio",
    ),
    (
        "View the previous label (Alt+Left)",
        "Visualizza l’etichetta precedente (Alt+Freccia sinistra)",
    ),
    ("WORKSPACE", "AREA DI LAVORO"),
    ("Watch a folder", "Monitora una cartella"),
    ("Watch for new labels", "Monitora nuove etichette"),
    (
        "Your label has unsaved changes.",
        "L’etichetta ha modifiche non salvate.",
    ),
    ("Your label workspace", "Il tuo spazio etichette"),
    ("Home", "Home"),
    ("Label Designer", "Editor etichette"),
    ("Import & Convert", "Importa e converti"),
    (
        "Open your workspace and label templates",
        "Apri l’area di lavoro e i modelli di etichetta",
    ),
    (
        "Create and edit a custom label",
        "Crea e modifica un’etichetta personalizzata",
    ),
    (
        "Import, crop, and prepare existing labels",
        "Importa, ritaglia e prepara etichette esistenti",
    ),
    (
        "Configure printer, stock, and queue settings",
        "Configura stampante, supporto e coda",
    ),
    ("Create a label", "Crea un’etichetta"),
    ("Build something of your own", "Realizza qualcosa di tuo"),
    (
        "Add text, shapes, barcodes and QR codes to a precisely sized canvas.",
        "Aggiungi testo, forme, codici a barre e codici QR a un’area di disegno dalle dimensioni precise.",
    ),
    ("Create new label", "Crea nuova etichetta"),
    ("Import & convert", "Importa e converti"),
    (
        "Get existing labels ready to print",
        "Prepara le etichette esistenti per la stampa",
    ),
    (
        "Open PDFs or images, remove instructions, review crops, then print in order.",
        "Apri PDF o immagini, rimuovi le istruzioni, controlla i ritagli e stampa in ordine.",
    ),
    ("Open existing labels", "Apri etichette esistenti"),
    ("Project & source code", "Progetto e codice sorgente"),
    (
        "Documentation, releases, and source",
        "Documentazione, versioni e sorgenti",
    ),
    ("Report an issue", "Segnala un problema"),
    (
        "Share a bug or suggest an improvement",
        "Segnala un errore o suggerisci un miglioramento",
    ),
    ("Created by", "Creato da"),
    (
        "Free to use, modify, and share",
        "Libero da usare, modificare e condividere",
    ),
    ("Thermal labels", "Etichette termiche"),
    ("Linux app", "App per Linux"),
    ("macOS app", "App per macOS"),
    ("Check for updates", "Controlla aggiornamenti"),
    (
        "Once a day, look on GitHub for a newer version of ThermalPrint",
        "Una volta al giorno, cerca su GitHub una versione più recente di ThermalPrint",
    ),
    (
        "Version {version} is available",
        "La versione {version} è disponibile",
    ),
    (
        "Open the download page for the new version",
        "Apri la pagina di download della nuova versione",
    ),
    ("Open source", "Open source"),
    ("Version copied", "Versione copiata"),
    (
        "Power tools for your desktop",
        "Strumenti avanzati per il tuo desktop",
    ),
    ("Battery health for GNOME", "Stato della batteria per GNOME"),
    ("Version", "Versione"),
    ("Preparing", "Preparazione"),
    (
        "Wait for the current operation to finish.",
        "Attendi il termine dell’operazione in corso.",
    ),
    ("Add a label", "Aggiungi un’etichetta"),
    (
        "Import a PDF or image to start preparing a print.",
        "Importa un PDF o un’immagine per iniziare a preparare la stampa.",
    ),
    ("Adjust the layout", "Modifica il layout"),
    (
        "The label would be clipped. Use Fit within paper or change the output dimensions.",
        "L’etichetta verrebbe tagliata. Usa Adatta al foglio o modifica le dimensioni di uscita.",
    ),
    ("Review the crop", "Controlla il ritaglio"),
    (
        "Check the original crop and barcode edges, then confirm the review in Extract.",
        "Controlla il ritaglio originale e i bordi dei codici a barre, poi conferma il controllo in Estrai.",
    ),
    ("Preparing preview", "Preparazione dell’anteprima"),
    (
        "The label preview is being generated.",
        "L’anteprima dell’etichetta è in fase di generazione.",
    ),
    ("Choose a printer", "Scegli una stampante"),
    (
        "Select an available printer before printing. You can still export a prepared label.",
        "Seleziona una stampante disponibile prima di stampare. Puoi comunque esportare l’etichetta preparata.",
    ),
    ("Choose printer media", "Scegli il supporto della stampante"),
    (
        "Select a supported media size that matches the loaded labels.",
        "Seleziona un formato supportato che corrisponda alle etichette caricate.",
    ),
    (
        "Label size differs from printer media",
        "Il formato dell’etichetta è diverso dal supporto",
    ),
    ("Ready to submit", "Pronto per l’invio"),
    ("Printer configured", "Stampante configurata"),
    ("Verify the loaded stock", "Verifica le etichette caricate"),
    (
        "The driver does not report dimensions for this media. Check that the loaded labels match the output size.",
        "Il driver non indica le dimensioni di questo supporto. Controlla che le etichette caricate corrispondano al formato di uscita.",
    ),
    (
        "Crop reviewed and output prepared. Check the loaded stock before printing.",
        "Ritaglio controllato e uscita preparata. Verifica le etichette caricate prima di stampare.",
    ),
    (
        "Media matches the output dimensions. Import or design a label to print.",
        "Il supporto corrisponde alle dimensioni di uscita. Importa o crea un’etichetta da stampare.",
    ),
    ("Blank custom", "Vuota personalizzata"),
    ("Shipping 4 × 6", "Spedizione 4 × 6"),
    ("Return address", "Indirizzo mittente"),
    ("Product barcode", "Codice a barre prodotto"),
    ("Inventory", "Magazzino"),
    ("QR code", "Codice QR"),
    ("Asset tracking", "Tracciamento cespiti"),
    ("Shelf", "Scaffale"),
    ("Price tag", "Cartellino prezzo"),
    ("Name label", "Etichetta nominativa"),
    ("Fragile", "Fragile"),
    ("Help", "Aiuto"),
    ("Help & Manual", "Aiuto e manuale"),
    (
        "Tray icon restored",
        "Icona nell’area di notifica ripristinata",
    ),
    (
        "Open the user manual in your browser (F1)",
        "Apri il manuale utente nel browser (F1)",
    ),
    ("Save as template…", "Salva come modello…"),
    (
        "Keep this design in your Templates menu, named after the label",
        "Conserva questo disegno nel menu Modelli, con il nome dell’etichetta",
    ),
    ("Smart guides", "Guide intelligenti"),
    (
        "Snap to other objects' edges and centers while dragging",
        "Aggancia ai bordi e ai centri degli altri oggetti durante il trascinamento",
    ),
    ("Show printable area", "Mostra area stampabile"),
    (
        "Shade the border your printer cannot print on",
        "Ombreggia il bordo su cui la stampante non può stampare",
    ),
    (
        "These objects reach into the printer's unprintable border and may be cut off:",
        "Questi oggetti entrano nel bordo non stampabile della stampante e potrebbero essere tagliati:",
    ),
    ("Your templates", "I tuoi modelli"),
    ("Remove this template", "Rimuovi questo modello"),
    ("Grid size", "Passo della griglia"),
    (
        "Grid size in millimeters",
        "Passo della griglia in millimetri",
    ),
    ("Align", "Allinea"),
    ("Distribute evenly", "Distribuisci uniformemente"),
    ("Center on label", "Centra nell’etichetta"),
    ("Lock all", "Blocca tutto"),
    ("Unlock all", "Sblocca tutto"),
    ("Rotate 90°", "Ruota di 90°"),
    (
        "Turn the object a quarter turn clockwise",
        "Ruota l’oggetto di un quarto di giro in senso orario",
    ),
    ("Flip horizontally", "Capovolgi orizzontalmente"),
    ("Flip vertically", "Capovolgi verticalmente"),
    ("Lock position and size", "Blocca posizione e dimensioni"),
    ("Italic", "Corsivo"),
    ("Inverse", "Inverso"),
    (
        "White letters on a black box",
        "Lettere bianche su riquadro nero",
    ),
    ("Wrap long lines", "Manda a capo le righe lunghe"),
    ("Shrink to fit the box", "Riduci per adattare al riquadro"),
    ("Line spacing", "Interlinea"),
    ("Line spacing multiplier", "Moltiplicatore dell’interlinea"),
    ("Text size", "Dimensione del testo"),
    (
        "Readable text size in points",
        "Dimensione del testo leggibile in punti",
    ),
    ("Text above the bars", "Testo sopra le barre"),
    (
        "QR error correction level",
        "Livello di correzione errori del QR",
    ),
    ("Contrast", "Contrasto"),
    (
        "Image contrast in percent",
        "Contrasto dell’immagine in percentuale",
    ),
    ("Cut-off", "Soglia"),
    (
        "Pixels darker than this print black",
        "I pixel più scuri di questo valore vengono stampati in nero",
    ),
    ("Invert black and white", "Inverti bianco e nero"),
    (
        "Reset image adjustments",
        "Reimposta le regolazioni dell’immagine",
    ),
    (
        "Spacing of the guide grid. Snapping moves in steps of a fifth of it.",
        "Spaziatura della griglia guida. L’aggancio si muove a passi di un quinto di essa.",
    ),
    (
        "A locked object cannot be moved, resized, rotated, or deleted from the canvas",
        "Un oggetto bloccato non può essere spostato, ridimensionato, ruotato o eliminato dall’area di disegno",
    ),
    (
        "Break lines at spaces so they fit the box width",
        "Va a capo agli spazi per rientrare nella larghezza del riquadro",
    ),
    (
        "Make the text smaller until all of it fits inside the box",
        "Rimpicciolisce il testo finché non entra tutto nel riquadro",
    ),
    (
        "More error correction survives more damage but makes a denser code",
        "Una correzione errori più alta tollera più danni ma crea un codice più fitto",
    ),
    (
        "How the image is reduced to black and white",
        "Come l’immagine viene ridotta in bianco e nero",
    ),
    ("Align left", "Allinea a sinistra"),
    ("Align center", "Allinea al centro"),
    ("Align right", "Allinea a destra"),
    ("Align top", "Allinea in alto"),
    ("Align middle", "Allinea a metà"),
    ("Align bottom", "Allinea in basso"),
    ("Distribute horizontally", "Distribuisci orizzontalmente"),
    ("Distribute vertically", "Distribuisci verticalmente"),
    (
        "Center horizontally on label",
        "Centra orizzontalmente nell’etichetta",
    ),
    (
        "Center vertically on label",
        "Centra verticalmente nell’etichetta",
    ),
    (
        "Lock all selected objects",
        "Blocca tutti gli oggetti selezionati",
    ),
    (
        "Unlock all selected objects",
        "Sblocca tutti gli oggetti selezionati",
    ),
    (
        "Return the image mode, contrast, and cut-off to their defaults",
        "Riporta modalità immagine, contrasto e soglia ai valori predefiniti",
    ),
    ("Website", "Sito web"),
    ("Wi-Fi", "Wi-Fi"),
    ("Contact card", "Scheda contatto"),
    ("Email", "Email"),
    ("Phone number", "Numero di telefono"),
    ("Build the content", "Componi il contenuto"),
    ("Kind of QR content", "Tipo di contenuto QR"),
    ("Web address", "Indirizzo web"),
    ("Network name", "Nome della rete"),
    ("Password", "Password"),
    ("WPA / WPA2", "WPA / WPA2"),
    ("WEP", "WEP"),
    ("No password", "Nessuna password"),
    ("Hidden network", "Rete nascosta"),
    ("Name", "Nome"),
    ("Organization", "Organizzazione"),
    ("Phone", "Telefono"),
    ("Email address", "Indirizzo email"),
    ("Address", "Indirizzo"),
    ("Subject", "Oggetto"),
    ("Message", "Messaggio"),
    ("Use this content", "Usa questo contenuto"),
    (
        "Replace the QR content with what you entered",
        "Sostituisce il contenuto del QR con quanto inserito",
    ),
    (
        "Unsaved changes from your last session were found:",
        "Sono state trovate modifiche non salvate dell’ultima sessione:",
    ),
    ("Restore", "Ripristina"),
    (
        "Reopen the design from your last session as an unsaved copy",
        "Riapre il disegno dell’ultima sessione come copia non salvata",
    ),
    ("Delete the recovered copy", "Elimina la copia recuperata"),
    ("Template gallery", "Galleria dei modelli"),
    ("Search", "Cerca"),
    ("Search templates", "Cerca modelli"),
    (
        "Nothing saved yet. Use File → Save as template… to add one.",
        "Ancora niente di salvato. Usa File → Salva come modello… per aggiungerne uno.",
    ),
    ("Print on a sheet", "Stampa su foglio"),
    ("Paper", "Carta"),
    ("Resolution", "Risoluzione"),
    ("Columns", "Colonne"),
    ("Rows", "Righe"),
    ("Page margin", "Margine della pagina"),
    (
        "Page margin in millimeters",
        "Margine della pagina in millimetri",
    ),
    ("How many labels", "Quante etichette"),
    ("Number of labels", "Numero di etichette"),
    ("Fit as many as possible", "Inseriscine il più possibile"),
    (
        "Choose the most columns and rows of this label size that fit the page",
        "Sceglie il maggior numero di colonne e righe di questo formato di etichetta che entra nella pagina",
    ),
    (
        "The selected printer does not list this paper. You can still save a PDF.",
        "La stampante selezionata non elenca questa carta. Puoi comunque salvare un PDF.",
    ),
    ("Save as PDF", "Salva come PDF"),
    (
        "Save the sheet as a PDF file",
        "Salva il foglio come file PDF",
    ),
    ("Print sheet", "Stampa foglio"),
    (
        "Send the sheet to the selected printer",
        "Invia il foglio alla stampante selezionata",
    ),
    ("labels per page", "etichette per pagina"),
    ("page", "pagina"),
    ("pages", "pagine"),
    ("Print a number range", "Stampa un intervallo numerico"),
    (
        "Put ${serial} in text, barcode, or QR content. Use ${serial:4} for numbers padded with zeros, like 0007. Add a prefix by typing it before the number, for example INV-${serial:4}.",
        "Inserisci ${serial} nel testo, nel codice a barre o nel contenuto QR. Usa ${serial:4} per numeri completati con zeri, come 0007. Aggiungi un prefisso scrivendolo prima del numero, ad esempio INV-${serial:4}.",
    ),
    ("First number", "Primo numero"),
    ("Step", "Passo"),
    ("Step between numbers", "Incremento tra i numeri"),
    ("Serials", "Seriali"),
    (
        "This design has no ${serial} yet, so every label would be the same.",
        "Questo disegno non contiene ancora ${serial}, quindi tutte le etichette sarebbero uguali.",
    ),
    ("Print labels:", "Stampa etichette:"),
    (
        "Every label is checked first; nothing prints if one has a problem.",
        "Ogni etichetta viene controllata prima; non si stampa nulla se una ha un problema.",
    ),
    ("Template gallery…", "Galleria dei modelli…"),
    (
        "Browse the built-in templates and your own with previews",
        "Sfoglia i modelli inclusi e i tuoi, con anteprime",
    ),
    ("Print on a sheet…", "Stampa su foglio…"),
    ("Print a number range…", "Stampa un intervallo numerico…"),
    (
        "Print labels numbered by ${serial} with a start, step, and count",
        "Stampa etichette numerate con ${serial} indicando inizio, incremento e quantità",
    ),
    ("Address book", "Rubrica indirizzi"),
    (
        "Nothing saved yet. Select a text object and choose Save to address book.",
        "Ancora niente di salvato. Seleziona un oggetto di testo e scegli Salva nella rubrica.",
    ),
    ("Remove this address", "Rimuovi questo indirizzo"),
    ("Symbols", "Simboli"),
    ("Your logos", "I tuoi loghi"),
    ("Remove this logo", "Rimuovi questo logo"),
    ("Symbols and logos", "Simboli e loghi"),
    (
        "Auto-length (continuous roll)",
        "Lunghezza automatica (rotolo continuo)",
    ),
    (
        "Print only as long as the content needs, plus a bottom margin. Use it with continuous label rolls.",
        "Stampa solo la lunghezza richiesta dal contenuto, più un margine inferiore. Da usare con rotoli di etichette continui.",
    ),
    ("Bottom margin", "Margine inferiore"),
    (
        "Bottom margin in millimeters",
        "Margine inferiore in millimetri",
    ),
    ("Printed length", "Lunghezza stampata"),
    ("Save to address book", "Salva nella rubrica"),
    (
        "Keep this text, named after its first line, in your address book",
        "Conserva questo testo nella rubrica, con il nome della prima riga",
    ),
    ("Font", "Carattere"),
    (
        "This font is not installed on this computer, so the built-in font is used.",
        "Questo carattere non è installato su questo computer, quindi viene usato quello incluso.",
    ),
    (
        "Add a font from a .ttf or .otf file",
        "Aggiungi un carattere da un file .ttf o .otf",
    ),
    ("Save as logo", "Salva come logo"),
    (
        "Keep this image under Symbols and logos so you can add it to any label",
        "Conserva questa immagine in Simboli e loghi per aggiungerla a qualsiasi etichetta",
    ),
    ("Prints as", "Viene stampato come"),
    ("SSCC helper", "Assistente SSCC"),
    (
        "An SSCC numbers one pallet or parcel: extension digit, your GS1 company prefix, and a serial reference. The check digit is added for you.",
        "Un SSCC numera un pallet o un collo: cifra di estensione, prefisso aziendale GS1 e riferimento seriale. La cifra di controllo viene aggiunta automaticamente.",
    ),
    ("Extension digit", "Cifra di estensione"),
    ("Company prefix", "Prefisso aziendale"),
    ("Serial reference", "Riferimento seriale"),
    ("Use this SSCC", "Usa questo SSCC"),
    (
        "Replace the barcode content with (00) and the SSCC",
        "Sostituisce il contenuto del codice a barre con (00) e l’SSCC",
    ),
    (
        "The logistics barcode for pallets and cartons. Type GS1 data such as (01)09506000134352(10)LOT7.",
        "Il codice a barre logistico per pallet e cartoni. Digita dati GS1 come (01)09506000134352(10)LOT7.",
    ),
    (
        "A small square symbol for GS1 data such as (01)09506000134352(10)LOT7. Put a batch or serial last.",
        "Un piccolo simbolo quadrato per dati GS1 come (01)09506000134352(10)LOT7. Metti per ultimo il lotto o il numero di serie.",
    ),
    ("Rotate 90° when printing", "Ruota di 90° in stampa"),
    (
        "For wide content: design the label turned on its side so the text reads straight, and it is rotated 90° when it prints, to fit the label stock as loaded.",
        "Per contenuti larghi: disegna l’etichetta girata sul fianco, così il testo si legge dritto; in stampa viene ruotata di 90° per adattarsi alle etichette caricate.",
    ),
    (
        "Rotated 90° counterclockwise to print on",
        "Ruotata di 90° in senso antiorario per stampare su",
    ),
    (
        "Rotated 90° clockwise to print on",
        "Ruotata di 90° in senso orario per stampare su",
    ),
    ("Rotate the other way", "Ruota nell’altro senso"),
    (
        "Which way the design faces on the printed label. Check “As printed” beside the canvas.",
        "Come è orientato il disegno sull’etichetta stampata. Controlla “Come stampata” accanto all’area di disegno.",
    ),
    (
        "Not available with rotated printing.",
        "Non disponibile con la stampa ruotata.",
    ),
    ("Rotated printing.", "Stampa ruotata."),
    (
        "You are designing the label on its side. When it prints, it is rotated 90° counterclockwise to fit",
        "Stai disegnando l’etichetta sul fianco. In stampa viene ruotata di 90° in senso antiorario per adattarsi a",
    ),
    (
        "You are designing the label on its side. When it prints, it is rotated 90° clockwise to fit",
        "Stai disegnando l’etichetta sul fianco. In stampa viene ruotata di 90° in senso orario per adattarsi a",
    ),
    (
        "See “As printed” in the corner.",
        "Vedi “Come stampata” nell’angolo.",
    ),
    ("As printed", "Come stampata"),
    (
        "Rotated printing: Print rotates it 90° to fit",
        "Stampa ruotata: Stampa la ruota di 90° per adattarla a",
    ),
    ("Default (DejaVu Sans)", "Predefinito (DejaVu Sans)"),
    (
        "Built in · prints the same everywhere",
        "Incluso · si stampa uguale ovunque",
    ),
    ("Your fonts", "I tuoi caratteri"),
    ("On this computer", "Su questo computer"),
    ("Search fonts", "Cerca caratteri"),
    ("No fonts match.", "Nessun carattere corrisponde."),
    (
        "This font has no bold style. Choose a bold font instead.",
        "Questo carattere non ha il grassetto. Scegli invece un carattere in grassetto.",
    ),
    (
        "Another computer needs this font installed to print the label the same way.",
        "Un altro computer deve avere installato questo carattere per stampare l’etichetta allo stesso modo.",
    ),
    (
        "Condensed (Noto Sans Condensed)",
        "Condensato (Noto Sans Condensed)",
    ),
    (
        "Monospace (DejaVu Sans Mono)",
        "A spaziatura fissa (DejaVu Sans Mono)",
    ),
    ("Serif (DejaVu Serif)", "Con grazie (DejaVu Serif)"),
    (
        "Headline (Noto Sans Display ExtraCondensed Black)",
        "Titolo (Noto Sans Display ExtraCondensed Black)",
    ),
    ("Rounded (Varela Round)", "Arrotondato (Varela Round)"),
    ("Choose a font", "Scegli un carattere"),
    // Label footer
    ("Label footer", "Piè di pagina dell’etichetta"),
    (
        "The footer QR code was left out because there is not enough blank space at the bottom of this label for it. The message still prints.",
        "Il codice QR a piè di pagina è stato omesso perché in fondo a questa etichetta non c’è abbastanza spazio bianco. Il messaggio viene comunque stampato.",
    ),
    (
        "Print a footer message",
        "Stampa un messaggio a piè di pagina",
    ),
    ("Footer message", "Messaggio a piè di pagina"),
    ("QR code link or text", "Link o testo del codice QR"),
    (
        "Footer QR code content",
        "Contenuto del codice QR a piè di pagina",
    ),
    (
        "Enter a message to print the footer. The QR code prints only with a message.",
        "Inserisci un messaggio per stampare il piè di pagina. Il codice QR si stampa solo con un messaggio.",
    ),
    (
        "Scan a test print with your phone before printing a batch.",
        "Scansiona una stampa di prova con il telefono prima di stampare in serie.",
    ),
    ("Reset footer", "Reimposta piè di pagina"),
    (
        "The QR text is too long to encode. Shorten it.",
        "Il testo del QR è troppo lungo da codificare. Accorcialo.",
    ),
    (
        "The footer QR code was left out because it would be large on this short label. The message still prints.",
        "Il codice QR a piè di pagina è stato omesso perché risulterebbe grande su questa etichetta corta. Il messaggio viene comunque stampato.",
    ),
    // 0.15.0: designer footer, overlap warning, symbols
    (
        "Add a QR code before the message",
        "Aggiungi un codice QR prima del messaggio",
    ),
    (
        "Turn the footer off and restore the default message, QR code link, and alignment",
        "Disattiva il piè di pagina e ripristina messaggio, link del codice QR e allineamento predefiniti",
    ),
    (
        "The footer was left out: part of the design is in the blank space it needs at the bottom of the label. Move objects up, choose another alignment, or turn the footer off. The label size is unchanged.",
        "Il piè di pagina è stato omesso: parte del disegno occupa lo spazio bianco che gli serve in fondo all’etichetta. Sposta gli oggetti più in alto, scegli un altro allineamento o disattiva il piè di pagina. Il formato dell’etichetta resta invariato.",
    ),
    (
        "The footer was left out: the label is too small for it inside the printable area.",
        "Il piè di pagina è stato omesso: l’etichetta è troppo piccola per contenerlo nell’area stampabile.",
    ),
    (
        "Adds a small message, and if you like a QR code, along the bottom of labels you design here when you print them. Imported shipping labels never get a footer.",
        "Aggiunge un piccolo messaggio, e se vuoi un codice QR, in fondo alle etichette create qui quando le stampi. Le etichette di spedizione importate non ricevono mai un piè di pagina.",
    ),
    (
        "Choose where the whole footer sits along the bottom edge. Pick a side where your design leaves blank space.",
        "Scegli dove collocare l’intero piè di pagina lungo il bordo inferiore. Scegli un lato in cui il disegno lascia spazio bianco.",
    ),
    (
        "The label size and printable area never change. If that spot is not blank or is outside the printable area, the QR code, or the whole footer, is left out and a note says why. Exports do not include the footer.",
        "Il formato dell’etichetta e l’area stampabile non cambiano mai. Se il punto scelto non è libero o è fuori dall’area stampabile, il codice QR, o l’intero piè di pagina, viene omesso e una nota spiega il motivo. Le esportazioni non includono il piè di pagina.",
    ),
    (
        "Put the whole footer, QR code included, at the bottom-left",
        "Colloca l’intero piè di pagina, codice QR compreso, in basso a sinistra",
    ),
    (
        "Put the whole footer, QR code included, at the bottom center",
        "Colloca l’intero piè di pagina, codice QR compreso, in basso al centro",
    ),
    (
        "Put the whole footer, QR code included, at the bottom-right",
        "Colloca l’intero piè di pagina, codice QR compreso, in basso a destra",
    ),
    (
        "The footer fits: the canvas shows it where it will print.",
        "Il piè di pagina ci sta: l’area di disegno mostra dove verrà stampato.",
    ),
    ("Footer", "Piè di pagina"),
    (
        "Show the label footer settings in the properties panel",
        "Mostra le impostazioni del piè di pagina nel pannello proprietà",
    ),
    (
        "Print is off while a barcode or QR code overlaps another object. Move or resize them so they no longer touch, and Print turns back on.",
        "La stampa è disattivata finché un codice a barre o QR si sovrappone a un altro oggetto. Spostali o ridimensionali in modo che non si tocchino più e Stampa tornerà attivo.",
    ),
    (
        "Overlap: these codes touch another object, so Print is off until they are apart. Move or resize them:",
        "Sovrapposizione: questi codici toccano un altro oggetto, quindi la stampa è disattivata finché non vengono separati. Spostali o ridimensionali:",
    ),
    ("This side up", "Questo lato in alto"),
    ("Keep dry", "Tenere all’asciutto"),
    ("Recycling", "Riciclo"),
    ("Hazard", "Pericolo"),
    ("Do not stack", "Non impilare"),
    ("Keep cool", "Tenere al fresco"),
    ("Keep out of sunlight", "Tenere al riparo dal sole"),
    ("Package", "Pacco"),
    // Interface reorganization
    (
        "Check every barcode and QR code for content, size, clear space, overlap, and clipping",
        "Controlla contenuto, dimensioni, spazio libero, sovrapposizioni e tagli di ogni codice a barre e QR",
    ),
    (
        "Choose a printer on the Printer tab first. Stock profiles belong to a printer.",
        "Scegli prima una stampante nella scheda Stampante. I profili etichette appartengono a una stampante.",
    ),
    ("Compact layout", "Layout compatto"),
    ("Hide other notes", "Nascondi altre note"),
    ("Label footer…", "Piè di pagina dell’etichetta…"),
    ("Label footer (on)…", "Piè di pagina (attivo)…"),
    (
        "Labels you print are listed here, so you can open or reprint them.",
        "Le etichette che stampi sono elencate qui, così puoi riaprirle o ristamparle.",
    ),
    ("More notes", "Altre note"),
    (
        "Tighter spacing, so more fits on a small screen",
        "Spaziatura ridotta, per far stare più cose su uno schermo piccolo",
    ),
    ("Zoom to 100%", "Zoom al 100%"),
    ("Printer", "Stampante"),
    ("Automation", "Automazione"),
    (
        "Place copies of this label on one page of any paper size your printer supports, for an office printer or a sheet of sticky labels. ${serial} counts up from one label to the next.",
        "Dispone copie di questa etichetta su una pagina di qualsiasi formato di carta supportato dalla stampante, per una stampante da ufficio o un foglio di etichette adesive. ${serial} avanza da un’etichetta alla successiva.",
    ),
    ("Printer paper size", "Formato carta della stampante"),
    ("Custom size", "Formato personalizzato"),
    (
        "Place several labels on one page of any paper size",
        "Dispone più etichette su una pagina di qualsiasi formato",
    ),
    (
        "Choose the paper or labels loaded in the printer. Custom uses the output dimensions.",
        "Scegli la carta o le etichette caricate nella stampante. Personalizzato usa le dimensioni di uscita.",
    ),
    (
        "Choose a printer and paper size, check alignment, and save it all as a stock profile you can load later.",
        "Scegli stampante e formato carta, controlla l’allineamento e salva tutto come profilo etichette da caricare in seguito.",
    ),
    ("Use the paper size", "Usa il formato della carta"),
    ("Choose printer", "Scegli stampante"),
    ("Looking for printers…", "Ricerca delle stampanti…"),
    (
        "No printers found. Add a printer in your system settings, then refresh.",
        "Nessuna stampante trovata. Aggiungine una nelle impostazioni di sistema, poi aggiorna.",
    ),
    ("Choose a printer first.", "Scegli prima una stampante."),
    ("Paper or label size", "Formato carta o etichetta"),
    ("Custom dimensions", "Dimensioni personalizzate"),
    (
        "This printer does not list its paper sizes. Configure them in its driver.",
        "Questa stampante non elenca i formati carta. Configurali nel suo driver.",
    ),
    ("Saves:", "Salva:"),
    (
        "For example: 4 × 6 shipping labels",
        "Ad esempio: etichette di spedizione 4 × 6",
    ),
    ("Replace stock profile", "Sostituisci profilo etichette"),
    ("Stock profile saved", "Profilo etichette salvato"),
    (
        "A profile with this name already exists for this printer. Saving replaces it.",
        "Esiste già un profilo con questo nome per questa stampante. Salvando verrà sostituito.",
    ),
    (
        "You have reached the limit of saved stock profiles. Delete one to add another.",
        "Hai raggiunto il limite di profili etichette salvati. Eliminane uno per aggiungerne un altro.",
    ),
    (
        "A stock profile remembers a printer with its paper size, resolution, and alignment. Load one to switch to all of it at once.",
        "Un profilo etichette ricorda una stampante con formato carta, risoluzione e allineamento. Caricane uno per cambiare tutto in una volta.",
    ),
    (
        "No saved stock yet. Set up the printer and paper, then save them below.",
        "Nessun profilo salvato. Configura stampante e carta, poi salvali qui sotto.",
    ),
    ("Load", "Carica"),
    (
        "This printer is not connected",
        "Questa stampante non è collegata",
    ),
    ("Delete stock profile?", "Eliminare il profilo etichette?"),
    ("Stock profile deleted", "Profilo etichette eliminato"),
    (
        "Choose the printer you will print on.",
        "Scegli la stampante con cui stamperai.",
    ),
    (
        "Choose the size loaded in the printer. Label printers list their label sizes; office printers list every paper size they support, such as Letter, Legal, or A4.",
        "Scegli il formato caricato nella stampante. Le stampanti per etichette elencano i formati delle etichette; quelle da ufficio tutti i formati carta supportati, come Letter, Legal o A4.",
    ),
    (
        "Optional. Print one test page and compare its 1 mm border to the edges. If it is off, move it with the offsets.",
        "Facoltativo. Stampa una pagina di prova e confronta il bordo di 1 mm con i margini del foglio. Se è fuori posto, correggilo con gli scostamenti.",
    ),
    (
        "Name this setup so you can switch back to it in one click from Label stock.",
        "Dai un nome a questa configurazione per tornarvi con un clic da Tipo di etichette.",
    ),
    (
        "It is now the active profile. Switch profiles any time from Active profile at the top of Print Center.",
        "Ora è il profilo attivo. Puoi cambiare profilo in qualsiasi momento da Profilo attivo, in cima al Centro stampa.",
    ),
    ("Finish", "Fine"),
    ("Set up another", "Configurane un altro"),
    ("Active profile:", "Profilo attivo:"),
    ("Stock profile updated", "Profilo etichette aggiornato"),
    ("None", "Nessuno"),
    (
        "Changed since it was loaded",
        "Modificato dopo il caricamento",
    ),
    ("Update profile", "Aggiorna profilo"),
    ("Active", "Attivo"),
    (
        "Save the current printer, paper, resolution, and alignment into this profile",
        "Salva in questo profilo stampante, carta, risoluzione e allineamento attuali",
    ),
    (
        "Changed since it was loaded. Update profile saves the changes.",
        "Modificato dopo il caricamento. Aggiorna profilo salva le modifiche.",
    ),
    ("Saved and active:", "Salvato e attivo:"),
    (
        "Save the current setup as a new profile",
        "Salva la configurazione attuale come nuovo profilo",
    ),
    ("Unsaved", "Non salvato"),
    ("rotated printing", "stampa ruotata"),
    ("{count} objects", "{count} oggetti"),
    ("1 copy", "1 copia"),
    ("{count} copies", "{count} copie"),
    (
        "Printer media: {media}",
        "Supporto della stampante: {media}",
    ),
    ("Not selected", "Non selezionato"),
    ("Custom — matches output", "Personalizzato — come l’uscita"),
    (
        "{count} imported labels queued",
        "{count} etichette importate in coda",
    ),
    (
        "Print queue · {count} labels",
        "Coda di stampa · {count} etichette",
    ),
    ("Label {n} of {total}", "Etichetta {n} di {total}"),
    ("Queued labels", "Etichette in coda"),
    (
        "Print all {count} labels in order",
        "Stampa tutte le {count} etichette in ordine",
    ),
    ("Recently opened", "Aperti di recente"),
    ("of {total}", "di {total}"),
    (
        "Advanced layout & resolution",
        "Layout e risoluzione avanzati",
    ),
    (
        "Demo workspace · All sample labels are fictional",
        "Area dimostrativa · Tutte le etichette di esempio sono fittizie",
    ),
    ("Automatic", "Automatico"),
    ("Manual", "Manuale"),
    ("Full page", "Pagina intera"),
    ("Preview", "Anteprima"),
    ("01  EXTRACT", "01  ESTRAI"),
    ("02  PAPER & LAYOUT", "02  CARTA E LAYOUT"),
    ("03  PRINT & EXPORT", "03  STAMPA ED ESPORTA"),
    (
        "Automatically detect the label region",
        "Rileva automaticamente l’area dell’etichetta",
    ),
    (
        "Manually adjust the crop on the original document",
        "Regola manualmente il ritaglio sul documento originale",
    ),
    (
        "Use the entire page without cropping",
        "Usa l’intera pagina senza ritaglio",
    ),
    (
        "Paper boundary · Final output uses the full-resolution render",
        "Bordo della carta · L’uscita finale usa il rendering a piena risoluzione",
    ),
    (
        "Original document · Green boundary is the crop · Crop before rotating",
        "Documento originale · Il bordo verde è il ritaglio · Ritaglia prima di ruotare",
    ),
    (
        "Likely thermal label printer",
        "Probabile stampante termica per etichette",
    ),
    (
        "Likely label printer · check media",
        "Probabile stampante per etichette · controlla il supporto",
    ),
    (
        "Supports label-sized media · verify printer type",
        "Supporta formati etichetta · verifica il tipo di stampante",
    ),
    (
        "Printer type unknown · check its driver and paper",
        "Tipo di stampante sconosciuto · controlla driver e carta",
    ),
    (
        "Margins & image enhancement",
        "Margini e miglioramento immagine",
    ),
    (
        "Print through the printer driver",
        "Stampa tramite il driver della stampante",
    ),
    (
        "Recommended. The printer's driver handles the label size and printing.",
        "Consigliato. Il driver della stampante gestisce il formato dell’etichetta e la stampa.",
    ),
    ("Print using raw TSPL", "Stampa con TSPL raw"),
    (
        "Raw TSPL: verify printer compatibility and loaded label size.",
        "TSPL raw: verifica la compatibilità della stampante e il formato di etichetta caricato.",
    ),
    (
        "For TSPL printers such as many 4 × 6 shipping printers. Requires a raw CUPS queue. The printer keeps its own gap calibration.",
        "Per stampanti TSPL, come molte stampanti per spedizioni 4 × 6. Richiede una coda CUPS raw. La stampante mantiene la propria calibrazione dell’intervallo.",
    ),
    (
        "For TSPL printers such as many 4 × 6 shipping printers. Requires a printer that accepts RAW jobs. The printer keeps its own gap calibration.",
        "Per stampanti TSPL, come molte stampanti per spedizioni 4 × 6. Richiede una stampante che accetti lavori RAW. La stampante mantiene la propria calibrazione dell’intervallo.",
    ),
    (
        "Sample design · editable text, barcode, and QR code",
        "Disegno di esempio · testo, codice a barre e codice QR modificabili",
    ),
    // 0.20.0: status and error messages, printing terms, and sample labels
    (
        "Could not create the settings folder",
        "Impossibile creare la cartella delle impostazioni",
    ),
    (
        "Could not save the address book",
        "Impossibile salvare la rubrica indirizzi",
    ),
    (
        "An address needs a name and some text",
        "Un indirizzo richiede un nome e del testo",
    ),
    (
        "The name can have {MAX_NAME} characters and the address {MAX_ADDRESS}",
        "Il nome può avere {MAX_NAME} caratteri e l’indirizzo {MAX_ADDRESS}",
    ),
    (
        "The address book is full ({MAX_ENTRIES}). Remove an entry first",
        "La rubrica è piena ({MAX_ENTRIES}). Rimuovi prima una voce",
    ),
    (
        "No settings folder is available",
        "Nessuna cartella delle impostazioni disponibile",
    ),
    (
        "has several pages, so it was not printed automatically. Review it in the queue.",
        "ha più pagine, quindi non è stato stampato automaticamente. Controllalo nella coda.",
    ),
    (
        "needs a review, so it was not printed automatically. Check the crop in the queue.",
        "richiede un controllo, quindi non è stato stampato automaticamente. Verifica il ritaglio nella coda.",
    ),
    (
        "No application settings folder",
        "Nessuna cartella delle impostazioni dell’app",
    ),
    (
        "The desktop does not provide a status tray. Enable a StatusNotifier/AppIndicator extension.",
        "Il desktop non offre un’area di notifica. Attiva un’estensione StatusNotifier/AppIndicator.",
    ),
    (
        "ThermalPrint · automatic printing off",
        "ThermalPrint · stampa automatica disattivata",
    ),
    (
        "ThermalPrint · automatic printing paused",
        "ThermalPrint · stampa automatica in pausa",
    ),
    (
        "ThermalPrint · watching for labels",
        "ThermalPrint · in attesa di etichette",
    ),
    (
        "No desktop configuration folder",
        "Nessuna cartella di configurazione del desktop",
    ),
    (
        "Startup is disabled in Windows. Enable ThermalPrint in Settings → Apps → Startup.",
        "L’avvio automatico è disattivato in Windows. Attiva ThermalPrint in Impostazioni → App → Avvio.",
    ),
    (
        "Cannot open startup settings: {code}",
        "Impossibile aprire le impostazioni di avvio: {code}",
    ),
    (
        "Cannot update startup settings: {result}",
        "Impossibile aggiornare le impostazioni di avvio: {result}",
    ),
    (
        "The file is larger than {value} MB",
        "Il file supera {value} MB",
    ),
    (
        "Could not read the header row",
        "Impossibile leggere la riga di intestazione",
    ),
    (
        "The first row must name the columns",
        "La prima riga deve indicare i nomi delle colonne",
    ),
    (
        "More than {MAX_COLUMNS} columns",
        "Più di {MAX_COLUMNS} colonne",
    ),
    (
        "Column {value} has no name",
        "La colonna {value} non ha un nome",
    ),
    (
        "Two columns are named \"{header}\"",
        "Due colonne si chiamano “{header}”",
    ),
    (
        "Could not read a data row",
        "Impossibile leggere una riga di dati",
    ),
    (
        "More than {MAX_ROWS} rows. Split the file into smaller batches",
        "Più di {MAX_ROWS} righe. Dividi il file in lotti più piccoli",
    ),
    (
        "The file has a header but no data rows",
        "Il file ha un’intestazione ma nessuna riga di dati",
    ),
    ("Row", "Riga"),
    (
        "Invalid alignment-test geometry",
        "Geometria della prova di allineamento non valida",
    ),
    (
        "The alignment test is too large at {dpi} DPI. Choose a lower resolution",
        "La prova di allineamento è troppo grande a {dpi} DPI. Scegli una risoluzione inferiore",
    ),
    (
        "The printer's unprintable margins leave no room for an alignment pattern",
        "I margini non stampabili della stampante non lasciano spazio per un motivo di allineamento",
    ),
    (
        "The printer's unprintable margins leave no room for the alignment cross",
        "I margini non stampabili della stampante non lasciano spazio per la croce di allineamento",
    ),
    ("Invalid line spacing", "Interlinea non valida"),
    ("Invalid image contrast", "Contrasto immagine non valido"),
    (
        "Invalid barcode text size",
        "Dimensione del testo del codice a barre non valida",
    ),
    ("Invalid font name", "Nome del carattere non valido"),
    ("QR logo is too large", "Il logo del QR è troppo grande"),
    ("Invalid QR logo size", "Dimensione del logo QR non valida"),
    ("Text", "Testo"),
    ("Barcode", "Codice a barre"),
    ("Rectangle", "Rettangolo"),
    ("Ellipse", "Ellisse"),
    ("Line", "Linea"),
    ("Horizontal divider", "Divisore orizzontale"),
    ("Vertical divider", "Divisore verticale"),
    ("Image", "Immagine"),
    ("Untitled label", "Etichetta senza titolo"),
    (
        "Unsupported .thermalprint version {version}",
        "Versione .thermalprint {version} non supportata",
    ),
    (
        "Design exceeds document limits",
        "Il disegno supera i limiti del documento",
    ),
    (
        "Invalid label dimensions",
        "Dimensioni dell’etichetta non valide",
    ),
    ("Invalid grid size", "Passo della griglia non valido"),
    ("Invalid bottom margin", "Margine inferiore non valido"),
    ("Invalid design object", "Oggetto del disegno non valido"),
    ("Invalid text object", "Oggetto di testo non valido"),
    (
        "Barcode data is too long",
        "I dati del codice a barre sono troppo lunghi",
    ),
    ("Invalid line width", "Spessore della linea non valido"),
    (
        "Embedded image exceeds the 9 MB limit",
        "L’immagine incorporata supera il limite di 9 MB",
    ),
    (
        "Design file exceeds 16 MB",
        "Il file del disegno supera 16 MB",
    ),
    (
        "CUSTOM SHIPPING LABEL · NOT POSTAGE",
        "SPEDIZIONE PERSONALIZZATA · NON AFFRANCATA",
    ),
    (
        "FROM\nYour name\nStreet address\nCity, region ZIP",
        "MITTENTE\nIl tuo nome\nVia e numero\nCAP, città, provincia",
    ),
    (
        "SHIP TO\nRecipient name\nStreet address\nCity, region ZIP",
        "DESTINATARIO\nNome del destinatario\nVia e numero\nCAP, città, provincia",
    ),
    (
        "Add your own reference or QR code. This label is not carrier postage.",
        "Aggiungi un riferimento o un codice QR. Questa etichetta non è un’affrancatura.",
    ),
    (
        "Your name\nStreet address\nCity, region ZIP",
        "Il tuo nome\nVia e numero\nCAP, città, provincia",
    ),
    ("PRODUCT NAME", "NOME PRODOTTO"),
    ("INVENTORY ITEM", "ARTICOLO DI MAGAZZINO"),
    ("ASSET NAME", "NOME DEL BENE"),
    ("AISLE A · BIN 01", "CORSIA A · POSTO 01"),
    ("$9.99", "9,99 €"),
    ("YOUR NAME", "IL TUO NOME"),
    ("CABLE A-01", "CAVO A-01"),
    ("PRODUCT", "PRODOTTO"),
    ("FRAGILE\nHANDLE WITH CARE", "FRAGILE\nMANEGGIARE CON CURA"),
    (
        "Barcode data is empty",
        "I dati del codice a barre sono vuoti",
    ),
    (
        "Code 128 currently accepts printable ASCII",
        "Code 128 accetta attualmente caratteri ASCII stampabili",
    ),
    (
        "UPC-A requires 11 or 12 digits",
        "UPC-A richiede 11 o 12 cifre",
    ),
    (
        "EAN-8 requires 7 digits, or 8 including the check digit",
        "EAN-8 richiede 7 cifre, oppure 8 con la cifra di controllo",
    ),
    (
        "ITF requires an even number of digits",
        "ITF richiede un numero pari di cifre",
    ),
    (
        "Codabar must start and end with A, B, C, or D and use digits or - $ : / . + between",
        "Codabar deve iniziare e finire con A, B, C o D e usare in mezzo cifre o - $ : / . +",
    ),
    ("Data Matrix is a 2D symbol", "Data Matrix è un simbolo 2D"),
    (
        "Data Matrix data cannot be encoded: {e}",
        "Impossibile codificare i dati Data Matrix: {e}",
    ),
    (
        "Data Matrix is too small; enlarge the object or use shorter data",
        "Data Matrix è troppo piccolo; ingrandisci l’oggetto o usa meno dati",
    ),
    (
        "Barcode is too narrow at {dpi} DPI. Widen it or use a shorter value.",
        "Il codice a barre è troppo stretto a {dpi} DPI. Allargalo o usa un valore più breve.",
    ),
    ("The image is larger than 9 MB", "L’immagine supera 9 MB"),
    (
        "The image could not be read",
        "Impossibile leggere l’immagine",
    ),
    (
        "The logo is too detailed; use a simpler image",
        "Il logo è troppo dettagliato; usa un’immagine più semplice",
    ),
    (
        "QR data cannot be encoded",
        "Impossibile codificare i dati QR",
    ),
    (
        "QR code is too small; enlarge the object",
        "Il codice QR è troppo piccolo; ingrandisci l’oggetto",
    ),
    (
        "QR code is too small for a logo; enlarge the object or remove the logo",
        "Il codice QR è troppo piccolo per un logo; ingrandisci l’oggetto o rimuovi il logo",
    ),
    (
        "The QR logo could not be read",
        "Impossibile leggere il logo del QR",
    ),
    ("Image exceeds 9 MB", "L’immagine è oltre i 9 MB"),
    (
        "Object exceeds render limit",
        "L’oggetto supera il limite di rendering",
    ),
    (
        "Rotated object exceeds render limit",
        "L’oggetto ruotato supera il limite di rendering",
    ),
    (
        "This design has no barcodes or QR codes.",
        "Questo disegno non contiene codici a barre né codici QR.",
    ),
    (
        "A code or other object extends beyond the label. Move it inside the paper.",
        "Un codice o un altro oggetto esce dall’etichetta. Spostalo dentro il foglio.",
    ),
    (
        "{count} code(s) passed content, size, and clear-space checks at {dpi} DPI. Check a physical print with your scanner.",
        "{count} codice/i ha superato i controlli di contenuto, dimensioni e spazio libero a {dpi} DPI. Verifica una stampa con il tuo lettore.",
    ),
    (
        "{value} #{id} overlaps another object. Move the objects apart to preserve the code and its clear space.",
        "{value} #{id} si sovrappone a un altro oggetto. Allontana gli oggetti per preservare il codice e il suo spazio libero.",
    ),
    ("Choose 203, 300, or 600 DPI", "Scegli 203, 300 o 600 DPI"),
    (
        "The label is too large at {dpi} DPI. Choose a lower resolution",
        "L’etichetta è troppo grande a {dpi} DPI. Scegli una risoluzione inferiore",
    ),
    (
        "{value} #{id} extends past paper edge",
        "{value} #{id} supera il bordo del foglio",
    ),
    (
        "Create a label or choose a template",
        "Crea un’etichetta o scegli un modello",
    ),
    (
        "Label matched to the stock profile: {width} × {length} mm",
        "Etichetta adattata al profilo etichette: {width} × {length} mm",
    ),
    (
        "Locked objects cannot be deleted. Unlock them first.",
        "Gli oggetti bloccati non possono essere eliminati. Sbloccali prima.",
    ),
    ("Saved {value}", "{value} salvato"),
    ("Save failed: {error}", "Salvataggio non riuscito: {error}"),
    ("ThermalPrint design", "Disegno ThermalPrint"),
    ("Template replaced", "Modello sostituito"),
    ("Saved as a template", "Salvato come modello"),
    (
        "Could not save the template: {error}",
        "Impossibile salvare il modello: {error}",
    ),
    (
        "Could not open the template: {error}",
        "Impossibile aprire il modello: {error}",
    ),
    (
        "Design restored · save to keep it",
        "Disegno ripristinato · salva per conservarlo",
    ),
    (
        "Template opened · save to keep your label",
        "Modello aperto · salva per conservare l’etichetta",
    ),
    (
        "Past label opened as a copy · save to keep it",
        "Etichetta precedente aperta come copia · salva per conservarla",
    ),
    ("Design opened", "Disegno aperto"),
    (
        "Cannot open design: {error}",
        "Impossibile aprire il disegno: {error}",
    ),
    (
        "Operation failed unexpectedly",
        "L’operazione è fallita in modo imprevisto",
    ),
    ("Exporting design…", "Esportazione del disegno…"),
    ("Exported {value}", "{value} esportato"),
    (
        "Choose a printer in Print Center",
        "Scegli una stampante nel Centro stampa",
    ),
    ("Submitting design to CUPS…", "Invio del disegno a CUPS…"),
    (
        "Submitting design to Windows…",
        "Invio del disegno a Windows…",
    ),
    ("Template removed", "Modello rimosso"),
    ("Preparing sheet…", "Preparazione del foglio…"),
    (
        "Saved {count} sheet(s) as PDF",
        "{count} foglio/i salvato/i come PDF",
    ),
    (
        "Stopped at sheet {value} of {count}: {e}",
        "Interrotto al foglio {value} di {count}: {e}",
    ),
    (
        "Submitted {count} sheet(s). Use Job status to check the queue.",
        "{count} foglio/i inviato/i. Usa Stato del lavoro per controllare la coda.",
    ),
    ("Printing number range…", "Stampa dell’intervallo numerico…"),
    (
        "{file} · {count} rows · {count2} columns",
        "{file} · {count} righe · {count2} colonne",
    ),
    (
        "This design has no ${column} placeholders yet. Type them into a text, barcode, or QR object, for example ${Name}.",
        "Questo disegno non ha ancora segnaposto ${column}. Inseriscili in un testo, un codice a barre o un QR, ad esempio ${Name}.",
    ),
    (
        "The design uses ${{name}} but the file has no column with that name.",
        "Il disegno usa ${{name}} ma il file non ha una colonna con quel nome.",
    ),
    ("Columns not used: {value}", "Colonne non usate: {value}"),
    ("of {count}", "di {count}"),
    (
        "Print {count} labels{suffix}",
        "Stampa {count} etichette{suffix}",
    ),
    (" × {copies} copies", " × {copies} copie"),
    ("Printing batch…", "Stampa del lotto…"),
    ("batch of", "lotto di"),
    (
        "Nothing was printed. {value}",
        "Non è stato stampato nulla. {value}",
    ),
    (
        "Stopped at {noun} {index} of {total}: {error}",
        "Interrotto a: {noun} {index} di {total}: {error}",
    ),
    (
        "Submitted {total} labels. Use Job status to check the queue.",
        "{total} etichette inviate. Usa Stato del lavoro per controllare la coda.",
    ),
    ("Design preview: {e}", "Anteprima del disegno: {e}"),
    ("PDF document", "Documento PDF"),
    ("PNG image", "Immagine PNG"),
    ("SVG vector", "Vettoriale SVG"),
    ("ZPL label", "Etichetta ZPL"),
    ("TSPL label", "Etichetta TSPL"),
    (
        "Requires a ZPL-compatible printer that accepts RAW jobs.",
        "Richiede una stampante compatibile con ZPL che accetti lavori RAW.",
    ),
    (
        "This label is the printer stock turned on its side. Keep designing it this way and rotate it 90° when it prints. Ctrl+Z undoes this change.",
        "Questa etichetta è il supporto della stampante girato sul fianco. Continua a disegnarla così e ruotala di 90° in stampa. Ctrl+Z annulla la modifica.",
    ),
    (
        "Rotated printing: the label is rotated 90° when it prints",
        "Stampa ruotata: l’etichetta viene ruotata di 90° in stampa",
    ),
    (
        "Label matched to printer media: {width} × {height} mm",
        "Etichetta adattata al supporto della stampante: {width} × {height} mm",
    ),
    ("Address removed", "Indirizzo rimosso"),
    (
        "Saved {name} to the address book",
        "{name} salvato nella rubrica",
    ),
    (
        "Could not save the address: {error}",
        "Impossibile salvare l’indirizzo: {error}",
    ),
    (
        "Could not read the logo: {error}",
        "Impossibile leggere il logo: {error}",
    ),
    ("Logo removed", "Logo rimosso"),
    (
        "Logo added to the QR code · the code now uses High error correction",
        "Logo aggiunto al codice QR · ora usa la correzione errori Alta",
    ),
    (
        "Could not use that logo: {error}",
        "Impossibile usare quel logo: {error}",
    ),
    (
        "Saved to your logos · find it under Symbols and logos",
        "Salvato nei tuoi loghi · lo trovi in Simboli e loghi",
    ),
    (
        "Could not save the logo: {error}",
        "Impossibile salvare il logo: {error}",
    ),
    ("Your text", "Il tuo testo"),
    (
        "Name\nStreet address\nCity, region ZIP",
        "Nome\nVia e numero\nCAP, città, provincia",
    ),
    (
        "Image could not be read or exceeds 9 MB",
        "Impossibile leggere l’immagine, oppure supera 9 MB",
    ),
    ("Select an object", "Seleziona un oggetto"),
    ("{count} objects selected", "{count} oggetti selezionati"),
    ("Auto", "Auto"),
    ("Font {name} added", "Carattere {name} aggiunto"),
    ("Original", "Originale"),
    ("Black and white", "Bianco e nero"),
    ("Dithered", "Retinato"),
    (
        "Draw the picture as it is and let the printer convert it",
        "Disegna l’immagine così com’è e lascia che la converta la stampante",
    ),
    (
        "Every pixel becomes black or white. Good for logos and line art",
        "Ogni pixel diventa nero o bianco. Adatto a loghi e disegni al tratto",
    ),
    (
        "Shading made of black dots. Good for photos",
        "Sfumature fatte di punti neri. Adatto alle foto",
    ),
    (
        "Check digit {digit} is added when printed",
        "La cifra di controllo {digit} viene aggiunta in stampa",
    ),
    (
        "The check digit is correct",
        "La cifra di controllo è corretta",
    ),
    (
        "Wrong check digit: it should be {digit}",
        "Cifra di controllo errata: dovrebbe essere {digit}",
    ),
    (
        "A compact barcode for letters, digits, and product references.",
        "Un codice a barre compatto per lettere, cifre e riferimenti di prodotto.",
    ),
    (
        "A barcode for uppercase letters, digits, and a limited set of symbols.",
        "Un codice a barre per lettere maiuscole, cifre e pochi simboli.",
    ),
    (
        "A denser alternative to Code 39 for letters, digits, and symbols.",
        "Un’alternativa più compatta a Code 39 per lettere, cifre e simboli.",
    ),
    (
        "A short retail barcode for small packages. Enter 7 digits, or 8 with the check digit.",
        "Un codice commerciale corto per piccole confezioni. Inserisci 7 cifre, oppure 8 con quella di controllo.",
    ),
    (
        "Digits only, in pairs. Common on shipping cartons.",
        "Solo cifre, a coppie. Comune sui cartoni da spedizione.",
    ),
    (
        "Digits and a few symbols, framed by A–D. Used in libraries and blood banks.",
        "Cifre e alcuni simboli, racchiusi tra A–D. Usato in biblioteche e banche del sangue.",
    ),
    (
        "A small square 2D symbol for tiny parts and labels. Keep the object roughly square.",
        "Un piccolo simbolo 2D quadrato per parti ed etichette minuscole. Mantieni l’oggetto all’incirca quadrato.",
    ),
    (
        "No clear content found. Full page preserved; choose a crop manually.",
        "Nessun contenuto chiaro trovato. Pagina intera conservata; scegli il ritaglio manualmente.",
    ),
    (
        "Whitespace trimmed with a safety buffer. Check all edges and barcode quiet zones before printing.",
        "Spazi bianchi rifilati con un margine di sicurezza. Controlla tutti i bordi e le zone libere dei codici prima di stampare.",
    ),
    (
        "Likely shipping label selected; separate instructions are excluded from the processed preview and print. Check every edge and barcode quiet zone before confirming.",
        "Selezionata la probabile etichetta di spedizione; le istruzioni separate sono escluse da anteprima e stampa. Controlla ogni bordo e zona libera prima di confermare.",
    ),
    (
        "Separate content groups found. Full page preserved. Select a candidate and confirm that all shipping information and barcode quiet zones remain.",
        "Trovati gruppi di contenuto separati. Pagina intera conservata. Seleziona un’area e conferma che restino tutti i dati di spedizione e le zone libere.",
    ),
    (
        "Document exceeds the 256 MB import limit",
        "Il documento supera il limite di importazione di 256 MB",
    ),
    (
        "Cannot render PDF. Encrypted or damaged PDFs may need to be re-exported",
        "Impossibile elaborare il PDF. I PDF cifrati o danneggiati potrebbero dover essere riesportati",
    ),
    (
        "Cannot render PDF. Install libpdfium.so or Poppler utilities (pdfinfo and pdftoppm). Encrypted or damaged PDFs may need to be re-exported.",
        "Impossibile elaborare il PDF. Installa libpdfium.so o le utilità Poppler (pdfinfo e pdftoppm). I PDF cifrati o danneggiati potrebbero dover essere riesportati.",
    ),
    (
        "Unsupported or damaged image",
        "Immagine non supportata o danneggiata",
    ),
    (
        "Image exceeds the 45 megapixel limit",
        "L’immagine supera il limite di 45 megapixel",
    ),
    (
        "Missing application directory",
        "Cartella dell’applicazione mancante",
    ),
    ("Could not load PDFium", "Impossibile caricare PDFium"),
    (
        "Page is outside the document",
        "La pagina è fuori dal documento",
    ),
    (
        "PDF page exceeds the 45 megapixel render limit",
        "La pagina PDF supera il limite di rendering di 45 megapixel",
    ),
    (
        "PDF has no page count",
        "Il PDF non indica il numero di pagine",
    ),
    (
        "Missing PDF page dimensions",
        "Dimensioni della pagina PDF mancanti",
    ),
    (
        "PDF page exceeds the render limit",
        "La pagina PDF supera il limite di rendering",
    ),
    (
        "PDF render failed: {value}",
        "Rendering del PDF non riuscito: {value}",
    ),
    ("Label exceeds 50 MB", "L’etichetta supera 50 MB"),
    (
        "Cannot read automatic print reservations",
        "Impossibile leggere le prenotazioni di stampa automatica",
    ),
    (
        "No reservation folder",
        "Nessuna cartella delle prenotazioni",
    ),
    (
        "This label was already submitted or needs review after an interrupted print. Review it and use Print manually if another copy is wanted.",
        "Questa etichetta è già stata inviata o va controllata dopo una stampa interrotta. Controllala e stampa manualmente se vuoi un’altra copia.",
    ),
    (
        "Automatic print history is full. Review and clear duplicate protection in Print Center.",
        "La cronologia di stampa automatica è piena. Controlla e cancella la protezione dai duplicati nel Centro stampa.",
    ),
    (
        "Automatic print history is full",
        "La cronologia di stampa automatica è piena",
    ),
    (
        "Resolve clipping before exporting",
        "Risolvi il contenuto tagliato prima di esportare",
    ),
    (
        "Choose a .pdf, .png, or .svg filename",
        "Scegli un nome file .pdf, .png o .svg",
    ),
    (
        "Choose a .ttf or .otf font file",
        "Scegli un file di carattere .ttf o .otf",
    ),
    (
        "The font file could not be read",
        "Impossibile leggere il file del carattere",
    ),
    (
        "The font file is larger than 20 MB",
        "Il file del carattere supera 20 MB",
    ),
    (
        "This is not a usable font: {e}",
        "Questo carattere non è utilizzabile: {e}",
    ),
    (
        "The font file name is not usable",
        "Il nome del file del carattere non è utilizzabile",
    ),
    (
        "Could not create the fonts folder",
        "Impossibile creare la cartella dei caratteri",
    ),
    (
        "You already have {MAX_FONTS} fonts. Remove one first",
        "Hai già {MAX_FONTS} caratteri. Rimuovine uno prima",
    ),
    (
        "Could not store the font",
        "Impossibile salvare il carattere",
    ),
    (
        "({ai}) is not a supported GS1 identifier",
        "({ai}) non è un identificatore GS1 supportato",
    ),
    (
        "({ai}) must be digits only",
        "({ai}) deve contenere solo cifre",
    ),
    (
        "({ai}) needs {len} digits{value}",
        "({ai}) richiede {len} cifre{value}",
    ),
    (
        ", or {value} without the check digit",
        ", oppure {value} senza la cifra di controllo",
    ),
    (
        "({ai}) has a wrong check digit",
        "({ai}) ha una cifra di controllo errata",
    ),
    (
        "({ai}) must be a date as YYMMDD",
        "({ai}) deve essere una data nel formato AAMMGG",
    ),
    (
        "({ai}) needs 1 to {max} digits",
        "({ai}) richiede da 1 a {max} cifre",
    ),
    (
        "({ai}) needs 1 to {max} characters",
        "({ai}) richiede da 1 a {max} caratteri",
    ),
    (
        "({ai}) accepts letters, digits, and symbols but no spaces or brackets",
        "({ai}) accetta lettere, cifre e simboli, ma non spazi o parentesi",
    ),
    (
        "Enter GS1 data such as (01)09506000134352(10)LOT7",
        "Inserisci dati GS1 come (01)09506000134352(10)LOT7",
    ),
    (
        "GS1 data must look like (01)09506000134352(10)LOT7",
        "I dati GS1 devono avere la forma (01)09506000134352(10)LOT7",
    ),
    ("A bracket is not closed", "Una parentesi non è chiusa"),
    ("({ai}) appears twice", "({ai}) compare due volte"),
    (
        "In a GS1 Data Matrix, put the variable-length field (such as batch or serial) last",
        "In un GS1 Data Matrix, metti per ultimo il campo a lunghezza variabile (come lotto o seriale)",
    ),
    (
        "The extension digit is 0 to 9",
        "La cifra di estensione va da 0 a 9",
    ),
    (
        "The company prefix is 6 to 12 digits",
        "Il prefisso aziendale ha da 6 a 12 cifre",
    ),
    (
        "The serial reference is digits only",
        "Il riferimento seriale contiene solo cifre",
    ),
    (
        "The serial reference can have at most {room} digits with this prefix",
        "Con questo prefisso il riferimento seriale può avere al massimo {room} cifre",
    ),
    ("About {term}", "Informazioni su {term}"),
    (
        "A little printing clarity",
        "Un po’ di chiarezza sulla stampa",
    ),
    (
        "Plain-language explanations, all in one place.",
        "Spiegazioni in parole semplici, tutte in un unico posto.",
    ),
    (
        "Search terms or explanations…",
        "Cerca termini o spiegazioni…",
    ),
    (
        "Show all printing terms",
        "Mostra tutti i termini di stampa",
    ),
    ("No matching terms", "Nessun termine corrispondente"),
    (
        "Try a word such as printer, image, or barcode, or clear the search.",
        "Prova una parola come stampante, immagine o codice a barre, oppure cancella la ricerca.",
    ),
    ("Open in your browser: {url}", "Apri nel browser: {url}"),
    ("Imported label", "Etichetta importata"),
    (
        "History path has no folder",
        "Il percorso della cronologia non ha una cartella",
    ),
    ("No history folder", "Nessuna cartella della cronologia"),
    (
        "Printer media dimensions are invalid",
        "Le dimensioni del supporto della stampante non sono valide",
    ),
    (
        "The output is too large at {dpi} DPI. Choose a lower resolution",
        "L’uscita è troppo grande a {dpi} DPI. Scegli una risoluzione inferiore",
    ),
    (
        "Invalid paper or scaling settings",
        "Impostazioni di carta o scala non valide",
    ),
    (
        "Margins leave no printable area",
        "I margini non lasciano un’area stampabile",
    ),
    (
        "{width_mm} mm too wide and {height_mm} mm too tall",
        "{width_mm} mm troppo largo e {height_mm} mm troppo alto",
    ),
    ("{width_mm} mm too wide", "{width_mm} mm troppo largo"),
    ("{height_mm} mm too tall", "{height_mm} mm troppo alto"),
    (
        "Content is reduced to {value}% of its source size. Small text and barcode modules may become unreadable.",
        "Il contenuto è ridotto al {value}% della dimensione originale. Testi piccoli e barre potrebbero diventare illeggibili.",
    ),
    (
        "Source pixels are enlarged. Increasing resolution cannot recover missing barcode detail.",
        "I pixel di origine vengono ingranditi. Aumentare la risoluzione non recupera i dettagli mancanti dei codici.",
    ),
    (
        "Image physical size is estimated at 300 DPI. Verify dimensions when using Actual size.",
        "La dimensione fisica dell’immagine è stimata a 300 DPI. Verifica le misure quando usi Dimensioni reali.",
    ),
    (
        "Black-and-white thresholding is enabled. Inspect fine bars before printing.",
        "La soglia bianco e nero è attiva. Controlla le barre sottili prima di stampare.",
    ),
    (
        "Open Windows printer",
        "Apertura della stampante di Windows",
    ),
    (
        "Query Windows printer",
        "Interrogazione della stampante di Windows",
    ),
    (
        "Read Windows printer information",
        "Lettura delle informazioni sulla stampante di Windows",
    ),
    (
        "Enumerate Windows printers",
        "Elenco delle stampanti di Windows",
    ),
    (
        "Printer driver did not return print settings",
        "Il driver non ha restituito le impostazioni di stampa",
    ),
    (
        "Could not load printer settings",
        "Impossibile caricare le impostazioni della stampante",
    ),
    (
        "Select a size advertised by the Windows printer",
        "Seleziona un formato proposto dalla stampante di Windows",
    ),
    (
        "Selected printer resolution is no longer supported",
        "La risoluzione selezionata non è più supportata",
    ),
    (
        "Invalid printer resolution",
        "Risoluzione della stampante non valida",
    ),
    (
        "Printer driver rejected the print settings",
        "Il driver ha rifiutato le impostazioni di stampa",
    ),
    (
        "Create Windows printer device context",
        "Creazione del contesto di periferica della stampante di Windows",
    ),
    (
        "Printer driver did not report a usable resolution",
        "Il driver non ha indicato una risoluzione utilizzabile",
    ),
    (
        "Selected media is {width_mm} × {height_mm} mm, but the Windows driver configured {actual_w} × {actual_h} mm. Check the selected label size and driver paper setting.",
        "Il supporto scelto misura {width_mm} × {height_mm} mm, ma il driver di Windows ha impostato {actual_w} × {actual_h} mm. Controlla il formato etichetta e la carta nel driver.",
    ),
    (
        "Windows printer driver returned invalid printable-area metrics",
        "Il driver di Windows ha restituito misure non valide dell’area stampabile",
    ),
    (
        "Printer driver changed the requested resolution",
        "Il driver ha cambiato la risoluzione richiesta",
    ),
    (
        "Printer selection has changed. Refresh printers and try again.",
        "La stampante selezionata è cambiata. Aggiorna le stampanti e riprova.",
    ),
    (
        "Copies must be between 1 and 999",
        "Le copie devono essere comprese tra 1 e 999",
    ),
    (
        "Printing blocked: content would be clipped",
        "Stampa bloccata: il contenuto verrebbe tagliato",
    ),
    (
        "Printing blocked: content extends {value} mm beyond printable width and {value2} mm beyond printable height (left {value3}, right {value4}, top {value5}, bottom {value6}). Reduce scale, move content inward, or choose media with a larger printable area.",
        "Stampa bloccata: il contenuto supera di {value} mm la larghezza stampabile e di {value2} mm l’altezza stampabile (sinistra {value3}, destra {value4}, alto {value5}, basso {value6}). Riduci la scala, sposta il contenuto verso l’interno o scegli un supporto con area stampabile più ampia.",
    ),
    (
        "Start Windows print job",
        "Avvio del lavoro di stampa di Windows",
    ),
    ("Start label page", "Avvio della pagina etichetta"),
    (
        "Send label raster to printer driver",
        "Invio dell’immagine dell’etichetta al driver",
    ),
    ("Finish label page", "Chiusura della pagina etichetta"),
    (
        "Submit Windows print job",
        "Invio del lavoro di stampa di Windows",
    ),
    (
        "Job {id} submitted to the Windows print queue",
        "Lavoro {id} inviato alla coda di stampa di Windows",
    ),
    ("Offline", "Non in linea"),
    ("Paused", "In pausa"),
    ("Out of paper", "Carta esaurita"),
    ("Paper jam", "Inceppamento carta"),
    ("Printer error", "Errore della stampante"),
    ("Available", "Disponibile"),
    (
        "{printer}: {state}\nPending jobs: {cJobs}",
        "{printer}: {state}\nLavori in attesa: {cJobs}",
    ),
    ("Start raw {name} print job", "Avvio del lavoro {name} raw"),
    ("Start raw {name} label", "Avvio dell’etichetta {name} raw"),
    (
        "Write raw {name} label",
        "Scrittura dell’etichetta {name} raw",
    ),
    (
        "Printer accepted only {written} of {len} {name} bytes",
        "La stampante ha accettato solo {written} di {len} byte {name}",
    ),
    (
        "Finish raw {name} label",
        "Chiusura dell’etichetta {name} raw",
    ),
    ("Submit raw {name} job", "Invio del lavoro {name} raw"),
    (
        "{copies} {name} copies submitted in job {id}",
        "{copies} copie {name} inviate nel lavoro {id}",
    ),
    (
        "Output is {width} × {height} mm; printer media is {w} × {h} mm. Choose matching media or change the output dimensions.",
        "L’uscita misura {width} × {height} mm; il supporto della stampante {w} × {h} mm. Scegli un supporto corrispondente o modifica le dimensioni di uscita.",
    ),
    ("Select media", "Seleziona supporto"),
    (
        "Custom — match output dimensions",
        "Personalizzato — come le dimensioni di uscita",
    ),
    (
        "{code} — driver-defined size",
        "{code} — formato definito dal driver",
    ),
    (
        "The selected printer does not support custom media",
        "La stampante selezionata non supporta formati personalizzati",
    ),
    (
        "Custom media dimensions are invalid",
        "Le dimensioni del formato personalizzato non sono valide",
    ),
    (
        "The printer did not report dimensions for the selected media",
        "La stampante non ha indicato le dimensioni del supporto scelto",
    ),
    (
        "{program} failed. Check that CUPS is running and its client utilities are installed.",
        "{program} non è riuscito. Controlla che CUPS sia in esecuzione e che le utilità client siano installate.",
    ),
    (
        "Printing is not connected. In a terminal run: sudo snap connect thermalprint:cups cups:cups (install the cups Snap first if needed)",
        "La stampa non è collegata. In un terminale esegui: sudo snap connect thermalprint:cups cups:cups (installa prima lo Snap cups se necessario)",
    ),
    (
        "This printer queue is paused or offline in CUPS",
        "Questa coda di stampa è in pausa o non in linea in CUPS",
    ),
    (
        "This printer did not answer. It may be off or disconnected",
        "Questa stampante non ha risposto. Potrebbe essere spenta o scollegata",
    ),
    (
        "Select an advertised printer media size. If the driver exposes no media, configure a label queue in CUPS first.",
        "Seleziona un formato proposto dalla stampante. Se il driver non ne propone, configura prima una coda etichette in CUPS.",
    ),
    (
        "CUPS did not accept the job",
        "CUPS non ha accettato il lavoro",
    ),
    (
        "CUPS rejected the job: {value}",
        "CUPS ha rifiutato il lavoro: {value}",
    ),
    ("Job submitted to CUPS", "Lavoro inviato a CUPS"),
    (
        "No pending jobs. This does not confirm physical delivery.",
        "Nessun lavoro in attesa. Questo non conferma la stampa effettiva.",
    ),
    (
        "Printer selection changed",
        "La stampante selezionata è cambiata",
    ),
    (
        "CUPS rejected raw {name}: {value}",
        "CUPS ha rifiutato il {name} raw: {value}",
    ),
    (
        "{copies} {name} copies submitted. Last job: {last}",
        "{copies} copie {name} inviate. Ultimo lavoro: {last}",
    ),
    ("Could not start {program}", "Impossibile avviare {program}"),
    (
        "{program} did not answer within {value} seconds",
        "{program} non ha risposto entro {value} secondi",
    ),
    (
        "Enter a phone number with digits only, such as +1 555 0100",
        "Inserisci un numero di telefono di sole cifre, ad esempio +1 555 0100",
    ),
    (
        "Enter a web address without spaces",
        "Inserisci un indirizzo web senza spazi",
    ),
    (
        "Only http and https addresses are supported",
        "Sono supportati solo indirizzi http e https",
    ),
    ("Enter the network name", "Inserisci il nome della rete"),
    (
        "Enter the password, or choose an open network",
        "Inserisci la password o scegli una rete aperta",
    ),
    (
        "Enter a name for the contact card",
        "Inserisci un nome per la scheda contatto",
    ),
    (
        "The email address does not look right",
        "L’indirizzo email non sembra corretto",
    ),
    (
        "Enter a valid email address",
        "Inserisci un indirizzo email valido",
    ),
    (
        "Could not create the recovery folder",
        "Impossibile creare la cartella di recupero",
    ),
    (
        "Could not store the recovery copy",
        "Impossibile salvare la copia di recupero",
    ),
    (
        "The sheet settings are not valid numbers",
        "Le impostazioni del foglio non sono numeri validi",
    ),
    (
        "The paper size is not valid",
        "Il formato della carta non è valido",
    ),
    (
        "Use 1 to 50 columns and rows",
        "Usa da 1 a 50 colonne e righe",
    ),
    (
        "{columns}×{rows} labels of {label_w} × {label_h} mm do not fit on a {pw} × {ph} mm page with these margins",
        "{columns}×{rows} etichette da {label_w} × {label_h} mm non stanno in una pagina da {pw} × {ph} mm con questi margini",
    ),
    (
        "There are no labels to place",
        "Non ci sono etichette da disporre",
    ),
    (
        "Every label on a sheet must have the same size",
        "Tutte le etichette di un foglio devono avere lo stesso formato",
    ),
    (
        "The sheet is too large at {dpi} DPI. Choose a lower resolution",
        "Il foglio è troppo grande a {dpi} DPI. Scegli una risoluzione inferiore",
    ),
    (
        "Could not create the logos folder",
        "Impossibile creare la cartella dei loghi",
    ),
    (
        "You already have {MAX_LOGOS} saved logos. Remove one first",
        "Hai già {MAX_LOGOS} loghi salvati. Rimuovine uno prima",
    ),
    (
        "That file is not one of your logos",
        "Quel file non è uno dei tuoi loghi",
    ),
    ("Could not remove the logo", "Impossibile rimuovere il logo"),
    (
        "Resolve clipping before TSPL output",
        "Risolvi il contenuto tagliato prima dell’uscita TSPL",
    ),
    (
        "Design and prepare thermal labels for Windows 11.",
        "Crea e prepara etichette termiche per Windows 11.",
    ),
    (
        "Copy ThermalPrint version information",
        "Copia le informazioni sulla versione di ThermalPrint",
    ),
    (
        "{title}. {subtitle}. Opens in your browser",
        "{title}. {subtitle}. Si apre nel browser",
    ),
    (
        "Label with an object near the edge",
        "Etichetta con un oggetto vicino al bordo",
    ),
    ("TOO CLOSE TO THE EDGE", "TROPPO VICINO AL BORDO"),
    (
        "Label with a safe margin",
        "Etichetta con margine di sicurezza",
    ),
    ("NEAR THE EDGE", "VICINO AL BORDO"),
    ("Photo label", "Etichetta con foto"),
    ("Scan to track", "Scansiona per tracciare"),
    ("Demo thermal printer", "Stampante termica dimostrativa"),
    ("Office inkjet", "Stampante da ufficio"),
    ("Square 4 × 4", "Quadrata 4 × 4"),
    ("Legal paper", "Carta Legal"),
    (
        "Demo thermal printer · example queue",
        "Stampante termica dimostrativa · coda di esempio",
    ),
    (
        "Northline · shipping label",
        "Northline · etichetta di spedizione",
    ),
    (
        "SMALL BATCH GOODS / ORDER TP-1048",
        "PICCOLE SERIE / ORDINE TP-1048",
    ),
    (
        "FROM\nNorthline Studio\n42 Demo Lane\nExample City, CA 00000",
        "MITTENTE\nNorthline Studio\nVia Dimostrativa 42\n00000 Città Esempio",
    ),
    ("SHIP TO", "DESTINATARIO"),
    (
        "Alex Morgan\n123 Example Street\nSample City, CA 00000",
        "Alex Rossi\nVia Esempio 123\n00000 Borgo Esempio",
    ),
    (
        "DEMO LABEL / NOT POSTAGE",
        "ETICHETTA DEMO / NON AFFRANCATA",
    ),
    ("Fragile carton", "Scatola fragile"),
    (
        "Handle with care · this side up · order TP-1048",
        "Maneggiare con cura · questo lato in alto · ordine TP-1048",
    ),
    ("Customer label", "Etichetta cliente"),
    ("Ship to: ${Name}", "Per: ${Name}"),
    ("Shelf tag", "Etichetta da scaffale"),
    ("Close window", "Chiudi finestra"),
    ("Restore window", "Ripristina finestra"),
    ("Maximize window", "Ingrandisci finestra"),
    ("Minimize window", "Riduci a icona la finestra"),
    (
        "Background printing needs a tray icon: {error}",
        "La stampa in background richiede un’icona nell’area di notifica: {error}",
    ),
    (
        "The desktop status tray is not ready.",
        "L’area di notifica del desktop non è pronta.",
    ),
    (
        "Cannot create a tray icon. Enable your desktop's tray support and try again: {error}",
        "Impossibile creare l’icona di notifica. Attiva il supporto del desktop e riprova: {error}",
    ),
    (
        "Cannot disable startup: {error}",
        "Impossibile disattivare l’avvio automatico: {error}",
    ),
    (
        "Cannot update startup: {error}",
        "Impossibile aggiornare l’avvio automatico: {error}",
    ),
    (
        "Duplicate protection cleared",
        "Protezione dai duplicati cancellata",
    ),
    ("Driver code: {m}", "Codice del driver: {m}"),
    (
        "{printer} · {copies} copies · {width_mm} × {height_mm} mm · {dpi} DPI · {media}",
        "{printer} · {copies} copie · {width_mm} × {height_mm} mm · {dpi} DPI · {media}",
    ),
    (
        "The recorded printer is unavailable. Open the label and choose a printer.",
        "La stampante registrata non è disponibile. Apri l’etichetta e scegli una stampante.",
    ),
    ("Reprinting label…", "Ristampa dell’etichetta…"),
    (
        "Open this saved design for review before sending raw {value} again.",
        "Apri e controlla questo disegno salvato prima di inviare di nuovo {value} raw.",
    ),
    (
        "Saved design is unavailable",
        "Il disegno salvato non è disponibile",
    ),
    (
        "The saved design changed. Open it for review before printing.",
        "Il disegno salvato è cambiato. Aprilo e controllalo prima di stampare.",
    ),
    (
        "Source label is unavailable",
        "L’etichetta di origine non è disponibile",
    ),
    (
        "The source label changed. Open it for review before printing.",
        "L’etichetta di origine è cambiata. Aprila e controllala prima di stampare.",
    ),
    (
        "Ready · Your documents stay on this computer",
        "Pronto · I tuoi documenti restano su questo computer",
    ),
    (
        "Processing failed unexpectedly. Try another document.",
        "Elaborazione fallita in modo imprevisto. Prova un altro documento.",
    ),
    (
        "Could not read the printer list",
        "Impossibile leggere l’elenco delle stampanti",
    ),
    (
        "Rendering document at 300 DPI…",
        "Rendering del documento a 300 DPI…",
    ),
    (
        "Choose shipping labels…",
        "Scegli le etichette di spedizione…",
    ),
    ("Labels", "Etichette"),
    (
        "Watch folder is off · {error}",
        "Cartella monitorata disattivata · {error}",
    ),
    (
        "The watch folder is readable again",
        "La cartella monitorata è di nuovo leggibile",
    ),
    (
        "{while_closed} label(s) saved while ThermalPrint was closed were added from the watch folder and will print automatically. Press Cancel or Pause auto-print to stop them.",
        "{while_closed} etichetta/e salvata/e mentre ThermalPrint era chiuso sono state aggiunte dalla cartella monitorata e verranno stampate automaticamente. Premi Annulla o Sospendi stampa automatica per fermarle.",
    ),
    (
        "{while_closed} label(s) saved while ThermalPrint was closed were added from the watch folder.",
        "{while_closed} etichetta/e salvata/e mentre ThermalPrint era chiuso sono state aggiunte dalla cartella monitorata.",
    ),
    (
        "{count} new label(s) from the watch folder are waiting in Import & Convert",
        "{count} nuova/e etichetta/e dalla cartella monitorata in attesa in Importa e converti",
    ),
    (
        "Cannot read the watch folder, still trying · {error}",
        "Impossibile leggere la cartella monitorata, nuovo tentativo in corso · {error}",
    ),
    (
        "Select printer media",
        "Seleziona il supporto della stampante",
    ),
    (
        "Review every queued label before printing all",
        "Controlla tutte le etichette in coda prima di stamparle tutte",
    ),
    (
        "Submitting labels to CUPS in order…",
        "Invio delle etichette a CUPS in ordine…",
    ),
    (
        "Submitting labels to Windows in order…",
        "Invio delle etichette a Windows in ordine…",
    ),
    (
        "All labels submitted to CUPS in order",
        "Tutte le etichette sono state inviate a CUPS in ordine",
    ),
    (
        "All labels submitted to Windows in order",
        "Tutte le etichette sono state inviate a Windows in ordine",
    ),
    (
        "{count} label(s) failed and stayed in the queue · first, label {value}: {e}",
        "{count} etichetta/e non riuscite e rimaste in coda · la prima, etichetta {value}: {e}",
    ),
    (
        "Stopped at label {value}: {e}",
        "Interrotto all’etichetta {value}: {e}",
    ),
    ("Preparing label…", "Preparazione dell’etichetta…"),
    (
        "Printer switched to {name} for labels from the watch folder",
        "Stampante cambiata in {name} per le etichette della cartella monitorata",
    ),
    (
        "Label {value} of {count} ready for review",
        "Etichetta {value} di {count} pronta per il controllo",
    ),
    (
        "Printed automatically · {name} · {detail}",
        "Stampata automaticamente · {name} · {detail}",
    ),
    (
        "Printed automatically: {name}",
        "Stampata automaticamente: {name}",
    ),
    (
        "Adjust layout to resolve clipping",
        "Modifica il layout per evitare tagli",
    ),
    (
        "Label ready · Inspect barcode detail before printing",
        "Etichetta pronta · Controlla i codici a barre prima di stampare",
    ),
    (
        "Could not list printers: {e}",
        "Impossibile elencare le stampanti: {e}",
    ),
    (
        "No printers found. Add a label printer in your system settings; export is available.",
        "Nessuna stampante trovata. Aggiungi una stampante per etichette nelle impostazioni di sistema; l’esportazione è disponibile.",
    ),
    ("CUPS printers refreshed", "Stampanti CUPS aggiornate"),
    (
        "Windows printers refreshed",
        "Stampanti di Windows aggiornate",
    ),
    (
        "{detail} · {submitted}/{total} submitted",
        "{detail} · {submitted}/{total} inviate",
    ),
    ("Ready", "Pronto"),
    (
        "Could not save preferences: {e}",
        "Impossibile salvare le preferenze: {e}",
    ),
    ("Select a CUPS printer", "Seleziona una stampante CUPS"),
    (
        "Select a Windows printer",
        "Seleziona una stampante di Windows",
    ),
    ("Submitting to CUPS…", "Invio a CUPS…"),
    ("Submitting to Windows…", "Invio a Windows…"),
    (
        "Submitted · {submitted}. Use Job status to check the queue.",
        "Inviato · {submitted}. Usa Stato del lavoro per controllare la coda.",
    ),
    (
        "Cannot update print history: {error}",
        "Impossibile aggiornare la cronologia di stampa: {error}",
    ),
    (
        "Printed, but could not move a label to Processed · {e}",
        "Stampata, ma impossibile spostare un’etichetta in Processed · {e}",
    ),
    (
        "{count} label(s) moved to {value}",
        "{count} etichetta/e spostata/e in {value}",
    ),
    ("no printer is selected", "nessuna stampante selezionata"),
    (
        "the selected printer is not available",
        "la stampante selezionata non è disponibile",
    ),
    (
        "no printer media is selected",
        "nessun supporto selezionato",
    ),
    (
        "Automatic printing is paused, so {name} was not printed.",
        "La stampa automatica è in pausa, quindi {name} non è stato stampato.",
    ),
    (
        "{name} was not printed automatically · {reason}",
        "{name} non è stato stampato automaticamente · {reason}",
    ),
    (
        "Cannot check duplicate labels: {e}",
        "Impossibile controllare le etichette duplicate: {e}",
    ),
    (
        "{name} matches a label already submitted or awaiting review. Use Print manually for another copy.",
        "{name} corrisponde a un’etichetta già inviata o in attesa di controllo. Stampa manualmente per un’altra copia.",
    ),
    (
        "Automatic printing is limited to {per_minute} labels per minute; the rest are waiting.",
        "La stampa automatica è limitata a {per_minute} etichette al minuto; le altre attendono.",
    ),
    (
        "Printing {name} automatically…",
        "Stampa automatica di {name}…",
    ),
    (
        "The label changed during its countdown. Review it before printing.",
        "L’etichetta è cambiata durante il conto alla rovescia. Controllala prima di stampare.",
    ),
    (
        "Automatic printing paused · {reason}",
        "Stampa automatica sospesa · {reason}",
    ),
    (
        "Automatic printing is paused · {reason}",
        "La stampa automatica è in pausa · {reason}",
    ),
    (
        "Automatic printing is paused. {waiting} waiting label(s) stay in the queue.",
        "La stampa automatica è in pausa. {waiting} etichetta/e in attesa restano in coda.",
    ),
    (
        "Automatic printing is paused.",
        "La stampa automatica è in pausa.",
    ),
    ("Automatic printing resumed.", "Stampa automatica ripresa."),
    (
        "Nothing to undo: the files were already moved or replaced",
        "Niente da annullare: i file sono già stati spostati o sostituiti",
    ),
    (
        "{count} label(s) moved back to the watch folder and added to the queue",
        "{count} etichetta/e riportata/e nella cartella monitorata e aggiunta/e alla coda",
    ),
    (
        "Submitting alignment test…",
        "Invio della prova di allineamento…",
    ),
    (
        "Alignment test submitted · {value}",
        "Prova di allineamento inviata · {value}",
    ),
    ("Exporting label…", "Esportazione dell’etichetta…"),
    (
        "{count} label(s) were still in the queue when you last closed the app.",
        "{count} etichetta/e erano ancora in coda all’ultima chiusura dell’app.",
    ),
    (
        "That label is no longer available. Add the file again with Add labels…",
        "Quell’etichetta non è più disponibile. Aggiungi di nuovo il file con Aggiungi etichette…",
    ),
    (
        "Open a past label to review it. Nothing prints until you press Print.",
        "Apri un’etichetta precedente per controllarla. Non si stampa nulla finché non premi Stampa.",
    ),
    ("Driver default", "Predefinita del driver"),
    (
        "Check Windows print queue status",
        "Controlla lo stato della coda di Windows",
    ),
    ("Checking CUPS queue…", "Controllo della coda CUPS…"),
    (
        "Checking Windows print queue…",
        "Controllo della coda di Windows…",
    ),
    (
        "Windows accepted the job. Check the printed label and scan its barcode.",
        "Windows ha accettato il lavoro. Controlla l’etichetta stampata e scansiona il codice a barre.",
    ),
    (
        "Label {value} of {count}: {name}",
        "Etichetta {value} di {count}: {name}",
    ),
    ("Review", "Da controllare"),
    ("Region {value}", "Area {value}"),
    (
        "Queue all {count} detected regions",
        "Metti in coda tutte le {count} aree rilevate",
    ),
    (
        "Review each detected region before printing all",
        "Controlla ogni area rilevata prima di stamparle tutte",
    ),
    (
        "Refresh available Windows printers",
        "Aggiorna le stampanti di Windows disponibili",
    ),
    (
        "{value}: {copies} × {width_mm} × {height_mm} mm · {printer} · {dpi} dpi",
        "{value}: {copies} × {width_mm} × {height_mm} mm · {printer} · {dpi} dpi",
    ),
    (
        "Check jobs submitted to the selected Windows printer",
        "Controlla i lavori inviati alla stampante di Windows selezionata",
    ),
    (
        "Automatic print cancelled. The label stays in the queue.",
        "Stampa automatica annullata. L’etichetta resta in coda.",
    ),
    (
        "Could not create the templates folder",
        "Impossibile creare la cartella dei modelli",
    ),
    (
        "You already have {MAX_TEMPLATES} templates. Remove one first",
        "Hai già {MAX_TEMPLATES} modelli. Rimuovine uno prima",
    ),
    (
        "That file is not one of your templates",
        "Quel file non è uno dei tuoi modelli",
    ),
    (
        "Could not remove the template",
        "Impossibile rimuovere il modello",
    ),
    ("Cannot read {value}", "Impossibile leggere {value}"),
    ("Cannot create {value}", "Impossibile creare {value}"),
    (
        "Cannot move {value} to {value2}",
        "Impossibile spostare {value} in {value2}",
    ),
    (
        "Cannot move {value} back to {value2}",
        "Impossibile riportare {value} in {value2}",
    ),
    (
        "The Snap can read your home folder only. For folders on other drives, run: sudo snap connect thermalprint:removable-media",
        "Lo Snap può leggere solo la cartella home. Per cartelle su altre unità esegui: sudo snap connect thermalprint:removable-media",
    ),
    (
        "The Snap cannot read hidden folders. Choose a folder such as Downloads.",
        "Lo Snap non può leggere cartelle nascoste. Scegli una cartella come Download.",
    ),
    ("{value} is not a folder", "{value} non è una cartella"),
    (
        "Resolve clipping before ZPL output",
        "Risolvi il contenuto tagliato prima dell’uscita ZPL",
    ),
    ("Start with an empty canvas", "Parti da un’area vuota"),
    (
        "Custom shipment address layout",
        "Layout personalizzato per indirizzo di spedizione",
    ),
    ("Compact sender details", "Dati compatti del mittente"),
    ("Product name and Code 128", "Nome del prodotto e Code 128"),
    ("Item and stock code", "Articolo e codice di magazzino"),
    ("Scannable URL or text", "URL o testo scansionabile"),
    ("Asset name and code", "Nome e codice del bene"),
    ("Large location text", "Testo grande per la posizione"),
    ("Product and price", "Prodotto e prezzo"),
    ("Large centered name", "Nome grande centrato"),
    ("Handling warning", "Avviso di manipolazione"),
    (
        "Windows manages printers, drivers, and queued jobs. After submitting a job, check the physical output.",
        "Windows gestisce stampanti, driver e lavori in coda. Dopo l’invio, controlla la stampa effettiva.",
    ),
    (
        "Common UNIX Printing System: the printing service on Linux and macOS. It manages printers, drivers, and queued jobs. Accepted by CUPS means the job was submitted, not that paper has printed.",
        "Common UNIX Printing System: il servizio di stampa di Linux e macOS. Gestisce stampanti, driver e lavori in coda. Accettato da CUPS significa che il lavoro è stato inviato, non che la carta è stata stampata.",
    ),
    (
        "Dots per inch: the resolution used to render or print a label. Match your printer’s supported resolution for sharp text and barcodes.",
        "Punti per pollice: la risoluzione usata per generare o stampare un’etichetta. Usa quella supportata dalla stampante per testi e codici nitidi.",
    ),
    (
        "Portable Document Format: a document format that preserves page size and layout, useful for sharing and printing labels.",
        "Portable Document Format: un formato che conserva dimensioni e impaginazione, utile per condividere e stampare etichette.",
    ),
    (
        "Portable Network Graphics: a lossless image format that preserves sharp text and barcode edges.",
        "Portable Network Graphics: un formato immagine senza perdita che mantiene nitidi testi e bordi dei codici a barre.",
    ),
    (
        "Scalable Vector Graphics: an image format that keeps shapes and text sharp when resized.",
        "Scalable Vector Graphics: un formato immagine che mantiene nitide forme e testo quando si ridimensiona.",
    ),
    (
        "Zebra Programming Language: printer commands for compatible label printers. Raw ZPL bypasses normal driver processing and requires a compatible printer and queue.",
        "Zebra Programming Language: comandi per stampanti di etichette compatibili. Lo ZPL raw salta la normale elaborazione del driver e richiede stampante e coda compatibili.",
    ),
    (
        "Quick Response code: a square barcode that can store a web address or text and be scanned with a phone or compatible scanner.",
        "Codice Quick Response: un codice quadrato che può contenere un indirizzo web o del testo, leggibile con un telefono o un lettore compatibile.",
    ),
    (
        "European Article Number: a retail product barcode standard. EAN-13 uses 13 digits, including a check digit.",
        "European Article Number: uno standard di codici a barre per il commercio. EAN-13 usa 13 cifre, compresa quella di controllo.",
    ),
    (
        "Universal Product Code: a retail product barcode standard. UPC-A uses 12 digits, including a check digit.",
        "Universal Product Code: uno standard di codici a barre per il commercio. UPC-A usa 12 cifre, compresa quella di controllo.",
    ),
    (
        "Stock keeping unit: your own identifier for a product or inventory item.",
        "Stock keeping unit: il tuo identificativo per un prodotto o un articolo di magazzino.",
    ),
    (
        "A compressed photo format. Compression can blur barcode edges; prefer PDF or PNG when available.",
        "Un formato fotografico compresso. La compressione può sfocare i bordi dei codici; quando possibile usa PDF o PNG.",
    ),
    (
        "Tagged Image File Format: an image format often used for scanned documents.",
        "Tagged Image File Format: un formato immagine spesso usato per documenti scansionati.",
    ),
    (
        "Bitmap: a raster image format that stores an image as pixels.",
        "Bitmap: un formato raster che memorizza l’immagine come pixel.",
    ),
    (
        "An image format that supports compressed pictures. Lossy compression can soften fine barcode detail.",
        "Un formato per immagini compresse. La compressione con perdita può ammorbidire i dettagli fini dei codici a barre.",
    ),
    ("Windows print queue", "Coda di stampa di Windows"),
    ("Printers & quality", "Stampanti e qualità"),
    ("Documents & images", "Documenti e immagini"),
    ("Barcodes & inventory", "Codici a barre e magazzino"),
    ("Add Rectangle", "Aggiungi rettangolo"),
    ("Add Ellipse", "Aggiungi ellisse"),
    ("Add Line", "Aggiungi linea"),
    ("Add Horizontal divider", "Aggiungi divisore orizzontale"),
    ("Add Vertical divider", "Aggiungi divisore verticale"),
    ("Add text", "Aggiungi testo"),
    ("Add address", "Aggiungi indirizzo"),
    ("Add Code 128", "Aggiungi Code 128"),
    ("Add QR code", "Aggiungi codice QR"),
    ("Add image / logo...", "Aggiungi immagine o logo..."),
    ("Choose a label template", "Scegli un modello di etichetta"),
    ("numbers", "numeri"),
    ("row", "riga"),
    ("label", "etichetta"),
    (
        "Content is {exceeds} for the printable area. Printing is blocked. Use Fit, rotate, reduce scale, or choose larger paper.",
        "Il contenuto supera l’area stampabile: {exceeds}. La stampa è bloccata. Usa Adatta, ruota, riduci la scala o scegli una carta più grande.",
    ),
    ("Printed with ThermalPrint", "Stampato con ThermalPrint"),
    ("Round label (die cut)", "Etichetta rotonda (fustellata)"),
    (
        "Round stickers such as 2 in circle thermal labels: the label is the largest circle inside the canvas, the canvas becomes square, and everything outside the circle prints white.",
        "Adesivi rotondi come le etichette termiche circolari da 2 pollici: l’etichetta è il cerchio più grande nell’area di lavoro, l’area diventa quadrata e tutto ciò che sta fuori dal cerchio viene stampato in bianco.",
    ),
    (
        "Round label: the circle is the printed area",
        "Etichetta rotonda: il cerchio è l’area stampata",
    ),
    (
        "These objects reach outside the round label and will print white:",
        "Questi oggetti escono dall’etichetta rotonda e verranno stampati in bianco:",
    ),
    ("Diameter", "Diametro"),
    (
        "Label diameter in millimeters",
        "Diametro dell’etichetta in millimetri",
    ),
    ("Common sizes", "Dimensioni comuni"),
    ("Round 2 in", "Rotonda da 2 pollici"),
    (
        "Round product sticker with a QR code",
        "Adesivo rotondo per prodotto con codice QR",
    ),
    ("Curve text along an arc", "Curva il testo su un arco"),
    (
        "Set the letters on a circle, as on the rim of a round label",
        "Mette le lettere su un cerchio, come sul bordo di un'etichetta rotonda",
    ),
    ("Radius", "Raggio"),
    ("Radius in millimeters", "Raggio in millimetri"),
    ("From", "Da"),
    ("Start angle in degrees", "Angolo iniziale in gradi"),
    ("To", "A"),
    ("End angle in degrees", "Angolo finale in gradi"),
    (
        "Angles run clockwise from the top. The text is centered between From and To and shrinks if it does not fit.",
        "Gli angoli procedono in senso orario dall'alto. Il testo è centrato tra Da e A e si riduce se non entra.",
    ),
    ("Invalid curve radius", "Raggio della curva non valido"),
    ("Invalid curve angle", "Angolo della curva non valido"),
    (
        "The curve needs an arc of at least 1 degree",
        "La curva richiede un arco di almeno 1 grado",
    ),
    (
        "The curve radius is too small to print at this resolution",
        "Il raggio della curva è troppo piccolo per stampare a questa risoluzione",
    ),
    ("Round rim text", "Testo sul bordo"),
    (
        "Round sticker with lettering along the rim",
        "Adesivo rotondo con testo sul bordo",
    ),
    (
        "Alignment, wrapping, shrink to fit, and italic do not apply to curved text.",
        "Allineamento, ritorno a capo, riduzione e corsivo non si applicano al testo curvo.",
    ),
    (
        "Copies of this label to print",
        "Copie di questa etichetta da stampare",
    ),
    (
        "How many copies of this label to print. Labels printed automatically always print one copy.",
        "Quante copie di questa etichetta stampare. Le etichette stampate automaticamente stampano sempre una copia.",
    ),
    ("Labels & design", "Etichette e design"),
    ("Curved text", "Testo curvo"),
    (
        "Text set on a circle: a radius and start and end angles place the letters along an arc, as around the rim of a round label.",
        "Testo su un cerchio: un raggio e angoli iniziale e finale dispongono le lettere su un arco, come sul bordo di un’etichetta rotonda.",
    ),
    (
        "Batch print from a spreadsheet",
        "Stampa in serie da un foglio di calcolo",
    ),
    (
        "Batch print from a spreadsheet…",
        "Stampa in serie da un foglio di calcolo…",
    ),
    ("Choose spreadsheet…", "Scegli foglio di calcolo…"),
    ("Spreadsheets", "Fogli di calcolo"),
    ("Sheet", "Foglio"),
    (
        "Open an Excel or LibreOffice workbook, or a CSV file. The first row names the columns. Column names are not case-sensitive; ${serial} counts up from the design's serial number.",
        "Apri una cartella di lavoro di Excel o LibreOffice, o un file CSV. La prima riga dà il nome alle colonne. I nomi delle colonne non distinguono maiuscole e minuscole; ${serial} conta a partire dal numero di serie del modello.",
    ),
    (
        "The workbook has no worksheets",
        "La cartella di lavoro non ha fogli di lavoro",
    ),
    (
        "This is not an Excel or LibreOffice workbook, or it is damaged or protected with a password",
        "Non è una cartella di lavoro di Excel o LibreOffice, oppure è danneggiata o protetta da password",
    ),
    (
        "Could not read the sheet {sheet}: {error}",
        "Impossibile leggere il foglio {sheet}: {error}",
    ),
    (
        "Continue numbering after each print",
        "Continua la numerazione dopo ogni stampa",
    ),
    (
        "After printing, ${serial} moves past the last number printed, so the next print starts where this one ended. A saved design is updated by itself when it has no other changes.",
        "Dopo la stampa, ${serial} passa oltre l’ultimo numero stampato, così la stampa successiva riprende da dove è finita questa. Un modello salvato si aggiorna da solo se non ha altre modifiche.",
    ),
    (
        "Afterwards the design continues at {value}.",
        "Dopo, il modello riprende da {value}.",
    ),
    (
        "Next serial number: {value}",
        "Prossimo numero di serie: {value}",
    ),
    ("Gap between columns", "Spazio tra le colonne"),
    (
        "Gap between columns in millimeters",
        "Spazio tra le colonne in millimetri",
    ),
    ("Gap between rows", "Spazio tra le righe"),
    (
        "Gap between rows in millimeters",
        "Spazio tra le righe in millimetri",
    ),
    ("Find by product number…", "Cerca per codice prodotto…"),
    (
        "For example 30252, DK-1201, or 5160",
        "Per esempio 30252, DK-1201 o 5160",
    ),
    ("Search label stock", "Cerca etichette"),
    (
        "No stock matches. Type the size into Width and Height instead.",
        "Nessuna etichetta corrisponde. Inserisci invece le misure in Larghezza e Altezza.",
    ),
    (
        "Set the label size from the product number on the box of DYMO, Brother, Avery, and common thermal labels",
        "Imposta la misura dell’etichetta dal codice prodotto sulla confezione di etichette DYMO, Brother, Avery e termiche comuni",
    ),
    (
        "Label size set for {stock}: {size}",
        "Misura dell’etichetta impostata per {stock}: {size}",
    ),
    (
        "{stock}: {count} labels on a sheet. Use Print on a sheet to print them.",
        "{stock}: {count} etichette per foglio. Usa Stampa su foglio per stamparle.",
    ),
    ("Large address", "Indirizzo grande"),
    ("Shipping", "Spedizione"),
    ("Multi-purpose", "Multiuso"),
    ("File folder", "Cartella archivio"),
    ("Name badge", "Badge nominativo"),
    ("Square", "Quadrata"),
    ("Round", "Rotonda"),
    ("Continuous roll", "Rotolo continuo"),
    ("Barcode and product", "Codice a barre e prodotto"),
    ("Full sheet", "Foglio intero"),
    (
        "The ZPL file is larger than 16 MB",
        "Il file ZPL supera i 16 MB",
    ),
    (
        "The ZPL file has no labels",
        "Il file ZPL non contiene etichette",
    ),
    (
        "The ZPL file uses the graphic {name}, which it never stores",
        "Il file ZPL usa la grafica {name}, che non memorizza mai",
    ),
    (
        "This ZPL label uses a barcode type ThermalPrint cannot draw yet (^{name}). Print it from the carrier's PDF instead.",
        "Questa etichetta ZPL usa un tipo di codice a barre che ThermalPrint non sa ancora disegnare (^{name}). Stampala invece dal PDF del corriere.",
    ),
    (
        "This ZPL file uses stored formats (^DF and ^XF), which ThermalPrint cannot open. Save the label from the carrier as a finished label instead.",
        "Questo file ZPL usa formati memorizzati (^DF e ^XF), che ThermalPrint non può aprire. Salva invece l’etichetta del corriere come etichetta finita.",
    ),
    (
        "A barcode in the ZPL file cannot be drawn: {error}",
        "Impossibile disegnare un codice a barre del file ZPL: {error}",
    ),
    (
        "A graphic in the ZPL file has no size",
        "Una grafica del file ZPL non ha dimensioni",
    ),
    (
        "A graphic in the ZPL file is damaged",
        "Una grafica del file ZPL è danneggiata",
    ),
    (
        "A MaxiCode in the ZPL file is missing its postal code, country, or service class",
        "A un MaxiCode del file ZPL mancano il codice postale, il paese o la classe di servizio",
    ),
    (
        "MaxiCode cannot encode the character {value}",
        "MaxiCode non può codificare il carattere {value}",
    ),
    (
        "MaxiCode country and service class have three digits",
        "Il paese e la classe di servizio MaxiCode hanno tre cifre",
    ),
    (
        "MaxiCode modes 2 and 3 need a postal code, country, and service class",
        "Le modalità MaxiCode 2 e 3 richiedono codice postale, paese e classe di servizio",
    ),
    (
        "The MaxiCode message is too long for one symbol",
        "Il messaggio MaxiCode è troppo lungo per un simbolo",
    ),
    (
        "The MaxiCode postal code has a character it cannot carry",
        "Il codice postale MaxiCode contiene un carattere che non può contenere",
    ),
    ("Arrange", "Disponi"),
    ("Content", "Contenuto"),
    ("Flip", "Capovolgi"),
    ("More below", "Più in basso"),
    ("No printer", "Nessuna stampante"),
    ("Open…", "Apri…"),
    ("Position and size", "Posizione e dimensioni"),
    ("Print all options", "Opzioni di Stampa tutto"),
    ("Print this label", "Stampa questa etichetta"),
    ("Tools", "Strumenti"),
    ("Horizontally", "Orizzontalmente"),
    ("Vertically", "Verticalmente"),
    ("Hide this note", "Nascondi questa nota"),
    (
        "A message can carry up to 10 files.",
        "Un messaggio può contenere fino a 10 file.",
    ),
    ("AI assistant", "Assistente IA"),
    (
        "AI changes reverted. Ctrl+Z brings them back.",
        "Modifiche dell’IA annullate. Ctrl+Z le ripristina.",
    ),
    ("AI settings", "Impostazioni IA"),
    ("API key", "Chiave API"),
    (
        "Add a QR code for https://example.com in the bottom right corner",
        "Aggiungi un codice QR per https://example.com nell’angolo in basso a destra",
    ),
    ("Add another AI", "Aggiungi un’altra IA"),
    ("Advanced", "Avanzate"),
    (
        "An AI app on this computer",
        "Un’app di IA su questo computer",
    ),
    (
        "Attach files: pictures, PDFs, text, CSV, spreadsheets or ZPL. You can also drop files on the window.",
        "Allega file: immagini, PDF, testo, CSV, fogli di calcolo o ZPL. Puoi anche trascinarli nella finestra.",
    ),
    (
        "Center everything and make the title bold",
        "Centra tutto e metti il titolo in grassetto",
    ),
    ("Changing the label…", "Modifica dell’etichetta…"),
    ("Choose what you use", "Scegli cosa usi"),
    ("Choose your AI app", "Scegli la tua app di IA"),
    (
        "Claude Code, Codex, Antigravity CLI or GitHub Copilot, already signed in",
        "Claude Code, Codex, Antigravity CLI o GitHub Copilot, con accesso già effettuato",
    ),
    ("Close the AI assistant", "Chiudi l’assistente IA"),
    ("Command", "Comando"),
    ("Connect your own AI", "Collega la tua IA"),
    ("Connect {name}", "Collega {name}"),
    ("Connect", "Collega"),
    (
        "Connected to {name}. The AI assistant is ready.",
        "Collegato a {name}. L’assistente IA è pronto.",
    ),
    (
        "Connected, but there are no models yet. Download a model in your AI program, then press Connect again.",
        "Collegato, ma non ci sono ancora modelli. Scarica un modello nel tuo programma di IA, poi premi di nuovo Collega.",
    ),
    (
        "Connected, but your account doesn't offer the model \"{model}\". Open Advanced and choose a model from the list.",
        "Collegato, ma il tuo account non offre il modello \"{model}\". Apri Avanzate e scegli un modello dall’elenco.",
    ),
    ("Connecting…", "Connessione…"),
    ("Copy this reply", "Copia questa risposta"),
    ("Copy", "Copia"),
    ("Cut", "Taglia"),
    ("Paste", "Incolla"),
    (
        "Describe a label in your own words and your AI makes it here. Use the AI service you already pay for: Claude, OpenAI, Gemini, Grok, a local model, or an AI command line tool. Set one up and test its connection to turn on the chat.",
        "Descrivi un’etichetta con parole tue e la tua IA la crea qui. Usa il servizio di IA che già paghi: Claude, OpenAI, Gemini, Grok, un modello locale o uno strumento di IA da riga di comando. Configurane uno e prova la connessione per attivare la chat.",
    ),
    (
        "Describe a label or a change… (Enter sends, Shift+Enter adds a line)",
        "Descrivi un’etichetta o una modifica… (Invio invia, Maiusc+Invio aggiunge una riga)",
    ),
    ("Don't print", "Non stampare"),
    (
        "Done. The changes are on the label.",
        "Fatto. Le modifiche sono sull’etichetta.",
    ),
    ("Done.", "Fatto."),
    ("Files for the AI", "File per l’IA"),
    (
        "Found {tool}. The AI assistant is ready.",
        "Trovato {tool}. L’assistente IA è pronto.",
    ),
    ("From Anthropic", "Di Anthropic"),
    ("From Google", "Di Google"),
    ("From xAI", "Di xAI"),
    (
        "GPT models, including Codex models",
        "Modelli GPT, compresi i modelli Codex",
    ),
    ("Get your key", "Ottieni la tua chiave"),
    ("Local AI or another service", "IA locale o altro servizio"),
    (
        "Local AI runs on this computer for free; start Ollama or LM Studio and download a model that supports tools first. For other services, enter their address under Advanced.",
        "L’IA locale funziona gratis su questo computer; avvia prima Ollama o LM Studio e scarica un modello che supporti gli strumenti. Per altri servizi, inserisci il loro indirizzo in Avanzate.",
    ),
    ("Looking things up…", "Ricerca in corso…"),
    (
        "Make a 2 × 1 inch label with the product name and a Code 128 barcode for SKU-1042",
        "Crea un’etichetta da 2 × 1 pollici con il nome del prodotto e un codice a barre Code 128 per SKU-1042",
    ),
    (
        "Make sure it is installed and signed in",
        "Assicurati che sia installata e con accesso effettuato",
    ),
    ("Message to the AI", "Messaggio per l’IA"),
    ("Model", "Modello"),
    ("New chat", "Nuova chat"),
    (
        "Ollama, LM Studio, OpenRouter and others",
        "Ollama, LM Studio, OpenRouter e altri",
    ),
    (
        "Open a terminal, start the app once and sign in with your account. ThermalPrint then uses it with your subscription, with no API key.",
        "Apri un terminale, avvia l’app una volta e accedi con il tuo account. Poi ThermalPrint la usa con il tuo abbonamento, senza chiave API.",
    ),
    (
        "Open the {name} key page",
        "Apri la pagina delle chiavi di {name}",
    ),
    ("Paste your key first.", "Prima incolla la tua chiave."),
    ("Paste your key here", "Incolla qui la tua chiave"),
    ("Paste your key", "Incolla la tua chiave"),
    (
        "Paste your key, if the service needs one",
        "Incolla la tua chiave, se il servizio la richiede",
    ),
    (
        "Pick the AI you want to use. An AI on this computer can be free; the others use your own account. You can add more later.",
        "Scegli l’IA che vuoi usare. Un’IA su questo computer può essere gratuita; le altre usano il tuo account. Potrai aggiungerne altre in seguito.",
    ),
    ("Reading the label…", "Lettura dell’etichetta…"),
    ("Remove key", "Rimuovi chiave"),
    ("Remove this AI", "Rimuovi questa IA"),
    ("Remove this file", "Rimuovi questo file"),
    (
        "Requests go to {provider} under your own account and costs.",
        "Le richieste vanno a {provider}, con il tuo account e a tue spese.",
    ),
    (
        "Return the label to how it was before the AI's first change in this chat. Your own edits since then are undone too; Ctrl+Z brings everything back.",
        "Riporta l’etichetta com’era prima della prima modifica dell’IA in questa chat. Anche le tue modifiche successive vengono annullate; Ctrl+Z ripristina tutto.",
    ),
    (
        "Revert all AI changes",
        "Annulla tutte le modifiche dell’IA",
    ),
    ("Saved key {key}", "Chiave salvata {key}"),
    ("Send", "Invia"),
    (
        "Sent {copies} copies to the printer",
        "{copies} copie inviate alla stampante",
    ),
    ("Set up an AI service…", "Configura un servizio di IA…"),
    (
        "Sign in, create a key, and copy it.",
        "Accedi, crea una chiave e copiala.",
    ),
    (
        "Stop the AI. Changes already made stay on the label.",
        "Ferma l’IA. Le modifiche già fatte restano sull’etichetta.",
    ),
    ("Stop", "Ferma"),
    ("Stopped.", "Fermato."),
    (
        "The AI wants to print {copies} copies on {printer}.",
        "L’IA vuole stampare {copies} copie su {printer}.",
    ),
    (
        "The chat turns on once an AI service passes Test connection",
        "La chat si attiva quando un servizio di IA supera il test di connessione",
    ),
    (
        "ThermalPrint couldn't reach {address}. Make sure the AI program is running, then try again.",
        "ThermalPrint non è riuscito a raggiungere {address}. Assicurati che il programma di IA sia avviato, poi riprova.",
    ),
    (
        "ThermalPrint couldn't reach {name}. Check your internet connection and try again.",
        "ThermalPrint non è riuscito a raggiungere {name}. Controlla la connessione a Internet e riprova.",
    ),
    (
        "ThermalPrint couldn't start {name}. Install it, open it once in a terminal to sign in, then press Connect again.",
        "ThermalPrint non è riuscito ad avviare {name}. Installalo, aprilo una volta in un terminale per accedere, poi premi di nuovo Collega.",
    ),
    (
        "ThermalPrint couldn't find {name}. Install it, or give its full path in AI settings, then try again.",
        "ThermalPrint non ha trovato {name}. Installalo o indica il percorso completo nelle impostazioni IA, poi riprova.",
    ),
    (
        "You're not signed in to {name}. Press Sign in, finish signing in in the window that opens, then press Connect again.",
        "Non hai effettuato l’accesso a {name}. Premi Accedi, completa l’accesso nella finestra che si apre, poi premi di nuovo Collega.",
    ),
    (
        "ThermalPrint sends the request on standard input. {mcp_config} is a file that connects ThermalPrint's MCP server, {thermalprint} is the ThermalPrint command and {label} is the label file.",
        "ThermalPrint invia la richiesta sullo standard input. {mcp_config} è un file che collega il server MCP di ThermalPrint, {thermalprint} è il comando di ThermalPrint e {label} è il file dell’etichetta.",
    ),
    ("Thinking…", "Sto pensando…"),
    (
        "This computer has no password store ThermalPrint can use, so the key is kept only until ThermalPrint closes.",
        "Questo computer non ha un archivio password utilizzabile da ThermalPrint, quindi la chiave viene conservata solo fino alla chiusura di ThermalPrint.",
    ),
    (
        "This key isn't allowed to use {name} yet. Check the key's permissions or billing on the {name} website.",
        "Questa chiave non può ancora usare {name}. Controlla i permessi della chiave o la fatturazione sul sito di {name}.",
    ),
    (
        "This key isn't valid. Copy it again from the {name} website and paste it here.",
        "Questa chiave non è valida. Copiala di nuovo dal sito di {name} e incollala qui.",
    ),
    (
        "This model can't read one of the attached files. Remove the attachment, or choose a model that reads pictures and PDFs. ({name}: {message})",
        "Questo modello non può leggere uno dei file allegati. Rimuovi l’allegato o scegli un modello che legge immagini e PDF. ({name}: {message})",
    ),
    ("Try asking:", "Prova a chiedere:"),
    ("Updated the label", "Etichetta aggiornata"),
    (
        "Use this AI in the assistant",
        "Usa questa IA nell’assistente",
    ),
    (
        "Waiting for you to confirm printing…",
        "In attesa della tua conferma per stampare…",
    ),
    ("Which AI do you use?", "Quale IA usi?"),
    ("Writing…", "Sto scrivendo…"),
    ("Your AI services", "I tuoi servizi di IA"),
    (
        "Your requests and the label go straight from this computer to the AI you choose, under your own account, and that service bills you for what you use. Nothing goes to ThermalPrint. Keys are kept in your system's password store.",
        "Le tue richieste e l’etichetta vanno direttamente da questo computer all’IA scelta, con il tuo account, e quel servizio ti addebita ciò che usi. Nulla passa da ThermalPrint. Le chiavi sono conservate nell’archivio password del sistema.",
    ),
    (
        "Your {name} account is out of credit or busy right now. Check your plan on the {name} website, or wait a minute and try again.",
        "Il tuo account {name} ha esaurito il credito o è occupato. Controlla il tuo piano sul sito di {name}, oppure attendi un minuto e riprova.",
    ),
    ("command line", "riga di comando"),
    ("used by the assistant", "usata dall’assistente"),
    (
        "{name} answered: {message}",
        "{name} ha risposto: {message}",
    ),
    (
        "{name} doesn't offer the model \"{model}\". Choose another model under Advanced.",
        "{name} non offre il modello \"{model}\". Scegli un altro modello in Avanzate.",
    ),
    (
        "{name} is having trouble right now. Try again in a few minutes.",
        "{name} ha problemi al momento. Riprova tra qualche minuto.",
    ),
    ("✓ Connected and ready.", "✓ Collegato e pronto."),
    (
        "✓ The assistant uses this AI.",
        "✓ L’assistente usa questa IA.",
    ),
    ("Claude (Anthropic)", "Claude (Anthropic)"),
    ("OpenAI (GPT, Codex models)", "OpenAI (modelli GPT e Codex)"),
    ("Gemini (Google)", "Gemini (Google)"),
    ("Grok (xAI)", "Grok (xAI)"),
    (
        "OpenAI-compatible or local",
        "Compatibile con OpenAI o locale",
    ),
    ("AI command line tool", "Strumento di IA da riga di comando"),
    (
        "Enter the command that runs the AI tool.",
        "Inserisci il comando che avvia lo strumento di IA.",
    ),
    ("Choose a model.", "Scegli un modello."),
    ("Add your API key.", "Aggiungi la tua chiave API."),
    ("Picture", "Immagine"),
    ("PDF", "PDF"),
    ("Ask AI", "Chiedi all’IA"),
    (
        "Open the AI assistant: describe a label in your own words and your own AI makes it",
        "Apri l’assistente IA: descrivi un’etichetta con parole tue e la tua IA la crea",
    ),
    (
        "The microphone did not respond.",
        "Il microfono non ha risposto.",
    ),
    (
        "The recording is too short. Speak a little longer before pressing Done.",
        "La registrazione è troppo breve. Parla un po’ più a lungo prima di premere Fatto.",
    ),
    (
        "No sound was recorded. Check that ThermalPrint may use the microphone in System Settings → Privacy & Security → Microphone, and that the right microphone is chosen in System Settings → Sound.",
        "Non è stato registrato alcun suono. Controlla che ThermalPrint possa usare il microfono in Impostazioni di Sistema → Privacy e sicurezza → Microfono e che sia scelto il microfono giusto in Impostazioni di Sistema → Suono.",
    ),
    (
        "No sound was recorded. Check that ThermalPrint may use the microphone in Settings → Privacy & security → Microphone, and that the right microphone is chosen in Settings → System → Sound.",
        "Non è stato registrato alcun suono. Controlla che ThermalPrint possa usare il microfono in Impostazioni → Privacy e sicurezza → Microfono e che sia scelto il microfono giusto in Impostazioni → Sistema → Audio.",
    ),
    (
        "No sound was recorded. Check that the microphone is on and chosen as the input in your system's sound settings.",
        "Non è stato registrato alcun suono. Controlla che il microfono sia acceso e scelto come ingresso nelle impostazioni audio del sistema.",
    ),
    (
        "No words were recognized. Try again a little closer to the microphone.",
        "Nessuna parola riconosciuta. Riprova un po’ più vicino al microfono.",
    ),
    (
        "No microphone was found. Connect one, or choose it as the input in your system's sound settings.",
        "Nessun microfono trovato. Collegane uno o sceglilo come ingresso nelle impostazioni audio del sistema.",
    ),
    (
        "The microphone could not be opened.",
        "Impossibile aprire il microfono.",
    ),
    (
        "The sound system could not be reached. Voice typing needs PipeWire or PulseAudio, which most Linux desktops use. In the Snap, also run: sudo snap connect thermalprint:audio-record",
        "Impossibile raggiungere il sistema audio. La dettatura vocale richiede PipeWire o PulseAudio, usati dalla maggior parte dei desktop Linux. Nello Snap, esegui anche: sudo snap connect thermalprint:audio-record",
    ),
    ("■ Done {time}", "■ Fatto {time}"),
    (
        "Stop recording and write down what you said. Escape throws the recording away.",
        "Ferma la registrazione e scrivi ciò che hai detto. Esc scarta la registrazione.",
    ),
    (
        "Writing down what you said…",
        "Trascrizione di ciò che hai detto…",
    ),
    (
        "Dictate your message instead of typing it. What you say is sent to {name} to turn it into text, and you can check it before sending.",
        "Detta il messaggio invece di scriverlo. Ciò che dici viene inviato a {name} per trasformarlo in testo, e puoi controllarlo prima di inviarlo.",
    ),
    ("Speech model", "Modello vocale"),
    (
        "For voice typing: the model that turns speech into text. Leave it empty for OpenAI's default; for other services, enter one they offer to turn voice typing on.",
        "Per la dettatura vocale: il modello che trasforma la voce in testo. Lascialo vuoto per quello predefinito di OpenAI; per altri servizi, inseriscine uno che offrono per attivare la dettatura.",
    ),
    (
        "Changed the label settings",
        "Impostazioni dell’etichetta modificate",
    ),
    (
        "Started a new label: {name} ({size})",
        "Nuova etichetta: {name} ({size})",
    ),
    ("Added {names}", "Aggiunto: {names}"),
    ("Changed {names}", "Modificato: {names}"),
    ("Removed {names}", "Rimosso: {names}"),
    ("Moved {names}", "Spostato: {names}"),
    ("Aligned {names}", "Allineato: {names}"),
    ("Spaced out {names}", "Distribuito: {names}"),
    (
        "FRAGILE · HANDLE WITH CARE",
        "FRAGILE · MANEGGIARE CON CURA",
    ),
    (
        "Make the order number bold, and turn the bottom line into a FRAGILE warning in a box.",
        "Metti in grassetto il numero d’ordine e trasforma la riga in basso in un avviso FRAGILE dentro un riquadro.",
    ),
    (
        "Done. The order line is bold, and the bottom line now reads FRAGILE · HANDLE WITH CARE in 11 pt bold, inside a box across the label. The barcode and the address didn't move. Want me to print one?",
        "Fatto. La riga dell’ordine è in grassetto e quella in basso ora dice FRAGILE · MANEGGIARE CON CURA in grassetto da 11 pt, dentro un riquadro largo quanto l’etichetta. Codice a barre e indirizzo non si sono spostati. Vuoi che ne stampi una?",
    ),
    ("Print 3 copies", "Stampa 3 copie"),
    ("Sign in…", "Accedi…"),
    (
        "Opens a terminal window that signs you in to this AI app",
        "Apre una finestra di terminale per accedere a questa app di IA",
    ),
    (
        "Finish signing in in the window that opened, then press Connect.",
        "Completa l’accesso nella finestra che si è aperta, poi premi Collega.",
    ),
    ("Sign in to {name}", "Accedi a {name}"),
    (
        "You're not signed in to {name}. Press Sign in, finish signing in in the window that opens, then send your message again.",
        "Non hai effettuato l’accesso a {name}. Premi Accedi, completa l’accesso nella finestra che si apre, poi invia di nuovo il messaggio.",
    ),
    (
        "{name} can't use ThermalPrint's tools because your organization's Copilot policy turns off MCP servers. Ask your GitHub organization's admin to allow MCP servers in Copilot, or use another AI.",
        "{name} non può usare gli strumenti di ThermalPrint perché il criterio Copilot della tua organizzazione disattiva i server MCP. Chiedi all’amministratore della tua organizzazione GitHub di consentire i server MCP in Copilot, oppure usa un’altra IA.",
    ),
    (
        "GitHub said your account can't use {name}. Check that your GitHub account has a Copilot plan. If Copilot comes from your work or school, ask the organization's admin to turn on Copilot CLI.",
        "GitHub indica che il tuo account non può usare {name}. Controlla che il tuo account GitHub abbia un piano Copilot. Se Copilot ti è fornito dal lavoro o dalla scuola, chiedi all’amministratore dell’organizzazione di attivare Copilot CLI.",
    ),
    (
        "{name} doesn't accept classic GitHub tokens (ghp_…). Remove the COPILOT_GITHUB_TOKEN setting from your computer, or replace it with a fine-grained token that has the Copilot Requests permission, then press Sign in.",
        "{name} non accetta i token GitHub classici (ghp_…). Rimuovi l’impostazione COPILOT_GITHUB_TOKEN dal computer, oppure sostituiscila con un token con granularità fine che abbia l’autorizzazione Copilot Requests, poi premi Accedi.",
    ),
    (
        "{name} is installed as the Snap package \"{snap}\", which is sealed off from the rest of the computer, so it can't reach ThermalPrint. Install GitHub's own Copilot CLI instead (in a terminal: npm install -g @github/copilot), then try again.",
        "{name} è installato come pacchetto Snap \"{snap}\", isolato dal resto del computer, quindi non raggiunge ThermalPrint. Installa invece la Copilot CLI di GitHub (in un terminale: npm install -g @github/copilot), poi riprova.",
    ),
    (
        "{name} is installed as the Snap package \"{snap}\", which is sealed off from the rest of the computer, so it can't reach ThermalPrint. Install {name} another way, such as with its own installer or npm, then try again.",
        "{name} è installato come pacchetto Snap \"{snap}\", isolato dal resto del computer, quindi non raggiunge ThermalPrint. Installa {name} in un altro modo, ad esempio con il suo programma di installazione o con npm, poi riprova.",
    ),
    (
        "Your {name} plan has used up this month's requests. Wait for it to reset, raise the limit in your GitHub Copilot settings, or use another AI.",
        "Il tuo piano {name} ha esaurito le richieste di questo mese. Attendi il rinnovo, alza il limite nelle impostazioni di GitHub Copilot oppure usa un’altra IA.",
    ),
    (
        "Google no longer lets personal Google accounts use Gemini CLI, so signing in again won't help. Switch to Antigravity CLI, Google's replacement, under An AI app on this computer, or use the Gemini card in AI settings with a key from Google AI Studio.",
        "Google non consente più di usare Gemini CLI con account Google personali, quindi accedere di nuovo non serve. Passa ad Antigravity CLI, il sostituto di Google, in Un’app di IA su questo computer, oppure usa la scheda Gemini nelle impostazioni IA con una chiave di Google AI Studio.",
    ),
    ("Hide labels", "Nascondi nomi"),
    ("Hide the button labels", "Nascondi i nomi dei pulsanti"),
    ("Show the button labels", "Mostra i nomi dei pulsanti"),
    ("The app's own default", "Predefinito dell’app"),
    ("{model} (recommended)", "{model} (consigliato)"),
    (
        "Leave it on the app's default, or pick a model your plan includes.",
        "Lascia il predefinito dell’app o scegli un modello incluso nel tuo piano.",
    ),
    (
        "The recommended model is chosen for you. After Connect, the list shows every model your account offers.",
        "Il modello consigliato è già scelto. Dopo Collega, l’elenco mostra tutti i modelli offerti dal tuo account.",
    ),
    (
        "The list shows every model your account offers. Changing it needs Connect again.",
        "L’elenco mostra tutti i modelli del tuo account. Se lo cambi, premi di nuovo Collega.",
    ),
    (
        "The download was cancelled.",
        "Il download è stato annullato.",
    ),
    (
        "The downloaded speech model is damaged. Please try again.",
        "Il modello vocale scaricato è danneggiato. Riprova.",
    ),
    (
        "The speech model isn't downloaded yet.",
        "Il modello vocale non è ancora stato scaricato.",
    ),
    (
        "Could not reach the download server: {error}",
        "Impossibile raggiungere il server di download: {error}",
    ),
    (
        "The download server answered with error {status}.",
        "Il server di download ha risposto con l’errore {status}.",
    ),
    (
        "Downloading the speech model. Recording starts when it's ready.",
        "Download del modello vocale in corso. La registrazione inizia quando è pronto.",
    ),
    (
        "Dictate your message instead of typing it. Speech is recognized on this computer, so it works with every AI and what you say never leaves this computer. You can check the text before sending.",
        "Detta il messaggio invece di scriverlo. La voce viene riconosciuta su questo computer, quindi funziona con ogni IA e ciò che dici non lo lascia mai. Puoi controllare il testo prima di inviarlo.",
    ),
    ("Turn on voice typing", "Attiva la dettatura vocale"),
    ("Not now", "Non ora"),
    ("Voice typing", "Dettatura vocale"),
    (
        "On this computer (free, private)",
        "Su questo computer (gratis, privato)",
    ),
    ("With a connected AI", "Con un’IA collegata"),
    (
        "Connect OpenAI, Gemini or Grok, or an OpenAI-compatible service with a speech model, to use its speech service instead.",
        "Collega OpenAI, Gemini o Grok, o un servizio compatibile con OpenAI con un modello vocale, per usare il suo servizio vocale.",
    ),
    (
        "What you say is sent to that service to turn it into text, under your account.",
        "Ciò che dici viene inviato a quel servizio per trasformarlo in testo, con il tuo account.",
    ),
    ("Delete the model", "Elimina il modello"),
    (
        "Frees the space. It is downloaded again the next time you dictate.",
        "Libera lo spazio. Verrà scaricato di nuovo la prossima volta che detti.",
    ),
    (
        "Speech is recognized right on this computer: it's free, works with every AI and what you say never leaves this computer. It needs a one-time download of a speech model ({size} MB).",
        "La voce viene riconosciuta direttamente su questo computer: è gratis, funziona con ogni IA e ciò che dici non lo lascia mai. Serve scaricare una sola volta un modello vocale ({size} MB).",
    ),
    ("Download ({size} MB)", "Scarica ({size} MB)"),
    ("Use {name} instead", "Usa invece {name}"),
    ("With {name}", "Con {name}"),
    (
        "✓ The speech model is on this computer ({size} MB). It works with every AI, and nothing you say leaves this computer.",
        "✓ Il modello vocale è su questo computer ({size} MB). Funziona con ogni IA e nulla di ciò che dici lo lascia.",
    ),
    ("Other model…", "Altro modello…"),
    ("Model name", "Nome del modello"),
    (
        "The first time you press the microphone button, ThermalPrint offers to download its speech model ({size} MB, once). After that, it works with every AI, offline, and nothing you say leaves this computer.",
        "La prima volta che premi il pulsante del microfono, ThermalPrint propone di scaricare il suo modello vocale ({size} MB, una sola volta). Poi funziona con ogni IA, offline, e nulla di ciò che dici lascia questo computer.",
    ),
    (
        "\"With a connected AI\" needs OpenAI, Gemini or Grok: Claude and AI apps on this computer can't turn speech into text.",
        "«Con un’IA collegata» richiede OpenAI, Gemini o Grok: Claude e le app di IA di questo computer non trasformano la voce in testo.",
    ),
    ("Add one…", "Aggiungine uno…"),
    (
        "Close window · ThermalPrint keeps running in the tray",
        "Chiudi finestra · ThermalPrint resta attivo nell’area di notifica",
    ),
    (
        "Keep ThermalPrint running?",
        "Lasciare attivo ThermalPrint?",
    ),
    ("Keep running in the tray", "Resta nell’area di notifica"),
    ("Quit ThermalPrint", "Esci da ThermalPrint"),
    (
        "Background printing is on, so closing the window keeps ThermalPrint running in the tray to print labels that arrive in the watch folder.",
        "La stampa in background è attiva, quindi chiudendo la finestra ThermalPrint resta attivo nell’area di notifica per stampare le etichette che arrivano nella cartella monitorata.",
    ),
    (
        "To quit later, choose Quit in the tray menu or in the main menu. You can turn background printing off in Import & Convert, on the Automation tab.",
        "Per uscire in seguito, scegli Esci nel menu dell’area di notifica o nel menu principale. Puoi disattivare la stampa in background in Importa e converti, nella scheda Automazione.",
    ),
    (
        "Your {name} sign-in has run out. Open AI settings and press Connect next to {name}.",
        "L'accesso a {name} è scaduto. Apri le impostazioni IA e premi Connetti accanto a {name}.",
    ),
    ("Added a picture", "Immagine aggiunta"),
    ("Connecting your services…", "Connessione ai tuoi servizi…"),
    ("Adding the picture…", "Aggiunta dell'immagine…"),
    ("Your AI", "La tua IA"),
    ("Connected services", "Servizi collegati"),
    ("Using {service}…", "Uso di {service}…"),
    (
        "Let the AI use your other apps while it works on labels, with every AI you set up. It uses a service only when you ask for it.",
        "Lascia che l'IA usi le tue altre app mentre lavora alle etichette, con ogni IA che configuri. Usa un servizio solo quando glielo chiedi.",
    ),
    ("Signing in…", "Accesso in corso…"),
    ("✓ Connected", "✓ Collegato"),
    ("Connected, turned off", "Collegato, disattivato"),
    ("Not connected", "Non collegato"),
    ("Remove this service", "Rimuovi questo servizio"),
    ("Sign out", "Esci"),
    (
        "Forget the sign-in on this computer",
        "Dimentica l'accesso su questo computer",
    ),
    ("Use with AI", "Usa con l'IA"),
    ("Sign in in your browser", "Accedi nel browser"),
    (
        "Finish signing in in your browser, then come back here.",
        "Completa l'accesso nel browser, poi torna qui.",
    ),
    ("Open the page again", "Apri di nuovo la pagina"),
    ("Add a service", "Aggiungi un servizio"),
    (
        "Services are reached straight from this computer, under your own account, and only while they're connected. Sign-ins are kept in your system's password store.",
        "I servizi vengono raggiunti direttamente da questo computer, con il tuo account, e solo finché sono collegati. Gli accessi sono conservati nell'archivio password del sistema.",
    ),
    (
        "Any service that offers an MCP server on the web. Its website gives the address, which often ends in /mcp.",
        "Qualsiasi servizio che offre un server MCP sul web. Il suo sito indica l'indirizzo, che spesso termina con /mcp.",
    ),
    ("Such as My Shop", "Ad esempio Il mio negozio"),
    ("Key (optional)", "Chiave (facoltativa)"),
    (
        "Only if the service gave you one",
        "Solo se il servizio te ne ha data una",
    ),
    ("Add and connect", "Aggiungi e collega"),
    (
        "Enter the server's address, starting with https://",
        "Inserisci l'indirizzo del server, che inizia con https://",
    ),
    (
        "✓ {name} is connected. Ask the AI to use it, such as \"put my {name} logo on this label\".",
        "✓ {name} è collegato. Chiedi all'IA di usarlo, ad esempio: \"metti il mio logo di {name} su questa etichetta\".",
    ),
    (
        "✓ {name} is connected with your key.",
        "✓ {name} è collegato con la tua chiave.",
    ),
    (
        "Find your Canva designs and put them on labels, or let the AI make new designs in your Canva account.",
        "Trova i tuoi design di Canva e mettili sulle etichette, oppure lascia che l'IA crei nuovi design nel tuo account Canva.",
    ),
    (
        "Compare shipping rates, buy USPS, UPS, FedEx and other carrier labels, track packages, and print the labels on your thermal printer at 4 x 6 in. The AI asks before it buys a label.",
        "Confronta le tariffe di spedizione, acquista etichette USPS, UPS, FedEx e di altri corrieri, traccia i pacchi e stampa le etichette sulla tua stampante termica in formato 4 x 6 in. L'IA chiede prima di acquistare un'etichetta.",
    ),
    (
        "Read your store's orders and products to make packing slips, shipping, product, price and barcode labels. The AI only reads your store; it never changes it.",
        "Legge gli ordini e i prodotti del tuo negozio per creare documenti di trasporto ed etichette di spedizione, prodotto, prezzo e codice a barre. L'IA legge soltanto il tuo negozio; non lo modifica mai.",
    ),
    (
        "Read the items, prices, SKUs and stock in your Square catalog to make price tags, shelf labels and barcode stickers. The AI only reads your account; it never changes it.",
        "Legge articoli, prezzi, SKU e scorte del tuo catalogo Square per creare cartellini prezzo, etichette da scaffale e adesivi con codice a barre. L'IA legge soltanto il tuo account; non lo modifica mai.",
    ),
    (
        "Fill batch labels from the rows of your Airtable bases, such as addresses, inventory, asset tags or name badges.",
        "Compila etichette in serie con le righe delle tue basi Airtable, come indirizzi, inventario, etichette cespiti o badge.",
    ),
    ("Free account works", "Basta un account gratuito"),
    (
        "Free account works; you pay only for the labels you buy",
        "Basta un account gratuito; paghi solo le etichette che acquisti",
    ),
    (
        "Connecting is free; you need a Shopify store (its free trial works)",
        "Collegarsi è gratis; serve un negozio Shopify (va bene la prova gratuita)",
    ),
    (
        "ThermalPrint is free. If a service needs a paid plan, you pay the service, never ThermalPrint.",
        "ThermalPrint è gratuito. Se un servizio richiede un piano a pagamento, paghi il servizio, mai ThermalPrint.",
    ),
    (
        "Enter your store and its app's keys",
        "Inserisci il negozio e le chiavi della sua app",
    ),
    (
        "Shopify asks for a small app of your own, made once in your store. It's free and takes about five minutes:",
        "Shopify chiede una piccola app tua, creata una volta nel tuo negozio. È gratis e richiede circa cinque minuti:",
    ),
    (
        "1. Open the Shopify Dev Dashboard (dev.shopify.com) with your store's account and create an app named ThermalPrint.",
        "1. Apri la Dev Dashboard di Shopify (dev.shopify.com) con l'account del tuo negozio e crea un'app chiamata ThermalPrint.",
    ),
    (
        "2. Create a version of the app with the scopes read_orders and read_products, and release it.",
        "2. Crea una versione dell'app con le autorizzazioni read_orders e read_products e pubblicala.",
    ),
    (
        "3. On the app's overview page, press Install app and choose your store.",
        "3. Nella pagina di panoramica dell'app, premi Install app e scegli il tuo negozio.",
    ),
    (
        "4. Copy the Client ID and Client secret from the app's Settings and paste them here.",
        "4. Copia Client ID e Client secret dalle impostazioni (Settings) dell'app e incollali qui.",
    ),
    ("Open the Dev Dashboard", "Apri la Dev Dashboard"),
    ("Step-by-step guide", "Guida passo passo"),
    ("Store", "Negozio"),
    ("Client ID", "Client ID"),
    ("Client secret", "Client secret"),
    (
        "Or an Admin API access token (shpat_…)",
        "Oppure un token di accesso Admin API (shpat_…)",
    ),
    (
        "The AI wants to print {copies} copies of a label from a connected service on {printer}.",
        "L'IA vuole stampare {copies} copie di un'etichetta di un servizio collegato su {printer}.",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn mac_shortcut_hints_name_the_command_key() {
        assert_eq!(mac_shortcuts("Save design (Ctrl+S)"), "Save design (Cmd+S)");
        assert_eq!(mac_shortcuts("Rückgängig (Strg+Z)"), "Rückgängig (Cmd+Z)");
        assert!(std::ptr::eq(
            mac_shortcuts("Save design (Ctrl+S)"),
            mac_shortcuts("Save design (Ctrl+S)")
        ));
    }

    const TABLES: [(&str, &[(&str, &str)]); 5] = [
        ("Spanish", ES),
        ("German", DE),
        ("French", FR),
        ("Portuguese", PT),
        ("Italian", IT),
    ];

    fn tokens(text: &str) -> Vec<&str> {
        let mut found = Vec::new();
        let mut rest = text;
        while let Some(start) = rest.find("${") {
            let Some(end) = rest[start..].find('}') else {
                break;
            };
            found.push(&rest[start..start + end + 1]);
            rest = &rest[start + end + 1..];
        }
        found
    }

    /// The `{name}` placeholders of a message, in any order.
    fn holes(text: &str) -> Vec<&str> {
        let mut found: Vec<&str> = text
            .match_indices('{')
            .filter_map(|(start, _)| {
                let end = start + text[start..].find('}')?;
                let name = &text[start + 1..end];
                let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
                (!name.is_empty() && name.chars().all(word)).then_some(name)
            })
            .collect();
        found.sort_unstable();
        found
    }

    #[test]
    fn system_locales_pick_the_matching_language() {
        assert_eq!(detect("es_MX.UTF-8"), Resolved::Spanish);
        assert_eq!(detect("de_DE"), Resolved::German);
        assert_eq!(detect("FR_ca"), Resolved::French);
        assert_eq!(detect("fr:en"), Resolved::French);
        assert_eq!(detect("pt_BR.UTF-8"), Resolved::Portuguese);
        assert_eq!(detect("pt_PT"), Resolved::Portuguese);
        assert_eq!(detect("it_IT.UTF-8"), Resolved::Italian);
        assert_eq!(detect("it:en"), Resolved::Italian);
        for other in ["en_US.UTF-8", "nl_NL", "zh_CN", "C", ""] {
            assert_eq!(detect(other), Resolved::English, "{other}");
        }
    }

    #[test]
    fn translations_apply_and_missing_ones_fall_back_to_english() {
        assert_eq!(
            translate(Resolved::Spanish, "Print Center"),
            "Centro de impresión"
        );
        assert_eq!(translate(Resolved::German, "Quit"), "Beenden");
        assert_eq!(translate(Resolved::French, "Close"), "Fermer");
        assert_eq!(translate(Resolved::Portuguese, "Close"), "Fechar");
        assert_eq!(translate(Resolved::Italian, "Close"), "Chiudi");
        assert_eq!(translate(Resolved::English, "Quit"), "Quit");
        assert_eq!(
            translate(Resolved::French, "No such label"),
            "No such label"
        );
    }

    #[test]
    fn every_language_covers_the_same_strings_in_the_same_order() {
        fn keys<'a>(table: &[(&'a str, &'a str)]) -> Vec<&'a str> {
            table.iter().map(|(k, _)| *k).collect()
        }
        for (name, table) in TABLES {
            assert_eq!(keys(table), keys(ES), "{name}");
            let unique: std::collections::HashSet<_> = keys(table).into_iter().collect();
            assert_eq!(unique.len(), table.len(), "{name} has a duplicate key");
        }
    }

    #[test]
    fn translations_keep_placeholders_and_trailing_punctuation() {
        for (name, table) in TABLES {
            for (english, translated) in table {
                assert!(!translated.trim().is_empty(), "{name}: empty for {english}");
                assert_eq!(
                    tokens(english),
                    tokens(translated),
                    "{name}: placeholders in {english}"
                );
                assert_eq!(
                    holes(english),
                    holes(translated),
                    "{name}: {{values}} in {english}"
                );
                assert_eq!(
                    english.ends_with('…'),
                    translated.ends_with('…'),
                    "{name}: ellipsis in {english}"
                );
                let trailing = |text: &str| text.len() - text.trim_end().len();
                assert_eq!(
                    trailing(english),
                    trailing(translated),
                    "{name}: spacing in {english}"
                );
            }
        }
    }

    /// Every source file except this one, which holds the tables themselves.
    fn sources() -> Vec<(std::path::PathBuf, String)> {
        fn walk(dir: &std::path::Path, out: &mut Vec<(std::path::PathBuf, String)>) {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, out);
                } else if path.extension().is_some_and(|e| e == "rs")
                    && path.file_name().is_some_and(|n| n != "i18n.rs")
                {
                    let code = std::fs::read_to_string(&path).unwrap();
                    out.push((path, code));
                }
            }
        }
        let mut out = Vec::new();
        walk(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut out,
        );
        out
    }

    /// The text of a string literal as the compiler reads it, from just after its quote.
    fn unescape(literal: &str) -> String {
        let mut text = String::new();
        let mut chars = literal.chars();
        while let Some(c) = chars.next() {
            match c {
                '"' => break,
                '\\' => match chars.next() {
                    Some('n') => text.push('\n'),
                    Some('"') => text.push('"'),
                    Some('\\') => text.push('\\'),
                    Some('\n') => {
                        // A line continuation skips the next line's indentation.
                        let rest = chars.as_str();
                        chars = rest.trim_start().chars();
                    }
                    _ => {}
                },
                c => text.push(c),
            }
        }
        text
    }

    #[test]
    fn every_translated_string_exists_in_the_interface_code() {
        let literals: std::collections::HashSet<String> = sources()
            .iter()
            .flat_map(|(_, code)| {
                code.match_indices('"')
                    .map(|(i, _)| unescape(&code[i + 1..]))
            })
            .collect();
        let missing: Vec<_> = ES
            .iter()
            .map(|(english, _)| *english)
            .filter(|english| !literals.contains(*english))
            .collect();
        assert!(
            missing.is_empty(),
            "translated but not used in the code: {missing:?}"
        );
    }

    /// Text that reaches `tr` through a variable, so the scan above cannot demand it.
    #[test]
    fn printing_terms_and_templates_are_translated_in_every_language() {
        let mut wanted: Vec<&str> = crate::help::TERMS.iter().map(|(_, text)| *text).collect();
        for template in crate::design::TEMPLATES {
            wanted.extend([template.name, template.description]);
        }
        for (language, table) in TABLES {
            for english in &wanted {
                assert!(
                    table.iter().any(|(key, _)| key == english),
                    "{language}: {english:?}"
                );
            }
        }
    }

    #[test]
    fn filled_messages_keep_values_exactly_as_given() {
        let name = "{count}.pdf";
        assert_eq!(
            insert(
                "{name}: {count} ${serial}",
                &[("name", &name), ("count", &2)]
            ),
            "{count}.pdf: 2 ${serial}"
        );
        assert_eq!(insert("${{name}}", &[("name", &"SKU")]), "${SKU}");
    }

    /// Every string the interface passes straight to `tr("…")` must be translated, so a new
    /// feature cannot ship with English-only labels in the other languages.
    #[test]
    fn every_interface_string_has_a_translation_in_every_language() {
        let mut missing = Vec::new();
        let files = sources();
        let calls = files
            .iter()
            .flat_map(|(path, code)| [(path, code, "tr("), (path, code, "trf!(")]);
        for (file, code, call) in calls {
            let bytes = code.as_bytes();
            let mut at = 0;
            while let Some(found) = code[at..].find(call) {
                let start = at + found;
                at = start + call.len();
                let before = code[..start].chars().next_back();
                if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                    continue;
                }
                let mut i = at;
                while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                if bytes.get(i) != Some(&b'"') {
                    continue;
                }
                let text = unescape(&code[i + 1..]);
                for (name, table) in TABLES {
                    if !table.iter().any(|(k, _)| *k == text) {
                        missing.push(format!("{name}: {text:?} ({})", file.display()));
                    }
                }
            }
        }
        assert!(
            missing.is_empty(),
            "add these strings to the ES, DE, FR, PT and IT tables in src/i18n.rs:\n{}",
            missing.join("\n")
        );
    }
}
