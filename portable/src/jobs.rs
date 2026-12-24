use crate::random_token;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

const CAPTURE_HELPER: &str = include_str!("../../bridge/plus-capture");
const CSV_LIMIT: usize = 4 * 1024 * 1024;
const RESULT_LIMIT: usize = 64 * 1024 * 1024;

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Result<Self, String> {
        let p = std::env::temp_dir().join(format!("plustune-{}", random_token()?));
        let mut b = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            b.mode(0o700);
        }
        b.create(&p)
            .map_err(|e| format!("Could not create a private work directory: {e}"))?;
        Ok(Self(p))
    }
    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn create(path: &Path) -> Result<File, String> {
    let mut f = OpenOptions::new();
    f.read(true).write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        f.mode(0o600);
    }
    f.open(path).map_err(|e| e.to_string())
}
fn bounded_file(path: &Path, limit: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    File::open(path)
        .map_err(|e| e.to_string())?
        .take(limit as u64 + 1)
        .read_to_end(&mut out)
        .map_err(|e| e.to_string())?;
    if out.len() > limit {
        return Err("Local worker response exceeds the size limit.".into());
    }
    Ok(out)
}
fn diagnostic(path: &Path, fallback: &str) -> String {
    let s = bounded_file(path, 64 * 1024)
        .ok()
        .map(|b| {
            String::from_utf8_lossy(&b)
                .trim()
                .chars()
                .take(1200)
                .collect::<String>()
        })
        .unwrap_or_default();
    if s.is_empty() {
        fallback.into()
    } else {
        s
    }
}
fn wait_child(
    c: &mut Child,
    stop: &AtomicBool,
    deadline: Instant,
    signal: Option<&Path>,
) -> Result<ExitStatus, String> {
    loop {
        if let Some(status) = c.try_wait().map_err(|e| e.to_string())? {
            return Ok(status);
        }
        if stop.load(Ordering::Acquire) || Instant::now() >= deadline {
            // The telemetry bridge polls a dedicated private cancellation file and
            // cleans up its PROS child before exiting. Compute workers own no children.
            if let Some(p) = signal {
                let _ = create(p);
                let end = Instant::now() + Duration::from_secs(8);
                while Instant::now() < end {
                    if c.try_wait().ok().flatten().is_some() {
                        return Err("Capture canceled or timed out.".into());
                    }
                    thread::sleep(Duration::from_millis(50));
                }
            }
            let _ = c.kill();
            let _ = c.wait();
            return Err(if signal.is_some() {
                "Capture canceled or timed out."
            } else {
                "Tuning or fitting canceled or timed out."
            }
            .into());
        }
        thread::sleep(Duration::from_millis(25));
    }
}
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Compute,
    Capture,
}
struct Work {
    kind: Kind,
    stop: Arc<AtomicBool>,
}
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct CaptureStatus {
    active: bool,
    status: String,
    sample_count: usize,
    csv: Option<String>,
}
struct Inner {
    job: Option<Work>,
    capture: CaptureStatus,
}
pub struct Jobs(Mutex<Inner>);
impl Jobs {
    pub fn new() -> Arc<Self> {
        Arc::new(Self(Mutex::new(Inner {
            job: None,
            capture: CaptureStatus {
                active: false,
                status: "No active capture".into(),
                sample_count: 0,
                csv: None,
            },
        })))
    }
    fn acquire(&self, kind: Kind) -> Result<Arc<AtomicBool>, String> {
        let mut state = self.0.lock().map_err(|_| "Worker state unavailable.")?;
        if state.job.is_some() {
            return Err(
                "Another local operation is active. Cancel it or wait for completion.".into(),
            );
        }
        let stop = Arc::new(AtomicBool::new(false));
        state.job = Some(Work {
            kind,
            stop: Arc::clone(&stop),
        });
        if kind == Kind::Capture {
            state.capture = CaptureStatus {
                active: true,
                status: "Waiting for supervised robot trace…".into(),
                sample_count: 0,
                csv: None,
            };
        }
        Ok(stop)
    }
    fn release(&self, stop: &Arc<AtomicBool>) {
        let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if state
            .job
            .as_ref()
            .is_some_and(|w| Arc::ptr_eq(&w.stop, stop))
        {
            state.job = None;
        }
    }
    pub fn cancel(&self, capture: bool) {
        let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(w) = &state.job {
            if (capture && w.kind == Kind::Capture) || (!capture && w.kind == Kind::Compute) {
                w.stop.store(true, Ordering::Release);
                if capture {
                    state.capture.status = "Stopping capture…".into();
                }
            }
        }
    }
    pub fn cancel_all(&self) {
        if let Some(w) = &self.0.lock().unwrap_or_else(|e| e.into_inner()).job {
            w.stop.store(true, Ordering::Release);
        }
    }
    pub fn busy(&self) -> bool {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .job
            .is_some()
    }
    pub fn capture_status(&self) -> CaptureStatus {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .capture
            .clone()
    }
    pub fn compute(&self, fit: bool, body: &[u8]) -> Result<Vec<u8>, String> {
        let stop = self.acquire(Kind::Compute)?;
        let result = compute_impl(fit, body, &stop);
        self.release(&stop);
        result
    }
    pub fn capture_start(self: &Arc<Self>, r: CaptureRequest) -> Result<(), String> {
        r.validate()?;
        let stop = self.acquire(Kind::Capture)?;
        let s = Arc::clone(self);
        let stop2 = Arc::clone(&stop);
        if let Err(e) = thread::Builder::new()
            .name("telemetry-capture".into())
            .spawn(move || {
                let result = capture_impl(r, &stop2);
                let mut state = s.0.lock().unwrap_or_else(|e| e.into_inner());
                state.capture = match result {
                    Ok(csv) => CaptureStatus {
                        active: false,
                        status: "Capture complete. Fit the model or save the CSV.".into(),
                        sample_count: csv.lines().count().saturating_sub(1),
                        csv: Some(csv),
                    },
                    Err(e) => CaptureStatus {
                        active: false,
                        status: e,
                        sample_count: 0,
                        csv: None,
                    },
                };
                if state
                    .job
                    .as_ref()
                    .is_some_and(|w| Arc::ptr_eq(&w.stop, &stop2))
                {
                    state.job = None;
                }
            })
        {
            self.release(&stop);
            let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
            state.capture.active = false;
            state.capture.status = "Could not start capture.".into();
            return Err(e.to_string());
        }
        Ok(())
    }
}
fn compute_impl(fit: bool, body: &[u8], stop: &AtomicBool) -> Result<Vec<u8>, String> {
    let dir = Scratch::new()?;
    let ip = dir.file("request");
    let op = dir.file("result");
    let ep = dir.file("diagnostic");
    create(&ip)?.write_all(body).map_err(|e| e.to_string())?;
    let mut c = Command::new(std::env::current_exe().map_err(|e| e.to_string())?);
    c.arg(if fit {
        "--worker-identify"
    } else {
        "--worker-tune"
    })
    .stdin(File::open(&ip).map_err(|e| e.to_string())?)
    .stdout(create(&op)?)
    .stderr(create(&ep)?);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x08000000);
    }
    let mut child = c
        .spawn()
        .map_err(|e| format!("Could not launch local engine: {e}"))?;
    let status = wait_child(
        &mut child,
        stop,
        Instant::now() + Duration::from_secs(60),
        None,
    )?;
    if !status.success() {
        return Err(diagnostic(&ep, "The local engine rejected the request."));
    }
    let raw = bounded_file(&op, RESULT_LIMIT)?;
    if raw.is_empty() {
        return Err("The local engine returned no data.".into());
    }
    Ok(raw)
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CaptureRequest {
    #[serde(default)]
    port: String,
    #[serde(default)]
    pros_path: String,
}
impl CaptureRequest {
    fn validate(&self) -> Result<(), String> {
        if self.port.len() > 256
            || self.pros_path.len() > 4096
            || self.port.contains('\0')
            || self.pros_path.contains('\0')
        {
            return Err("Capture settings too long or invalid.".into());
        }
        if !self.pros_path.is_empty() {
            let p = Path::new(&self.pros_path);
            // This is a user-configured PROS executable, not a generic shell runner.
            if !p.is_absolute()
                || !matches!(
                    p.file_name()
                        .and_then(|s| s.to_str())
                        .map(|s| s.to_ascii_lowercase())
                        .as_deref(),
                    Some("pros" | "prosv5" | "pros.exe" | "prosv5.exe")
                )
            {
                return Err(
                    "Choose the absolute path of the installed PROS CLI (pros or pros.exe).".into(),
                );
            }
        }
        Ok(())
    }
}
fn python_candidates() -> Vec<(String, Vec<String>)> {
    #[cfg(windows)]
    {
        vec![
            ("py.exe".into(), vec!["-3".into()]),
            ("python3.exe".into(), vec![]),
            ("python.exe".into(), vec![]),
        ]
    }
    #[cfg(not(windows))]
    {
        let mut v = vec![("python3".into(), vec![])];
        if cfg!(target_os = "macos") {
            v.extend([
                ("/opt/homebrew/bin/python3".into(), vec![]),
                ("/usr/bin/python3".into(), vec![]),
            ]);
        }
        v
    }
}
fn capture_impl(req: CaptureRequest, stop: &AtomicBool) -> Result<String, String> {
    let dir = Scratch::new()?;
    let script = dir.file("capture.py");
    let output = dir.file("trace.csv");
    let cancel = dir.file("cancel");
    let diag = dir.file("diagnostic");
    create(&script)?
        .write_all(CAPTURE_HELPER.as_bytes())
        .map_err(|e| e.to_string())?;
    let mut child = None;
    for (python, prefix) in python_candidates() {
        let mut c = Command::new(python);
        c.args(prefix)
            .arg(&script)
            .arg("--out")
            .arg(&output)
            .arg("--cancel-file")
            .arg(&cancel)
            .arg("--timeout")
            .arg("100");
        if !req.port.is_empty() {
            c.arg("--port").arg(&req.port);
        }
        if !req.pros_path.is_empty() {
            c.arg("--pros").arg(&req.pros_path);
        }
        // PROS opens a terminal backend itself; Python allocates a PTY/console on
        // the supported platform. No keyboard/motor commands are sent here.
        c.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(File::create(&diag).map_err(|e| e.to_string())?);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x08000000);
        }
        match c.spawn() {
            Ok(p) => {
                child = Some(p);
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    let mut c = child
        .ok_or("Python 3 is required for wired capture. You can still import CSV without it.")?;
    let status = wait_child(
        &mut c,
        stop,
        Instant::now() + Duration::from_secs(115),
        Some(&cancel),
    )?;
    if stop.load(Ordering::Acquire) {
        return Err("Capture canceled.".into());
    }
    if !status.success() {
        return Err(diagnostic(
            &diag,
            "Wired telemetry capture failed. Check that Python and PROS are installed.",
        ));
    }
    let csv = String::from_utf8(bounded_file(&output, CSV_LIMIT)?)
        .map_err(|_| "The capture was not UTF-8 data.")?;
    if csv.lines().next() != Some("time,position,output") || csv.lines().count() < 31 {
        return Err("Incomplete capture. No data will be used.".into());
    }
    Ok(csv)
}
