//! macOS: AppKit and WebKit, both part of the system.
use super::*;
use block2::RcBlock;
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained, runtime::AnyObject, runtime::ProtocolObject, sel,
};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSApplicationDelegate, NSAutoresizingMaskOptions,
    NSBackingStoreType, NSBitmapImageFileType, NSBitmapImageRep, NSButton, NSImage,
    NSLineBreakMode, NSMenu, NSMenuItem, NSTextField, NSView, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{
    NSDate, NSDictionary, NSError, NSNotification, NSObject, NSObjectProtocol, NSPoint, NSRect,
    NSSize, NSString, NSURL, NSURLRequest, NSURLResponse,
};
use objc2_web_kit::{
    WKContentWorld, WKDownload, WKDownloadDelegate, WKNavigation, WKNavigationAction,
    WKNavigationDelegate, WKNavigationResponse, WKNavigationResponsePolicy, WKUIDelegate,
    WKWebView, WKWebViewConfiguration, WKWebsiteDataStore, WKWindowFeatures,
};
use std::{
    cell::{OnceCell, RefCell},
    io::Write,
    os::fd::{AsFd, OwnedFd},
};

pub fn available() -> bool {
    true
}

unsafe extern "C" {
    fn dup2(from: std::ffi::c_int, to: std::ffi::c_int) -> std::ffi::c_int;
}

const BAR: f64 = 46.;

/// What the window's buttons act on.
struct Ivars {
    pipe: OwnedFd,
    start: String,
    parts: OnceCell<Parts>,
    /// The page's words, once "Use this return" was pressed.
    words: RefCell<Vec<u8>>,
    /// Where the label is being downloaded.
    file: RefCell<Option<PathBuf>>,
}

struct Parts {
    window: Retained<NSWindow>,
    view: Retained<WKWebView>,
    address: Retained<NSTextField>,
    choose: Retained<NSButton>,
}

