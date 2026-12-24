//! PlusTune's native portable launcher. The browser is local presentation only;
//! the bundled Rust/C++ engine and all data processing stay on this computer.
mod http;
#[path = "../../engine/src/identify.rs"]
mod identify;
mod jobs;
use std::{
    io::{self, Read, Write},
    sync::atomic::{AtomicBool, Ordering},
};

static INTERRUPTED: AtomicBool = AtomicBool::new(false);
pub fn interrupted() -> bool {
    INTERRUPTED.load(Ordering::Acquire)
}
#[cfg(unix)]
fn register_shutdown() {
    extern "C" fn on_signal(_: i32) {
        INTERRUPTED.store(true, Ordering::Release);
    }
    extern "C" {
        fn signal(sig: i32, handler: extern "C" fn(i32)) -> usize;
    }
    // SIGINT and SIGTERM on supported POSIX targets.
    unsafe {
        signal(2, on_signal);
        signal(15, on_signal);
    }
}
#[cfg(windows)]
fn register_shutdown() {
    extern "system" fn on_control(event: u32) -> i32 {
        if event == 0 || event == 1 {
            INTERRUPTED.store(true, Ordering::Release);
            1
        } else {
            0
        }
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn SetConsoleCtrlHandler(handler: Option<extern "system" fn(u32) -> i32>, add: i32) -> i32;
    }
    unsafe {
        SetConsoleCtrlHandler(Some(on_control), 1);
    }
}
pub(crate) fn random_token() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    #[cfg(unix)]
    {
        std::fs::File::open("/dev/urandom")
            .and_then(|mut f| f.read_exact(&mut bytes))
            .map_err(|e| format!("OS entropy unavailable: {e}"))?;
    }
    #[cfg(windows)]
    {
        #[link(name = "bcrypt")]
        extern "system" {
            fn BCryptGenRandom(h: *mut std::ffi::c_void, buf: *mut u8, n: u32, flags: u32) -> i32;
        }
        let rc = unsafe {
            BCryptGenRandom(
                std::ptr::null_mut(),
                bytes.as_mut_ptr(),
                bytes.len() as u32,
                2,
            )
        };
        if rc < 0 {
            return Err("Windows system entropy unavailable.".into());
        }
    }
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}
fn worker(fit: bool) -> Result<(), String> {
    let limit = if fit { 4 * 1024 * 1024 } else { 64 * 1024 };
    let mut buf = Vec::new();
    io::stdin()
        .take(limit + 1)
        .read_to_end(&mut buf)
        .map_err(|e| e.to_string())?;
    if buf.len() as u64 > limit {
        return Err("Input exceeds the safe limit.".into());
    }
    let stdout = io::stdout();
    let mut out = stdout.lock();
    if fit {
        let csv = std::str::from_utf8(&buf).map_err(|_| "Expected UTF-8 CSV")?;
        serde_json::to_writer(&mut out, &identify::identify(csv)?).map_err(|e| e.to_string())?;
    } else {
        let req =
            serde_json::from_slice(&buf).map_err(|e| format!("Invalid tuning request: {e}"))?;
        serde_json::to_writer(&mut out, &plus_tune::optimizer::tune(&req)?)
            .map_err(|e| e.to_string())?;
    }
    writeln!(out).map_err(|e| e.to_string())
}
#[cfg(windows)]
fn open_browser(url: &str) -> Result<(), String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    fn wide(s: &str) -> Vec<u16> {
        OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }
    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            hwnd: *mut std::ffi::c_void,
            op: *const u16,
            file: *const u16,
            params: *const u16,
            dir: *const u16,
            show: i32,
        ) -> isize;
    }
    let op = wide("open");
    let address = wide(url);
    let rc = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            op.as_ptr(),
            address.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
        )
    };
    if rc <= 32 {
        Err("Could not open the default browser.".into())
    } else {
        Ok(())
    }
}
#[cfg(not(windows))]
fn open_browser(url: &str) -> Result<(), String> {
    let program = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let mut c = std::process::Command::new(program)
        .arg(url)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    std::thread::spawn(move || {
        let _ = c.wait();
    });
    Ok(())
}
fn run() -> Result<(), String> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [] => launch(true),
        [a] if a == "--serve" => launch(false),
        [a] if a == "--worker-tune" => worker(false),
        [a] if a == "--worker-identify" => worker(true),
        [a] if a == "--self-test" => self_test(),
        [a] if a == "--version" || a == "-V" => {
            println!("PlusTune {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        [a] if a == "--help" || a == "-h" => {
            println!("PlusTune {} local tuning workbench\nUsage: plustune [--serve | --self-test]\n--serve prints a local session URL without opening a browser.\nClose the workbench with Quit or Ctrl-C in the launcher terminal.",env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        _ => Err("Usage: plustune [--serve | --self-test]".into()),
    }
}
fn launch(browser: bool) -> Result<(), String> {
    register_shutdown();
    let s = http::Server::new()?;
    let url = s.url();
    println!("{url}");
    io::stdout().flush().map_err(|e| e.to_string())?;
    if browser {
        if let Err(e) = open_browser(&url) {
            eprintln!("{e} Open the local session URL printed above.");
        }
    }
    s.run()
}
fn self_test() -> Result<(), String> {
    let req=serde_json::from_str(r#"{"mode":"motionSetpoint","targets":[12,24,-48],"maxVelocity":60,"timeConstant":0.2,"deadzone":5,"dt":0.01,"maxOutput":80,"duration":4,"initial":{"kp":8,"ki":0,"kd":4},"budget":60}"#).map_err(|e|e.to_string())?;
    let r = serde_json::to_value(plus_tune::optimizer::tune(&req)?).map_err(|e| e.to_string())?;
    if r["knots"].as_array().map(|a| a.len()) != Some(3)
        || r["score"]
            .as_f64()
            .zip(r["baselineScore"].as_f64())
            .is_none_or(|(a, b)| a >= b)
    {
        return Err("Local engine self-test failed.".into());
    }
    let fit = identify::identify(include_str!("../../bridge/synthetic-step.csv"))?;
    if fit.fit_r2 < 0.95 {
        return Err("Identification fixture failed.".into());
    }
    let s = http::Server::new()?;
    let url = s.url();
    let (origin, token) = url.split_once("/#").ok_or("Invalid session URL")?;
    let host = origin.trim_start_matches("http://");
    let s2 = std::sync::Arc::clone(&s);
    let server = std::thread::spawn(move || s2.run());
    fn call(host: &str, header: &str) -> Result<Vec<u8>, String> {
        let mut c = std::net::TcpStream::connect(host).map_err(|e| e.to_string())?;
        c.set_read_timeout(Some(std::time::Duration::from_secs(10)))
            .map_err(|e| e.to_string())?;
        c.write_all(header.as_bytes()).map_err(|e| e.to_string())?;
        let mut b = Vec::new();
        c.read_to_end(&mut b).map_err(|e| e.to_string())?;
        Ok(b)
    }
    let check = (|| {
        for (header,code) in [
            (format!("GET / HTTP/1.1\r\nHost: {host}\r\n\r\n"),"200"),
            (format!("GET /api/capture/status HTTP/1.1\r\nHost: {host}\r\n\r\n"),"403"),
            (format!("GET /api/capture/status HTTP/1.1\r\nHost: attacker.invalid\r\nX-PlusTune-Token: {token}\r\n\r\n"),"403"),
            (format!("GET /api/capture/status HTTP/1.1\r\nHost: {host}\r\nOrigin: https://attacker.invalid\r\nX-PlusTune-Token: {token}\r\n\r\n"),"403"),
            (format!("POST /api/tune HTTP/1.1\r\nHost: {host}\r\nOrigin: {origin}\r\nX-PlusTune-Token: {token}\r\nContent-Length: 65537\r\n\r\n"),"413"),
            (format!("GET /api/capture/status HTTP/1.1\r\nHost: {host}\r\nOrigin: {origin}\r\nX-PlusTune-Token: {token}\r\n\r\n"),"200"),
        ]{
            let b=call(host,&header)?;
            if !b.starts_with(format!("HTTP/1.1 {code} ").as_bytes()){return Err("Local HTTP authorization self-test failed.".into());}
        }
        Ok::<(), String>(())
    })();
    let _=call(host,&format!("POST /api/shutdown HTTP/1.1\r\nHost: {host}\r\nX-PlusTune-Token: {token}\r\nContent-Length: 0\r\n\r\n"));
    server.join().map_err(|_| "Test server thread failed.")??;
    check?;
    println!("PlusTune self-test passed: Rust/C++ tuning, CSV fit, loopback authorization and request bounds.");
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(2);
    }
}
