//! Linux: GTK 3 and WebKitGTK, loaded when the window opens. Linking to them would stop
//! ThermalPrint from starting on computers without them.
use super::*;
use libloading::Library;
use std::{
    ffi::{CStr, CString, c_char, c_int, c_uint, c_void},
    io::{Read, Write},
    os::{
        fd::{AsFd, OwnedFd},
        unix::{
            ffi::{OsStrExt, OsStringExt},
            fs::{DirBuilderExt, PermissionsExt},
        },
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    ptr::{null, null_mut},
};

const LIBRARY: &str = "libwebkit2gtk-4.1.so.0";

pub fn available() -> bool {
    // Loading it only to see whether it is there would cost a lot of memory.
    static FOUND: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FOUND.get_or_init(|| {
        let multiarch = format!("/usr/lib/{}-linux-gnu", std::env::consts::ARCH);
        [multiarch.as_str(), "/usr/lib64", "/usr/lib"]
            .iter()
            .any(|dir| Path::new(dir).join(LIBRARY).exists())
    })
}

pub fn take(site: &str) -> Result<Option<Chosen>> {
    let mut child = Command::new(std::env::current_exe()?)
        .args([OPTION, site])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut answer = Vec::new();
    let read = child
        .stdout
        .take()
        .context("no pipe")?
        .read_to_end(&mut answer);
    let status = child.wait()?;
    read?;
    if !status.success() {
        anyhow::bail!("the window ended with {status}");
    }
    if answer.is_empty() {
        return Ok(None);
    }
    // A path is absolute, so it cannot be mistaken for a picture.
    if answer[0] == b'/' {
        return Ok(Some(Chosen::File(
            std::ffi::OsString::from_vec(answer).into(),
        )));
    }
    let (page, picture) = split(&answer);
    Ok(Some(Chosen::Picture(
        image::load_from_memory(picture)?,
        page,
    )))
}

/// The page's words, one line of JSON when there are any, and the picture after them. A
/// picture never starts with a brace.
fn split(answer: &[u8]) -> (Option<Page>, &[u8]) {
    let Some(end) = answer
        .starts_with(b"{")
        .then(|| answer.iter().position(|byte| *byte == b'\n'))
        .flatten()
    else {
        return (None, answer);
    };
    let page = serde_json::from_slice(&answer[..end])
        .inspect_err(|error| tracing::warn!("Cannot read the page's words: {error}"))
        .ok();
    (page, &answer[end + 1..])
}

/// Where a downloaded label goes: a new file, never outside the folder.
fn download_path(folder: &Path, suggested: &str) -> PathBuf {
    let stem = Path::new(suggested)
        .file_stem()
        .map_or("Amazon return label".into(), |stem| stem.to_string_lossy());
    let mut path = folder.join(format!("{stem}.pdf"));
    let mut count = 1;
    while path.exists() {
        count += 1;
        path = folder.join(format!("{stem} ({count}).pdf"));
    }
    path
}

/// Where the window keeps its sign-in, readable only by this person.
fn profile() -> Result<PathBuf> {
    let dir = directories::ProjectDirs::from("org", "ThermalPrint", "ThermalPrint")
        .context("no data folder")?
        .data_local_dir()
        .join("amazon");
    private_folder(&dir)?;
    Ok(dir)
}

fn private_folder(dir: &Path) -> Result<()> {
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    Ok(())
}

type Object = *mut c_void;
type Ready = unsafe extern "C" fn(Object, Object, *mut c_void);

/// The functions used, looked up by name. Their types follow the GTK 3, WebKitGTK 4.1 and
/// cairo headers.
macro_rules! functions {
    ($($name:ident: fn($($argument:ty),* $(,)?) $(-> $result:ty)?;)*) => {
        struct Functions { $($name: unsafe extern "C" fn($($argument),*) $(-> $result)?,)* }
        impl Functions {
            fn load(library: &Library) -> Result<Self> {
                // SAFETY: each type matches the C declaration of the function of that name,
                // and `run` never unloads the library.
                Ok(unsafe { Self { $($name: *library.get(stringify!($name).as_bytes())?,)* } })
            }
        }
    };
}
functions! {
    g_set_prgname: fn(*const c_char);
    g_filename_to_uri: fn(*const c_char, *const c_char, *mut c_void) -> *mut c_char;
    g_free: fn(*mut c_char);
    g_signal_connect_data: fn(Object, *const c_char, *const c_void, *mut c_void, *const c_void, c_int) -> u64;
    gtk_init_check: fn(*mut c_int, *mut c_void) -> c_int;
    gtk_main: fn();
    gtk_main_quit: fn();
    gtk_window_new: fn(c_int) -> Object;
    gtk_window_set_title: fn(Object, *const c_char);
    gtk_window_set_default_size: fn(Object, c_int, c_int);
    gtk_container_add: fn(Object, Object);
    gtk_container_set_border_width: fn(Object, c_uint);
    gtk_box_new: fn(c_int, c_int) -> Object;
    gtk_box_pack_start: fn(Object, Object, c_int, c_int, c_uint);
    gtk_button_new_with_label: fn(*const c_char) -> Object;
    gtk_label_new: fn(*const c_char) -> Object;
    gtk_label_set_text: fn(Object, *const c_char);
    gtk_label_set_ellipsize: fn(Object, c_int);
    gtk_label_set_xalign: fn(Object, f32);
    gtk_widget_get_style_context: fn(Object) -> Object;
    gtk_style_context_add_class: fn(Object, *const c_char);
    gtk_widget_set_sensitive: fn(Object, c_int);
    gtk_widget_show_all: fn(Object);
    webkit_web_context_new_with_website_data_manager: fn(Object) -> Object;
    webkit_web_context_get_cookie_manager: fn(Object) -> Object;
    webkit_cookie_manager_set_persistent_storage: fn(Object, *const c_char, c_int);
    webkit_website_data_manager_clear: fn(Object, c_uint, i64, Object, Option<Ready>, *mut c_void);
    webkit_web_view_new_with_context: fn(Object) -> Object;
    webkit_web_view_load_uri: fn(Object, *const c_char);
    webkit_web_view_load_request: fn(Object, Object);
    webkit_web_view_get_uri: fn(Object) -> *const c_char;
    webkit_web_view_go_back: fn(Object);
    webkit_response_policy_decision_get_response: fn(Object) -> Object;
    webkit_uri_response_get_mime_type: fn(Object) -> *const c_char;
    webkit_policy_decision_download: fn(Object);
    webkit_download_set_destination: fn(Object, *const c_char);
    webkit_navigation_action_get_request: fn(Object) -> Object;
    jsc_value_to_string: fn(Object) -> *mut c_char;
    g_object_unref: fn(Object);
    webkit_web_view_get_snapshot: fn(Object, c_int, c_uint, Object, Option<Ready>, *mut c_void);
    webkit_web_view_get_snapshot_finish: fn(Object, Object, *mut Object) -> Object;
    cairo_surface_write_to_png_stream: fn(Object, unsafe extern "C" fn(*mut c_void, *const u8, c_uint) -> c_int, *mut c_void) -> c_int;
    cairo_surface_destroy: fn(Object);
}
/// Runs a script that takes a while; WebKitGTK 2.40 and later.
type Evaluate = unsafe extern "C" fn(
    Object,
    *const c_char,
    isize,
    Object,
    *const c_char,
    *const c_char,
    Object,
    Option<Ready>,
    *mut c_void,
);
type Evaluated = unsafe extern "C" fn(Object, Object, *mut Object) -> Object;

unsafe extern "C" {
    fn dup2(from: c_int, to: c_int) -> c_int;
}

/// What the window's buttons act on. It lives until the process ends.
struct Window {
    functions: Functions,
    data: Object,
    view: Object,
    address: Object,
    choose: Object,
    orders: CString,
    evaluate: Option<(Evaluate, Evaluated)>,
    /// The page's words, once "Use this return" was pressed.
    words: Vec<u8>,
    /// The picture that follows them.
    picture: Vec<u8>,
    /// The label that was downloaded.
    file: Option<PathBuf>,
    failed: bool,
}

pub fn run(site: &str) -> Result<()> {
    // The picture goes to standard output. GTK, WebKit and its processes get standard error
    // instead, so nothing else can end up in the picture or keep the pipe open.
    let pipe: OwnedFd = std::io::stdout().as_fd().try_clone_to_owned()?;
    // SAFETY: both are the open standard streams of this process.
    unsafe { dup2(2, 1) };
    let profile = profile()?;
    let folder = |name: &str| -> Result<CString> {
        Ok(CString::new(profile.join(name).as_os_str().as_bytes())?)
    };
    let text = |text: &str| CString::new(text).unwrap_or_default();
    // SAFETY: the library stays loaded, as `library` is never dropped, and everything below runs
    // on this one thread, GTK's main thread. GTK copies the strings.
    unsafe {
        // WebKit's threads still run when the window is closed: unloading it would crash them.
        let library = std::mem::ManuallyDrop::new(Library::new(LIBRARY)?);
        let f = Functions::load(&library)?;
        // This one takes a list of any length, which the macro does not describe.
        let new_data: unsafe extern "C" fn(*const c_char, ...) -> Object =
            *library.get(b"webkit_website_data_manager_new")?;
        let evaluate = library
            .get(b"webkit_web_view_call_async_javascript_function")
            .and_then(|start| {
                let finish =
                    library.get(b"webkit_web_view_call_async_javascript_function_finish")?;
                Ok((*start, *finish))
            })
            .ok();
        (f.g_set_prgname)(c"org.thermalprint.ThermalPrint".as_ptr());
        if (f.gtk_init_check)(null_mut(), null_mut()) == 0 {
            anyhow::bail!("no display");
        }
        let (kept, cache) = (folder("data")?, folder("cache")?);
        let data = new_data(
            c"base-data-directory".as_ptr(),
            kept.as_ptr(),
            c"base-cache-directory".as_ptr(),
            cache.as_ptr(),
            null::<c_char>(),
        );
        let context = (f.webkit_web_context_new_with_website_data_manager)(data);
        const SQLITE: c_int = 1;
        (f.webkit_cookie_manager_set_persistent_storage)(
            (f.webkit_web_context_get_cookie_manager)(context),
            folder("cookies.sqlite")?.as_ptr(),
            SQLITE,
        );
        let view = (f.webkit_web_view_new_with_context)(context);

        let button = |label: &str| (f.gtk_button_new_with_label)(text(label).as_ptr());
        let back = button(crate::i18n::tr("Back"));
        let forget = button(crate::i18n::tr("Sign out and forget"));
        let choose = button(crate::i18n::tr("Use this return"));
        (f.gtk_style_context_add_class)(
            (f.gtk_widget_get_style_context)(choose),
            c"suggested-action".as_ptr(),
        );
        let address = (f.gtk_label_new)(null());
        const ELLIPSIZE_END: c_int = 3;
        (f.gtk_label_set_ellipsize)(address, ELLIPSIZE_END);
        (f.gtk_label_set_xalign)(address, 0.);
        const VERTICAL: c_int = 1;
        let bar = (f.gtk_box_new)(0, 8);
        (f.gtk_container_set_border_width)(bar, 8);
        for (part, grows) in [(back, 0), (address, 1), (forget, 0), (choose, 0)] {
            (f.gtk_box_pack_start)(bar, part, grows, grows, 0);
        }
        let all = (f.gtk_box_new)(VERTICAL, 0);
        (f.gtk_box_pack_start)(all, bar, 0, 0, 0);
        (f.gtk_box_pack_start)(all, view, 1, 1, 0);
        let window = (f.gtk_window_new)(0);
        (f.gtk_window_set_title)(window, c"Amazon · ThermalPrint".as_ptr());
        (f.gtk_window_set_default_size)(window, 1100, 850);
        (f.gtk_container_add)(window, all);

        let orders = text(&crate::return_label::orders_page(site));
        let state = Box::into_raw(Box::new(Window {
            functions: f,
            data,
            view,
            address,
            choose,
            orders,
            evaluate,
            words: Vec::new(),
            picture: Vec::new(),
            file: None,
            failed: false,
        }));
        let f = &(*state).functions;
        for (object, signal, handler) in [
            (window, c"destroy", on_close as *const c_void),
            (view, c"notify::uri", on_address as *const c_void),
            (view, c"create", on_new_window as *const c_void),
            (view, c"decide-policy", on_decide as *const c_void),
            (context, c"download-started", on_download as *const c_void),
            (back, c"clicked", on_back as *const c_void),
            (forget, c"clicked", on_forget as *const c_void),
            (choose, c"clicked", on_choose as *const c_void),
        ] {
            (f.g_signal_connect_data)(object, signal.as_ptr(), handler, state.cast(), null(), 0);
        }
        (f.webkit_web_view_load_uri)(view, (*state).orders.as_ptr());
        (f.gtk_widget_show_all)(window);
        (f.gtk_main)();
        if (*state).failed {
            anyhow::bail!("no picture could be taken");
        }
        let mut pipe = std::fs::File::from(pipe);
        match &(*state).file {
            Some(file) => pipe.write_all(file.as_os_str().as_bytes())?,
            None => {
                // Closed without choosing: nothing at all.
                if !(*state).picture.is_empty() {
                    pipe.write_all(&(*state).words)?;
                }
                pipe.write_all(&(*state).picture)?;
            }
        }
    }
    Ok(())
}

// SAFETY, for all handlers: GTK calls them on its main thread with the `Window` given to
// `g_signal_connect_data`, which is never freed.

unsafe extern "C" fn on_close(_: Object, window: *mut Window) {
    unsafe {
        // A download that was still running is not a label yet.
        (*window).file = None;
        ((*window).functions.gtk_main_quit)();
    }
}

unsafe extern "C" fn on_address(view: Object, _: Object, window: *mut Window) {
    unsafe {
        let f = &(*window).functions;
        let uri = (f.webkit_web_view_get_uri)(view);
        if !uri.is_null() {
            let shown = CString::new(shown_address(&CStr::from_ptr(uri).to_string_lossy()));
            (f.gtk_label_set_text)((*window).address, shown.unwrap_or_default().as_ptr());
        }
    }
}

/// Links that ask for a new window open in this one.
unsafe extern "C" fn on_new_window(view: Object, action: Object, window: *mut Window) -> Object {
    unsafe {
        let f = &(*window).functions;
        (f.webkit_web_view_load_request)(view, (f.webkit_navigation_action_get_request)(action));
    }
    null_mut()
}

/// Download a PDF, which is a finished label, instead of showing it.
unsafe extern "C" fn on_decide(
    _: Object,
    decision: Object,
    kind: c_int,
    window: *mut Window,
) -> c_int {
    const RESPONSE: c_int = 2;
    if kind != RESPONSE {
        return 0;
    }
    unsafe {
        let f = &(*window).functions;
        let response = (f.webkit_response_policy_decision_get_response)(decision);
        let kind = (f.webkit_uri_response_get_mime_type)(response);
        if kind.is_null() || CStr::from_ptr(kind) != c"application/pdf" {
            return 0;
        }
        (f.webkit_policy_decision_download)(decision);
    }
    1
}

unsafe extern "C" fn on_download(_: Object, download: Object, window: *mut Window) {
    unsafe {
        let f = &(*window).functions;
        for (signal, handler) in [
            (c"decide-destination", on_destination as *const c_void),
            (c"failed", on_download_failed as *const c_void),
            (c"finished", on_downloaded as *const c_void),
        ] {
            (f.g_signal_connect_data)(download, signal.as_ptr(), handler, window.cast(), null(), 0);
        }
    }
}

unsafe extern "C" fn on_destination(
    download: Object,
    suggested: *const c_char,
    window: *mut Window,
) -> c_int {
    unsafe {
        let Some(dirs) = directories::UserDirs::new() else {
            return 0;
        };
        let folder = dirs.download_dir().unwrap_or(dirs.home_dir());
        let path = download_path(folder, &CStr::from_ptr(suggested).to_string_lossy());
        let f = &(*window).functions;
        let name = CString::new(path.as_os_str().as_bytes()).unwrap_or_default();
        let uri = (f.g_filename_to_uri)(name.as_ptr(), null(), null_mut());
        (f.webkit_download_set_destination)(download, uri);
        (f.g_free)(uri);
        (*window).file = Some(path);
    }
    1
}

unsafe extern "C" fn on_download_failed(_: Object, _: Object, window: *mut Window) {
    unsafe { (*window).failed = true }
}

/// Also called after a failure.
unsafe extern "C" fn on_downloaded(_: Object, window: *mut Window) {
    unsafe { ((*window).functions.gtk_main_quit)() }
}

unsafe extern "C" fn on_back(_: Object, window: *mut Window) {
    unsafe { ((*window).functions.webkit_web_view_go_back)((*window).view) }
}

/// Remove the cookies and everything else the pages stored, then start again.
unsafe extern "C" fn on_forget(_: Object, window: *mut Window) {
    const EVERYTHING: c_uint = (1 << 14) - 1;
    unsafe {
        ((*window).functions.webkit_website_data_manager_clear)(
            (*window).data,
            EVERYTHING,
            0,
            null_mut(),
            Some(forgotten),
            window.cast(),
        );
    }
}

unsafe extern "C" fn forgotten(_: Object, _: Object, window: *mut c_void) {
    let window: *mut Window = window.cast();
    unsafe {
        ((*window).functions.webkit_web_view_load_uri)((*window).view, (*window).orders.as_ptr());
    }
}

unsafe extern "C" fn on_choose(_: Object, window: *mut Window) {
    unsafe {
        let f = &(*window).functions;
        (f.gtk_widget_set_sensitive)((*window).choose, 0);
        let reading = CString::new(crate::i18n::tr("Reading the page…")).unwrap_or_default();
        (f.gtk_label_set_text)((*window).address, reading.as_ptr());
        read_page(window, &serde_json::Value::Null);
    }
}

/// Bring the next picture that can be the code into view and read the page's words.
unsafe fn read_page(window: *mut Window, before: &serde_json::Value) {
    // Holds no zeros, as JSON writes them as text.
    let script = format!("const before = {before};\n{}", include_str!("page.js"));
    let script = CString::new(script).unwrap_or_default();
    unsafe {
        match (*window).evaluate {
            // In a world of its own, the page's scripts cannot change what is read.
            Some((evaluate, _)) => evaluate(
                (*window).view,
                script.as_ptr(),
                -1,
                null_mut(),
                c"ThermalPrint".as_ptr(),
                null(),
                null_mut(),
                Some(words_ready),
                window.cast(),
            ),
            None => take_picture(window),
        }
    }
}

/// Keep the page's words, if there are any, then take the picture.
unsafe extern "C" fn words_ready(view: Object, result: Object, window: *mut c_void) {
    let window: *mut Window = window.cast();
    unsafe {
        let f = &(*window).functions;
        (*window).words.clear();
        if let Some((_, finish)) = (*window).evaluate {
            let value = finish(view, result, null_mut());
            if !value.is_null() {
                let text = (f.jsc_value_to_string)(value);
                if !text.is_null() {
                    let words = CStr::from_ptr(text).to_bytes();
                    if words.starts_with(b"{") {
                        (*window).words = [words, b"\n"].concat();
                    }
                    (f.g_free)(text);
                }
                (f.g_object_unref)(value);
            }
        }
        take_picture(window);
    }
}

unsafe fn take_picture(window: *mut Window) {
    const VISIBLE: c_int = 0;
    unsafe {
        let f = &(*window).functions;
        (f.webkit_web_view_get_snapshot)(
            (*window).view,
            VISIBLE,
            0,
            null_mut(),
            Some(picture_ready),
            window.cast(),
        );
    }
}

/// Keep the picture and close the window, or go on when the code is not in it.
unsafe extern "C" fn picture_ready(view: Object, result: Object, window: *mut c_void) {
    let window: *mut Window = window.cast();
    unsafe {
        let f = &(*window).functions;
        let surface = (f.webkit_web_view_get_snapshot_finish)(view, result, null_mut());
        let written = !surface.is_null()
            && (f.cairo_surface_write_to_png_stream)(surface, add_bytes, window.cast()) == 0;
        if !surface.is_null() {
            (f.cairo_surface_destroy)(surface);
        }
        if written && let Some(state) = look_further(&(*window).words, &(*window).picture) {
            (*window).picture.clear();
            read_page(window, &state);
            return;
        }
        (*window).failed = !written;
        (f.gtk_main_quit)();
    }
}

/// How to go on when this picture has no code and another part of the page can still have it.
fn look_further(words: &[u8], picture: &[u8]) -> Option<serde_json::Value> {
    let page = split(words).0.filter(|page| page.more)?;
    let picture = crate::document::opaque(image::load_from_memory(picture).ok()?);
    let error = crate::qr_reader::read(&picture).err()?;
    (!crate::qr_reader::is_several(&error)).then_some(page.state)
}

unsafe extern "C" fn add_bytes(window: *mut c_void, bytes: *const u8, count: c_uint) -> c_int {
    unsafe {
        let window: *mut Window = window.cast();
        let picture = &mut (*window).picture;
        picture.extend_from_slice(std::slice::from_raw_parts(bytes, count as usize));
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sign_in_folder_is_private_even_when_it_was_not() {
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("a/amazon");
        let mode = || std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
        private_folder(&dir).unwrap();
        assert_eq!(mode(), 0o700);
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        private_folder(&dir).unwrap();
        assert_eq!(mode(), 0o700);
    }

    #[test]
    fn the_words_and_the_picture_are_told_apart() {
        let words = br#"{"width":2,"height":1,"texts":[],"pictures":[],"others":["a\nb"]}"#;
        let (page, picture) = split(b"\x89PNG\n{");
        assert!(page.is_none() && picture == b"\x89PNG\n{");
        let answer = [&words[..], b"\n\x89PNG\n"].concat();
        let (page, picture) = split(&answer);
        assert!(page.is_some() && picture == b"\x89PNG\n");
    }

    #[test]
    fn a_downloaded_label_is_a_new_pdf_in_its_folder() {
        let base = tempfile::tempdir().unwrap();
        let named = |suggested: &str| download_path(base.path(), suggested);
        assert_eq!(named("../../label.pdf"), base.path().join("label.pdf"));
        assert_eq!(named("print"), base.path().join("print.pdf"));
        assert_eq!(named(""), base.path().join("Amazon return label.pdf"));
        std::fs::write(named("label.pdf"), "").unwrap();
        assert_eq!(named("label.pdf"), base.path().join("label (2).pdf"));
    }

    #[test]
    fn the_library_has_every_function_that_is_used() {
        if !available() {
            return;
        }
        // SAFETY: only looks the functions up; none is called.
        let library = std::mem::ManuallyDrop::new(unsafe { Library::new(LIBRARY) }.unwrap());
        Functions::load(&library).unwrap();
        unsafe { library.get::<*const c_void>(b"webkit_website_data_manager_new") }.unwrap();
    }
}
