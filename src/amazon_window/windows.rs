//! Windows: WebView2, Microsoft Edge's web view, which is part of Windows 11. The bar with the
//! buttons is a second small web view, so it follows the system's scale and dark style.
use super::*;
use base64::Engine as _;
use serde_json::{Value, json};
use std::{
    cell::{Cell, OnceCell, RefCell},
    io::Write,
    rc::Rc,
    sync::mpsc,
};
use webview2_com::{
    CallDevToolsProtocolMethodCompletedHandler, CapturePreviewCompletedHandler,
    ClearBrowsingDataCompletedHandler, CoreWebView2EnvironmentOptions,
    CreateCoreWebView2ControllerCompletedHandler, CreateCoreWebView2EnvironmentCompletedHandler,
    DevToolsProtocolEventReceivedEventHandler,
    Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG, CreateCoreWebView2EnvironmentWithOptions,
        GetAvailableCoreWebView2BrowserVersionString, ICoreWebView2, ICoreWebView2_13,
        ICoreWebView2Controller, ICoreWebView2Environment, ICoreWebView2EnvironmentOptions,
        ICoreWebView2Profile2,
    },
    NavigationCompletedEventHandler, NewWindowRequestedEventHandler, SourceChangedEventHandler,
    WebMessageReceivedEventHandler, take_pwstr,
};
use windows::{
    Win32::{
        Foundation::{
            E_POINTER, HANDLE, HANDLE_FLAG_INHERIT, HANDLE_FLAGS, HWND, LPARAM, LRESULT, RECT,
            SetHandleInformation, WPARAM,
        },
        Graphics::Gdi::{GetStockObject, HBRUSH, UpdateWindow, WHITE_BRUSH},
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, STREAM_SEEK_SET},
            LibraryLoader::GetModuleHandleW,
        },
        UI::{
            HiDpi::{
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, GetDpiForWindow,
                SetProcessDpiAwarenessContext,
            },
            Shell::SHCreateMemStream,
            WindowsAndMessaging::{
                CW_USEDEFAULT, CreateIconFromResourceEx, CreateWindowExW, DefWindowProcW,
                DispatchMessageW, GetClientRect, GetMessageW, GetSystemMetrics, IDC_ARROW,
                KillTimer, LR_DEFAULTCOLOR, LoadCursorW, MSG, PostQuitMessage, RegisterClassW,
                SM_CXSCREEN, SM_CYSCREEN, SW_HIDE, SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOZORDER,
                SetForegroundWindow, SetTimer, SetWindowPos, ShowWindow, TranslateMessage,
                WINDOW_EX_STYLE, WM_DESTROY, WM_DPICHANGED, WM_SETFOCUS, WM_SIZE, WM_TIMER,
                WNDCLASSW, WS_OVERLAPPEDWINDOW,
            },
        },
    },
    core::{HSTRING, Interface, PCWSTR, PWSTR, w},
};

/// How long Edge gets for a picture, in milliseconds, before the other way is tried.
const PICTURE_TIME: u32 = 5000;
const PICTURE_TIMER: usize = 1;

/// The height of the bar, before the screen's scale.
const BAR: i32 = 48;

pub fn available() -> bool {
    static FOUND: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FOUND.get_or_init(|| {
        let mut version = PWSTR::null();
        // SAFETY: gives a string that `take_pwstr` frees.
        unsafe { GetAvailableCoreWebView2BrowserVersionString(PCWSTR::null(), &mut version) }
            .is_ok_and(|()| !take_pwstr(version).is_empty())
    })
}

/// What the window's buttons act on.
struct Window {
    handle: HWND,
    start: String,
    pipe: RefCell<std::fs::File>,
    bar: OnceCell<ICoreWebView2Controller>,
    page: OnceCell<ICoreWebView2Controller>,
    /// The page is being read, and the bar says so.
    busy: Cell<bool>,
    /// The page's words, once "Use this return" was pressed.
    words: RefCell<Vec<u8>>,
    /// Which picture is being taken, so that a late one is not used.
    picture: Cell<usize>,
    /// Both ways to take it were tried.
    second: Cell<bool>,
}