define_class!(
    // SAFETY: NSObject has no rules for subclasses, and this one has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ThermalPrintAmazonWindow"]
    #[ivars = Ivars]
    struct Window;

    unsafe impl NSObjectProtocol for Window {}

    unsafe impl NSApplicationDelegate for Window {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn did_finish_launching(&self, _: &NSNotification) {
            self.show();
        }

        /// Closed without choosing: the program ends and sends nothing.
        #[unsafe(method(applicationShouldTerminateAfterLastWindowClosed:))]
        fn ends_with_its_window(&self, _: &NSApplication) -> bool {
            true
        }
    }

    impl Window {
        #[unsafe(method(goBack:))]
        fn go_back(&self, _: Option<&AnyObject>) {
            unsafe { self.parts().view.goBack() };
        }

        /// Remove the cookies and everything else the pages stored, then start again.
        #[unsafe(method(forget:))]
        fn forget(&self, _: Option<&AnyObject>) {
            let window = self.retained();
            unsafe {
                let store = self.parts().view.configuration().websiteDataStore();
                store.removeDataOfTypes_modifiedSince_completionHandler(
                    &WKWebsiteDataStore::allWebsiteDataTypes(self.mtm()),
                    &NSDate::distantPast(),
                    &RcBlock::new(move || window.load_start()),
                );
            }
        }

        #[unsafe(method(useReturn:))]
        fn use_return(&self, _: Option<&AnyObject>) {
            self.start_reading();
        }
    }

    unsafe impl WKUIDelegate for Window {
        /// Links that ask for a new window open in this one.
        #[unsafe(method_id(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:))]
        fn new_window(
            &self,
            view: &WKWebView,
            _: &WKWebViewConfiguration,
            action: &WKNavigationAction,
            _: &WKWindowFeatures,
        ) -> Option<Retained<WKWebView>> {
            unsafe { view.loadRequest(&action.request()) };
            None
        }
    }

    unsafe impl WKNavigationDelegate for Window {
        #[unsafe(method(webView:didCommitNavigation:))]
        fn did_commit(&self, _: &WKWebView, _: Option<&WKNavigation>) {
            self.show_address();
        }

        #[unsafe(method(webView:didFinishNavigation:))]
        fn did_finish(&self, _: &WKWebView, _: Option<&WKNavigation>) {
            self.show_address();
            if test_page().is_some() {
                self.start_reading();
            }
        }

        /// Download a PDF, which is a finished label, instead of showing it.
        #[unsafe(method(webView:decidePolicyForNavigationResponse:decisionHandler:))]
        fn decide(
            &self,
            view: &WKWebView,
            response: &WKNavigationResponse,
            answer: &block2::DynBlock<dyn Fn(WKNavigationResponsePolicy)>,
        ) {
            let pdf = unsafe { response.response() }
                .MIMEType()
                .is_some_and(|kind| kind.to_string().eq_ignore_ascii_case("application/pdf"));
            // Downloads came with macOS 11.3.
            let can = view.respondsToSelector(sel!(startDownloadUsingRequest:completionHandler:));
            answer.call((if pdf && can {
                WKNavigationResponsePolicy::Download
            } else {
                WKNavigationResponsePolicy::Allow
            },));
        }

        #[unsafe(method(webView:navigationResponse:didBecomeDownload:))]
        fn became_download(&self, _: &WKWebView, _: &WKNavigationResponse, download: &WKDownload) {
            unsafe { download.setDelegate(Some(ProtocolObject::from_ref(self))) };
        }
    }

    unsafe impl WKDownloadDelegate for Window {
        #[unsafe(method(download:decideDestinationUsingResponse:suggestedFilename:completionHandler:))]
        fn destination(
            &self,
            _: &WKDownload,
            _: &NSURLResponse,
            suggested: &NSString,
            answer: &block2::DynBlock<dyn Fn(*mut NSURL)>,
        ) {
            let path = new_download(&suggested.to_string());
            let url = path
                .as_deref()
                .map(|path| NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy())));
            *self.ivars().file.borrow_mut() = path;
            let url = url.as_deref().map_or(std::ptr::null(), std::ptr::from_ref);
            answer.call((url.cast_mut(),));
        }

        #[unsafe(method(downloadDidFinish:))]
        fn downloaded(&self, _: &WKDownload) {
            let file = self.ivars().file.borrow().clone();
            self.finish(&answer(file.as_deref(), b"", b""));
        }

        #[unsafe(method(download:didFailWithError:resumeData:))]
        fn download_failed(&self, _: &WKDownload, error: &NSError, _: Option<&AnyObject>) {
            fail(&error.localizedDescription().to_string());
        }
    }
);

