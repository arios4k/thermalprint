//! Opens the Amazon window for real with made-up pages and checks what it gives back.
#![cfg(any(target_os = "linux", target_os = "macos", windows))]
use base64::Engine as _;
use std::{
    io::{Read, Write},
    net::TcpListener,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const TEXT: &str = "MADE-UP-RETURN-DxR4tKq2RRMA-114-5551234-7654321";
const PRODUCT: &str = "Wireless Noise Cancelling Headphones, Over-Ear, Black";
const PDF: &[u8] = b"%PDF-1.4 made-up label";

/// A code far down the page, inside a panel that scrolls on its own.
fn long_page() -> String {
    let code = qrcode::QrCode::new(TEXT).unwrap();
    let side = (code.width() as u32 + 8) * 5;
    let image = image::GrayImage::from_fn(side, side, |x, y| {
        let (x, y) = ((x / 5) as usize, (y / 5) as usize);
        let inside = 4..code.width() + 4;
        let dark = inside.contains(&x)
            && inside.contains(&y)
            && code[(x - 4, y - 4)] == qrcode::Color::Dark;
        image::Luma([if dark { 0 } else { 255 }])
    });
    let mut png = std::io::Cursor::new(Vec::new());
    image.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let png = base64::engine::general_purpose::STANDARD.encode(png.into_inner());
    format!(
        r#"<!doctype html><meta charset="utf-8"><title>Return</title><h1>Your returns</h1>
        <div style="height:2600px">Orders</div>
        <div style="height:420px;overflow-y:auto;border:1px solid"><div style="height:1700px">Steps</div>
        <div><img src="/images/I/photo.png" width="90" height="90" alt="">
        <span>{PRODUCT}</span></div>
        <img src="data:image/png;base64,{png}" width="{side}" height="{side}">
        <p>RMA: DxR4tKq2RRMA</p><div style="height:900px"></div></div>
        <div style="height:1500px">Help</div>"#
    )
}

/// Serve `body` as the answer to everything and give the window's own answer.
fn open(kind: &'static str, body: Vec<u8>) -> Option<Vec<u8>> {
    // Released builds have no test page: they would open the real Amazon.
    if !cfg!(debug_assertions) {
        return None;
    }
    if !thermalprint::amazon_window::available() {
        eprintln!("This computer has no web view");
        return None;
    }
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/return", server.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in server.incoming() {
            let (mut stream, body) = (stream.unwrap(), body.clone());
            std::thread::spawn(move || {
                let mut request = [0; 8192];
                let length = stream.read(&mut request).unwrap_or(0);
                let page = request[..length].starts_with(b"GET /return ");
                let (status, body) = if page {
                    ("200 OK", &body[..])
                } else {
                    ("404 Not Found", &b""[..])
                };
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(&[head.as_bytes(), body].concat());
            });
        }
    });
    let home = tempfile::tempdir().unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_thermalprint"));
    if cfg!(target_os = "linux") {
        // Its sign-in and downloads, away from this person's own.
        command.env("HOME", home.path());
        for name in ["XDG_DATA_HOME", "XDG_CONFIG_HOME", "XDG_CACHE_HOME"] {
            command.env_remove(name);
        }
    }
    let mut window = command
        .args(["--amazon-window", "amazon.com"])
        .env("THERMALPRINT_AMAZON_TEST", address)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut output = window.stdout.take().unwrap();
    let answer = std::thread::spawn(move || {
        let mut answer = Vec::new();
        output.read_to_end(&mut answer).map(|_| answer)
    });
    let start = Instant::now();
    let status = loop {
        if let Some(status) = window.try_wait().unwrap() {
            break status;
        }
        if start.elapsed() > Duration::from_secs(90) {
            window.kill().unwrap();
            let mut steps = String::new();
            let _ = window.stderr.take().unwrap().read_to_string(&mut steps);
            panic!("the window did not finish: {steps}");
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    if !status.success() {
        let mut errors = String::new();
        let _ = window.stderr.take().unwrap().read_to_string(&mut errors);
        if errors.contains("no display") {
            eprintln!("This computer has no display");
            return None;
        }
        panic!("{status}: {errors}");
    }
    let answer = answer.join().unwrap().unwrap();
    // The label was saved in the folder that is about to go.
    if let Some(path) = answer.strip_prefix(b"file:") {
        let path = std::path::PathBuf::from(String::from_utf8(path.to_vec()).unwrap());
        assert_eq!(path.extension().unwrap(), "pdf");
        let label = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        return Some(label);
    }
    Some(answer)
}

#[test]
fn a_code_far_down_the_page_is_found_with_its_product() {
    let Some(answer) = open("text/html", long_page().into_bytes()) else {
        return;
    };
    let end = answer.iter().position(|byte| *byte == b'\n').unwrap();
    let words = std::str::from_utf8(&answer[..end]).unwrap();
    assert!(words.starts_with('{') && words.contains(PRODUCT), "{words}");
    assert!(words.contains("DxR4tKq2RRMA"));
    let picture = image::load_from_memory(&answer[end + 1..]).unwrap();
    let copy = thermalprint::qr_reader::read(&picture.to_rgb8()).unwrap();
    assert_eq!(copy.text, TEXT);
}

#[test]
fn a_pdf_label_is_saved_unchanged() {
    if let Some(label) = open("application/pdf", PDF.to_vec()) {
        assert_eq!(label, PDF);
    }
}