thread_local! {
    static WINDOW: OnceCell<Rc<Window>> = const { OnceCell::new() };
}

pub fn run(site: &str) -> Result<()> {
    let output = std::io::stdout();
    let pipe = {
        use std::os::windows::io::AsHandle;
        output.as_handle().try_clone_to_owned()?
    };
    // SAFETY: Win32 calls with handles made here, all on this one thread.
    unsafe {
        // Edge's processes must not keep the pipe open. The copy above is not inherited.
        use std::os::windows::io::AsRawHandle;
        let _ = SetHandleInformation(
            HANDLE(output.as_raw_handle()),
            HANDLE_FLAG_INHERIT.0,
            HANDLE_FLAGS(0),
        );
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let handle = new_window()?;
        let window = Rc::new(Window {
            handle,
            start: start_page(site),
            pipe: RefCell::new(pipe.into()),
            bar: OnceCell::new(),
            page: OnceCell::new(),
            busy: Cell::new(false),
            words: RefCell::default(),
            picture: Cell::new(0),
            second: Cell::new(false),
        });
        WINDOW.with(|cell| {
            let _ = cell.set(window.clone());
        });
        // Shown before Edge starts: a view made in a hidden window may never draw.
        let _ = ShowWindow(handle, SW_SHOWNORMAL);
        let _ = SetForegroundWindow(handle);
        let environment = new_environment()?;
        let bar = new_controller(&environment, handle)?;
        let page = new_controller(&environment, handle)?;
        let _ = window.bar.set(bar);
        let _ = window.page.set(page);
        window.arrange();
        for part in [window.bar.get(), window.page.get()].into_iter().flatten() {
            part.SetIsVisible(true)?;
        }
        window.connect()?;
        let _ = UpdateWindow(handle);
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    Ok(())
}

unsafe fn new_window() -> Result<HWND> {
    unsafe {
        let module = GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(on_message),
            hInstance: module.into(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hIcon: CreateIconFromResourceEx(
                include_bytes!("../../data/org.thermalprint.ThermalPrint.png"),
                true,
                0x0003_0000,
                0,
                0,
                LR_DEFAULTCOLOR,
            )
            .unwrap_or_default(),
            hbrBackground: HBRUSH(GetStockObject(WHITE_BRUSH).0),
            lpszClassName: w!("ThermalPrintAmazon"),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(windows::core::Error::from_thread().into());
        }
        let scaled = |size: i32| size * GetDpiForSystem() as i32 / 96;
        Ok(CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            class.lpszClassName,
            w!("Amazon · ThermalPrint"),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            scaled(1100).min(GetSystemMetrics(SM_CXSCREEN) * 9 / 10),
            scaled(850).min(GetSystemMetrics(SM_CYSCREEN) * 9 / 10),
            None,
            None,
            Some(module.into()),
            None,
        )?)
    }
}

/// Where the window keeps its sign-in: a folder of this person's own profile.
fn profile() -> Result<PathBuf> {
    if test_page().is_some() {
        return Ok(tempfile::tempdir()?.keep());
    }
    Ok(
        directories::ProjectDirs::from("org", "ThermalPrint", "ThermalPrint")
            .context("no data folder")?
            .data_local_dir()
            .join("amazon"),
    )
}

unsafe fn new_environment() -> Result<ICoreWebView2Environment> {
    let folder = profile()?;
    std::fs::create_dir_all(&folder)?;
    let (tx, rx) = mpsc::channel();
    let done = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
        move |result, environment| {
            let made = result.and_then(|()| environment.ok_or_else(|| E_POINTER.into()));
            let _ = tx.send(made);
            Ok(())
        },
    ));
    // Edge draws nothing while another window covers this one, and then never gives the
    // picture of the page. The page is also read when it is covered.
    let options = CoreWebView2EnvironmentOptions::default();
    unsafe {
        options.set_additional_browser_arguments(
            "--disable-features=CalculateNativeWinOcclusion --disable-backgrounding-occluded-windows --disable-renderer-backgrounding".into(),
        );
        CreateCoreWebView2EnvironmentWithOptions(
            PCWSTR::null(),
            &HSTRING::from(folder.as_path()),
            &ICoreWebView2EnvironmentOptions::from(options),
            &done,
        )?;
    }
    wait(rx)
}