impl Window {
    fn new(mtm: MainThreadMarker, pipe: OwnedFd, start: String) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            pipe,
            start,
            parts: OnceCell::new(),
            words: RefCell::default(),
            file: RefCell::default(),
        });
        // SAFETY: NSObject's plain initializer.
        unsafe { msg_send![super(this), init] }
    }

    fn parts(&self) -> &Parts {
        self.ivars().parts.get().expect("the window was shown")
    }

    fn retained(&self) -> Retained<Self> {
        objc2::Message::retain(self)
    }

    fn show(&self) {
        let mtm = self.mtm();
        let tr = |text: &str| NSString::from_str(crate::i18n::tr(text));
        let size = NSSize::new(1100., 850.);
        let whole = NSRect::new(NSPoint::ZERO, size);
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                whole,
                NSWindowStyleMask::Titled
                    | NSWindowStyleMask::Closable
                    | NSWindowStyleMask::Miniaturizable
                    | NSWindowStyleMask::Resizable,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        // SAFETY: `parts` keeps it, so closing must not free it as well.
        unsafe { window.setReleasedWhenClosed(false) };
        window.setTitle(&NSString::from_str("Amazon · ThermalPrint"));
        window.setContentMinSize(NSSize::new(640., 400.));
        let content = NSView::initWithFrame(NSView::alloc(mtm), whole);

        // The bar: Back, the address, Sign out and forget, Use this return.
        let middle = |height: f64| size.height - BAR + (BAR - height) / 2.;
        let button = |title: &str, action| {
            let target: &AnyObject = self;
            // SAFETY: the actions are methods of this class that take the sender.
            let button = unsafe {
                NSButton::buttonWithTitle_target_action(&tr(title), Some(target), Some(action), mtm)
            };
            button.sizeToFit();
            button
        };
        let place = |button: &NSButton, x: f64, side: NSAutoresizingMaskOptions| {
            button.setFrameOrigin(NSPoint::new(x, middle(button.frame().size.height)));
            button.setAutoresizingMask(side | NSAutoresizingMaskOptions::ViewMinYMargin);
            content.addSubview(button);
        };
        let back = button("Back", sel!(goBack:));
        let forget = button("Sign out and forget", sel!(forget:));
        let choose = button("Use this return", sel!(useReturn:));
        let choose_x = size.width - 12. - choose.frame().size.width;
        let forget_x = choose_x - 8. - forget.frame().size.width;
        place(&back, 12., NSAutoresizingMaskOptions::ViewMaxXMargin);
        place(&forget, forget_x, NSAutoresizingMaskOptions::ViewMinXMargin);
        place(&choose, choose_x, NSAutoresizingMaskOptions::ViewMinXMargin);
        // The blue button.
        choose.setBezelColor(Some(&objc2_app_kit::NSColor::controlAccentColor()));
        let address = NSTextField::labelWithString(&NSString::new(), mtm);
        address.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        let left = 12. + back.frame().size.width + 10.;
        address.setFrame(NSRect::new(
            NSPoint::new(left, middle(18.)),
            NSSize::new((forget_x - 10. - left).max(20.), 18.),
        ));
        address.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewMinYMargin,
        );
        content.addSubview(&address);

        let view = unsafe {
            let configuration = WKWebViewConfiguration::new(mtm);
            if test_page().is_some() {
                configuration.setWebsiteDataStore(&WKWebsiteDataStore::nonPersistentDataStore(mtm));
            }
            let view = WKWebView::initWithFrame_configuration(
                WKWebView::alloc(mtm),
                NSRect::new(NSPoint::ZERO, NSSize::new(size.width, size.height - BAR)),
                &configuration,
            );
            view.setNavigationDelegate(Some(ProtocolObject::from_ref(self)));
            view.setUIDelegate(Some(ProtocolObject::from_ref(self)));
            view.setAllowsBackForwardNavigationGestures(true);
            view
        };
        view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        content.addSubview(&view);
        window.setContentView(Some(&content));
        window.center();
        window.makeKeyAndOrderFront(None);
        window.makeFirstResponder(Some(&view));
        let app = NSApplication::sharedApplication(mtm);
        app.setMainMenu(Some(&menu(mtm)));
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
        let _ = self.ivars().parts.set(Parts {
            window,
            view,
            address,
            choose,
        });
        self.load_start();
    }

    fn load_start(&self) {
        if let Some(url) = NSURL::URLWithString(&NSString::from_str(&self.ivars().start)) {
            unsafe {
                self.parts()
                    .view
                    .loadRequest(&NSURLRequest::requestWithURL(&url))
            };
        }
    }

    fn show_address(&self) {
        let parts = self.parts();
        // While the page is read, the bar says so.
        if parts.choose.isEnabled()
            && let Some(url) = unsafe { parts.view.URL() }.and_then(|url| url.absoluteString())
        {
            let shown = NSString::from_str(shown_address(&url.to_string()));
            parts.address.setStringValue(&shown);
        }
    }

    fn start_reading(&self) {
        let parts = self.parts();
        parts.choose.setEnabled(false);
        let reading = crate::i18n::tr("Reading the page…");
        parts.address.setStringValue(&NSString::from_str(reading));
        self.read_page(&serde_json::Value::Null);
    }

    /// Bring the next picture that can be the code into view and read the page's words, then
    /// take the picture.
    fn read_page(&self, before: &serde_json::Value) {
        let window = self.retained();
        let ready = RcBlock::new(move |value: *mut AnyObject, _: *mut NSError| {
            // SAFETY: WebKit gives nothing or an object that lives during this call.
            let words = unsafe { value.as_ref() }
                .and_then(|value| value.downcast_ref::<NSString>())
                .map(ToString::to_string)
                .filter(|words| words.starts_with('{'));
            *window.ivars().words.borrow_mut() =
                words.map_or_else(Vec::new, |words| format!("{words}\n").into_bytes());
            window.take_picture();
        });
        unsafe {
            // In a world of its own, the page's scripts cannot change what is read.
            self.parts()
                .view
                .callAsyncJavaScript_arguments_inFrame_inContentWorld_completionHandler(
                    &NSString::from_str(&page_script(before)),
                    None,
                    None,
                    &WKContentWorld::defaultClientWorld(self.mtm()),
                    Some(&ready),
                );
        }
    }

    /// Take the picture and end, or go on when the code is not in it.
    fn take_picture(&self) {
        let window = self.retained();
        let ready = RcBlock::new(move |image: *mut NSImage, error: *mut NSError| {
            // SAFETY: as above.
            let Some(picture) = unsafe { image.as_ref() }.and_then(png) else {
                let why = unsafe { error.as_ref() }.map(|error| error.localizedDescription());
                fail(&why.map_or("no picture could be taken".into(), |why| why.to_string()));
            };
            let words = window.ivars().words.borrow().clone();
            match next(&words, &picture) {
                Next::Done => window.finish(&answer(None, &words, &picture)),
                Next::Further(state) => window.read_page(&state),
                Next::Stay(why) => {
                    let parts = window.parts();
                    parts.address.setStringValue(&NSString::from_str(why));
                    parts.choose.setEnabled(true);
                }
            }
        });
        unsafe {
            self.parts()
                .view
                .takeSnapshotWithConfiguration_completionHandler(None, &ready);
        }
    }

    fn finish(&self, answer: &[u8]) {
        self.parts().window.orderOut(None);
        let written = self
            .ivars()
            .pipe
            .try_clone()
            .and_then(|pipe| std::fs::File::from(pipe).write_all(answer));
        match written {
            // This also ends the program, with 0.
            Ok(()) => NSApplication::sharedApplication(self.mtm()).terminate(None),
            Err(error) => fail(&error.to_string()),
        }
    }
}

fn fail(why: &str) -> ! {
    eprintln!("Cannot show Amazon: {why}");
    std::process::exit(1);
}

fn png(image: &NSImage) -> Option<Vec<u8>> {
    let bitmap =
        NSBitmapImageRep::initWithData(NSBitmapImageRep::alloc(), &*image.TIFFRepresentation()?)?;
    // SAFETY: no properties are given.
    let data = unsafe {
        bitmap.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
    }?;
    Some(data.to_vec())
}

/// Copying and pasting, also of passwords, works only through a menu that has them.
fn menu(mtm: MainThreadMarker) -> Retained<NSMenu> {
    let submenu = |items: &[(&str, objc2::runtime::Sel, &str)]| {
        let menu = NSMenu::new(mtm);
        for (title, action, key) in items {
            // SAFETY: standard actions that take the sender.
            unsafe {
                menu.addItemWithTitle_action_keyEquivalent(
                    &NSString::from_str(crate::i18n::tr(title)),
                    Some(*action),
                    &NSString::from_str(key),
                );
            }
        }
        menu
    };
    let main = NSMenu::new(mtm);
    for (title, menu) in [
        (
            "ThermalPrint",
            submenu(&[
                ("Close", sel!(performClose:), "w"),
                ("Quit", sel!(terminate:), "q"),
            ]),
        ),
        (
            "Edit",
            submenu(&[
                ("Undo", sel!(undo:), "z"),
                ("Cut", sel!(cut:), "x"),
                ("Copy", sel!(copy:), "c"),
                ("Paste", sel!(paste:), "v"),
                ("Select all", sel!(selectAll:), "a"),
            ]),
        ),
    ] {
        menu.setTitle(&NSString::from_str(crate::i18n::tr(title)));
        let item = NSMenuItem::new(mtm);
        item.setSubmenu(Some(&menu));
        main.addItem(&item);
    }
    main
}

pub fn run(site: &str) -> Result<()> {
    // The answer goes to standard output. Anything WebKit writes there goes to standard error
    // instead.
    let pipe = std::io::stdout().as_fd().try_clone_to_owned()?;
    // SAFETY: both are the open standard streams of this process.
    unsafe { dup2(2, 1) };
    let mtm = MainThreadMarker::new().context("not the main thread")?;
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    let window = Window::new(mtm, pipe, start_page(site));
    app.setDelegate(Some(ProtocolObject::from_ref(&*window)));
    app.run();
    Ok(())
}