unsafe fn new_controller(
    environment: &ICoreWebView2Environment,
    parent: HWND,
) -> Result<ICoreWebView2Controller> {
    let (tx, rx) = mpsc::channel();
    let done = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
        move |result, controller| {
            let made = result.and_then(|()| controller.ok_or_else(|| E_POINTER.into()));
            let _ = tx.send(made);
            Ok(())
        },
    ));
    unsafe { environment.CreateCoreWebView2Controller(parent, &done)? };
    wait(rx)
}

/// Wait for an answer that comes as a window message.
fn wait<T>(answer: mpsc::Receiver<windows::core::Result<T>>) -> Result<T> {
    webview2_com::wait_with_pump(answer)
        .map_err(|error| anyhow::anyhow!("{error:?}"))?
        .map_err(Into::into)
}

unsafe extern "system" fn on_message(
    handle: HWND,
    message: u32,
    wide: WPARAM,
    long: LPARAM,
) -> LRESULT {
    // Not there yet while the window is being made.
    let window = WINDOW.with(|cell| cell.get().cloned());
    unsafe {
        match (message, window) {
            (WM_SIZE, Some(window)) => window.arrange(),
            (WM_SETFOCUS, Some(window)) => window.focus(),
            (WM_DPICHANGED, Some(window)) => {
                let area = &*(long.0 as *const RECT);
                let _ = SetWindowPos(
                    handle,
                    None,
                    area.left,
                    area.top,
                    area.right - area.left,
                    area.bottom - area.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                window.arrange();
            }
            (WM_TIMER, Some(window)) => {
                let _ = KillTimer(Some(handle), PICTURE_TIMER);
                window.pictured(window.picture.get(), Err(anyhow::anyhow!("no answer")));
            }
            // Closed without choosing: the program ends and sends nothing.
            (WM_DESTROY, _) => PostQuitMessage(0),
            _ => return DefWindowProcW(handle, message, wide, long),
        }
    }
    LRESULT(0)
}

type Answer = Box<dyn FnOnce(Rc<Window>, Result<Value>)>;

impl Window {
    /// Give both parts their place.
    unsafe fn arrange(&self) {
        let (Some(bar), Some(page)) = (self.bar.get(), self.page.get()) else {
            return;
        };
        unsafe {
            let mut area = RECT::default();
            let _ = GetClientRect(self.handle, &mut area);
            let height = BAR * GetDpiForWindow(self.handle) as i32 / 96;
            let _ = bar.SetBounds(RECT {
                bottom: height,
                ..area
            });
            let _ = page.SetBounds(RECT {
                top: height,
                ..area
            });
        }
    }

    unsafe fn focus(&self) {
        use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC;
        if let Some(page) = self.page.get() {
            let _ = unsafe { page.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC) };
        }
    }

    fn view(&self) -> windows::core::Result<ICoreWebView2> {
        let page = self.page.get().ok_or(E_POINTER)?;
        unsafe { page.CoreWebView2() }
    }

    unsafe fn connect(self: &Rc<Self>) -> Result<()> {
        let bar = unsafe { self.bar.get().context("no bar")?.CoreWebView2()? };
        let page = self.view()?;
        let mut token = 0;
        unsafe {
            let window = self.clone();
            bar.add_WebMessageReceived(
                &WebMessageReceivedEventHandler::create(Box::new(move |_, message| {
                    let mut text = PWSTR::null();
                    message
                        .ok_or(E_POINTER)?
                        .TryGetWebMessageAsString(&mut text)?;
                    match take_pwstr(text).as_str() {
                        // The page is loaded once the bar can show its address.
                        "ready" => window.load_start()?,
                        "back" => window.view()?.GoBack()?,
                        "forget" => window.forget()?,
                        "choose" => window.use_return(),
                        _ => {}
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            let window = self.clone();
            page.add_SourceChanged(
                &SourceChangedEventHandler::create(Box::new(move |_, _| {
                    window.show_address();
                    Ok(())
                })),
                &mut token,
            )?;
            // Links that ask for a new window open in this one.
            page.add_NewWindowRequested(
                &NewWindowRequestedEventHandler::create(Box::new(|view, request| {
                    let request = request.ok_or(E_POINTER)?;
                    let mut address = PWSTR::null();
                    request.Uri(&mut address)?;
                    request.SetHandled(true)?;
                    let address = HSTRING::from(take_pwstr(address));
                    view.ok_or(E_POINTER)?.Navigate(&address)
                })),
                &mut token,
            )?;
            if test_page().is_some() {
                let window = self.clone();
                page.add_NavigationCompleted(
                    &NavigationCompletedEventHandler::create(Box::new(move |_, _| {
                        window.use_return();
                        Ok(())
                    })),
                    &mut token,
                )?;
            }
            // A PDF is a finished label: it is saved instead of shown. Every document stops
            // here for a moment, before the page gets it.
            let window = self.clone();
            page.GetDevToolsProtocolEventReceiver(w!("Fetch.requestPaused"))?
                .add_DevToolsProtocolEventReceived(
                    &DevToolsProtocolEventReceivedEventHandler::create(Box::new(
                        move |_, event| {
                            let mut text = PWSTR::null();
                            event.ok_or(E_POINTER)?.ParameterObjectAsJson(&mut text)?;
                            let event = serde_json::from_str(&take_pwstr(text));
                            window.on_document(&event.unwrap_or_default());
                            Ok(())
                        },
                    )),
                    &mut token,
                )?;
        }
        let documents =
            json!({"patterns": [{"resourceType": "Document", "requestStage": "Response"}]});
        self.call("Fetch.enable", &documents, |_, _| {});
        let names = json!({
            "back": crate::i18n::tr("Back"),
            "forget": crate::i18n::tr("Sign out and forget"),
            "choose": crate::i18n::tr("Use this return"),
        });
        let html = include_str!("bar.html")
            .replace("<script>", &format!("<script>\n  const names = {names};"));
        unsafe { bar.NavigateToString(&HSTRING::from(html))? };
        Ok(())
    }

    fn load_start(&self) -> windows::core::Result<()> {
        unsafe { self.view()?.Navigate(&HSTRING::from(self.start.as_str())) }
    }

    /// Show a text in the bar.
    fn show(&self, text: &str) {
        let script = format!("show({}, {})", json!(text), self.busy.get());
        if let Some(bar) = self.bar.get() {
            let _ = unsafe {
                bar.CoreWebView2()
                    .and_then(|bar| bar.ExecuteScript(&HSTRING::from(script), None))
            };
        }
    }

    fn show_address(&self) {
        // While the page is read, the bar says so.
        if self.busy.get() {
            return;
        }
        let mut address = PWSTR::null();
        if self
            .view()
            .and_then(|view| unsafe { view.Source(&mut address) })
            .is_ok()
        {
            self.show(shown_address(&take_pwstr(address)));
        }
    }

    /// Remove the cookies and everything else the pages stored, then start again.
    fn forget(self: &Rc<Self>) -> windows::core::Result<()> {
        let window = self.clone();
        unsafe {
            self.view()?
                .cast::<ICoreWebView2_13>()?
                .Profile()?
                .cast::<ICoreWebView2Profile2>()?
                .ClearBrowsingDataAll(&ClearBrowsingDataCompletedHandler::create(Box::new(
                    move |_| window.load_start(),
                )))
        }
    }

    /// Call one of the browser's own functions, described in the Chrome DevTools Protocol.
    fn call(
        self: &Rc<Self>,
        name: &str,
        parameters: &Value,
        then: impl FnOnce(Rc<Self>, Result<Value>) + 'static,
    ) {
        let then: Rc<Cell<Option<Answer>>> = Rc::new(Cell::new(Some(Box::new(then))));
        let (window, after, method) = (self.clone(), then.clone(), name.to_owned());
        let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
            move |result, answer: String| {
                if let Some(then) = after.take() {
                    let answer = result
                        .map_err(anyhow::Error::from)
                        .and_then(|()| Ok(serde_json::from_str(&answer)?));
                    if test_page().is_some() {
                        let answer = format!("{answer:?}");
                        eprintln!("{method}: {}", answer.chars().take(200).collect::<String>());
                    }
                    then(window, answer);
                }
                Ok(())
            },
        ));
        let (name, parameters) = (HSTRING::from(name), HSTRING::from(parameters.to_string()));
        let started = self
            .view()
            .and_then(|view| unsafe { view.CallDevToolsProtocolMethod(&name, &parameters, &done) });
        if let Err(error) = started
            && let Some(then) = then.take()
        {
            then(self.clone(), Err(error.into()));
        }
    }

    /// Let the page have a document, or save it when it is a PDF.
    fn on_document(self: &Rc<Self>, event: &Value) {
        let id = json!({"requestId": event["requestId"]});
        let header = |name: &str| {
            event["responseHeaders"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|header| {
                    header["name"]
                        .as_str()
                        .is_some_and(|found| found.eq_ignore_ascii_case(name))
                })
                .and_then(|header| header["value"].as_str())
                .unwrap_or_default()
                .to_owned()
        };
        let kind = header("content-type").to_ascii_lowercase();
        if event["responseStatusCode"] != 200 || !kind.starts_with("application/pdf") {
            self.call("Fetch.continueRequest", &id, |_, _| {});
            return;
        }
        let name = file_name(
            &header("content-disposition"),
            event["request"]["url"].as_str().unwrap_or_default(),
        );
        self.call("Fetch.getResponseBody", &id, move |window, answer| {
            let saved = answer.and_then(|answer| {
                let body = answer["body"].as_str().context("no content")?;
                let label = if answer["base64Encoded"] == true {
                    base64::engine::general_purpose::STANDARD.decode(body)?
                } else {
                    body.as_bytes().to_vec()
                };
                let path = new_download(&name).context("no Downloads folder")?;
                std::fs::write(&path, label)?;
                Ok(path)
            });
            match saved {
                Ok(path) => window.finish(&super::answer(Some(&path), b"", b"")),
                Err(error) => fail(&error),
            }
        });
    }

    fn use_return(self: &Rc<Self>) {
        if self.busy.replace(true) {
            return;
        }
        self.show(crate::i18n::tr("Reading the page…"));
        self.read_page(Value::Null);
    }

    /// Bring the next picture that can be the code into view and read the page's words, then
    /// take the picture.
    fn read_page(self: &Rc<Self>, before: Value) {
        self.words.borrow_mut().clear();
        self.call("Page.getFrameTree", &json!({}), move |window, tree| {
            let frame = tree.map(|tree| tree["frameTree"]["frame"]["id"].clone());
            // In a world of its own, the page's scripts cannot change what is read.
            let world = json!({"frameId": frame.unwrap_or_default(), "worldName": "ThermalPrint"});
            window.call("Page.createIsolatedWorld", &world, move |window, world| {
                let Ok(world) = world else {
                    return window.take_picture();
                };
                let script = json!({
                    "expression": format!("(async () => {{ {} }})()", page_script(&before)),
                    "contextId": world["executionContextId"],
                    "awaitPromise": true,
                    "returnByValue": true,
                });
                window.call("Runtime.evaluate", &script, |window, answer| {
                    if let Some(words) = answer.unwrap_or_default()["result"]["value"]
                        .as_str()
                        .filter(|words| words.starts_with('{'))
                    {
                        *window.words.borrow_mut() = format!("{words}\n").into_bytes();
                    }
                    window.take_picture();
                });
            });
        });
    }

    /// Take the picture and end, or go on when the code is not in it. When Edge does not give
    /// it in one way, the other way is tried, so that the person never waits for nothing.
    fn take_picture(self: &Rc<Self>) {
        let number = self.picture.get() + 1;
        self.picture.set(number);
        unsafe { SetTimer(Some(self.handle), PICTURE_TIMER, PICTURE_TIME, None) };
        if self.second.get() {
            let png = json!({"format": "png"});
            self.call("Page.captureScreenshot", &png, move |window, answer| {
                let picture = answer.and_then(|answer| {
                    let data = answer["data"].as_str().context("no picture")?;
                    Ok(base64::engine::general_purpose::STANDARD.decode(data)?)
                });
                window.pictured(number, picture);
            });
        } else if let Err(error) = unsafe { self.preview(number) } {
            self.pictured(number, Err(error));
        }
    }

    unsafe fn preview(self: &Rc<Self>, number: usize) -> Result<()> {
        unsafe {
            let stream = SHCreateMemStream(None).context("no memory")?;
            let (window, written) = (self.clone(), stream.clone());
            let done = CapturePreviewCompletedHandler::create(Box::new(move |result| {
                let picture = result.map_err(anyhow::Error::from).and_then(|()| {
                    written.Seek(0, STREAM_SEEK_SET, None)?;
                    let (mut picture, mut part) = (Vec::new(), vec![0_u8; 1 << 16]);
                    loop {
                        let mut length = 0;
                        written
                            .Read(
                                part.as_mut_ptr().cast(),
                                part.len() as u32,
                                Some(&mut length),
                            )
                            .ok()?;
                        if length == 0 {
                            return Ok(picture);
                        }
                        picture.extend_from_slice(&part[..length as usize]);
                    }
                });
                window.pictured(number, picture);
                Ok(())
            }));
            self.view()?.CapturePreview(
                COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
                &stream,
                &done,
            )?;
        }
        Ok(())
    }

    /// Use picture `number`, unless another one was started since.
    fn pictured(self: &Rc<Self>, number: usize, picture: Result<Vec<u8>>) {
        if number != self.picture.get() {
            return;
        }
        self.picture.set(number + 1);
        let _ = unsafe { KillTimer(Some(self.handle), PICTURE_TIMER) };
        if test_page().is_some() {
            eprintln!("Picture: {:?}", picture.as_ref().map(Vec::len));
        }
        let picture = match picture {
            Ok(picture) => picture,
            Err(_) if !self.second.replace(true) => return self.take_picture(),
            Err(error) => fail(&error),
        };
        let words = self.words.borrow().clone();
        match next(&words, &picture) {
            Next::Done => self.finish(&super::answer(None, &words, &picture)),
            Next::Further(state) => self.read_page(state),
            Next::Stay(why) => {
                self.busy.set(false);
                self.show(why);
            }
        }
    }

    fn finish(&self, answer: &[u8]) {
        let _ = unsafe { ShowWindow(self.handle, SW_HIDE) };
        if let Err(error) = self.pipe.borrow_mut().write_all(answer) {
            fail(&error.into());
        }
        // Closed properly, so that Edge saves the sign-in.
        for part in [self.page.get(), self.bar.get()].into_iter().flatten() {
            let _ = unsafe { part.Close() };
        }
        unsafe { PostQuitMessage(0) };
    }
}

fn fail(error: &anyhow::Error) -> ! {
    eprintln!("Cannot show Amazon: {error:#}");
    std::process::exit(1);
}

/// The name for a label: what the site calls it, or the last part of its address.
fn file_name(disposition: &str, address: &str) -> String {
    disposition
        .split(';')
        .filter_map(|part| part.trim().split_once('='))
        .find(|(key, _)| key.eq_ignore_ascii_case("filename"))
        .map(|(_, name)| name.trim_matches('"').to_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| {
            let name = shown_address(address).rsplit('/').next();
            name.filter(|name| name.to_ascii_lowercase().ends_with(".pdf"))
                .unwrap_or_default()
                .to_owned()
        })
        .chars()
        .map(|letter| match letter {
            '<' | '>' | ':' | '"' | '|' | '?' | '*' => '_',
            letter if letter.is_control() => '_',
            letter => letter,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_are_named_as_the_site_does() {
        let address = "https://www.amazon.com/labels/return-1.pdf?token=1";
        assert_eq!(
            file_name("attachment; filename=\"my: label.pdf\"", address),
            "my_ label.pdf"
        );
        assert_eq!(file_name("inline", address), "return-1.pdf");
        assert_eq!(file_name("", "https://www.amazon.com/spr/label"), "");
    }
}
