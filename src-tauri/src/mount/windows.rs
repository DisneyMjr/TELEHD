use percent_encoding::{percent_decode_str, utf8_percent_encode, NON_ALPHANUMERIC};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, VecDeque},
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom},
    net::TcpListener,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc, Arc, Mutex,
    },
    thread,
    time::{Duration, UNIX_EPOCH},
};
use tauri::Manager;
use tiny_http::{Header, Request, Response, Server, StatusCode};
use uuid::Uuid;

type Reply = (u16, Value);
type Jobs = (VecDeque<Value>, HashMap<String, mpsc::SyncSender<Reply>>);

#[derive(Default)]
struct Bridge {
    jobs: Mutex<Jobs>,
    stopped: AtomicBool,
    active: AtomicUsize,
}

impl Bridge {
    fn call(&self, operation: &str, path: &str, local: Option<&Path>, size: u64) -> Reply {
        let id = Uuid::new_v4().simple().to_string();
        let (sender, receiver) = mpsc::sync_channel(1);
        {
            let mut state = self.jobs.lock().unwrap();
            if self.stopped.load(Ordering::Acquire) {
                return (503, Value::Null);
            }
            state
                .0
                .push_back(json!({"id": id, "operation": operation, "path": path,
                "localPath": local, "size": size}));
            state.1.insert(id.clone(), sender);
        }
        let result = receiver
            .recv_timeout(Duration::from_secs(3600))
            .unwrap_or((503, Value::Null));
        let mut state = self.jobs.lock().unwrap();
        state.1.remove(&id);
        state
            .0
            .retain(|item| item["id"].as_str() != Some(id.as_str()));
        result
    }

    fn cancel(&self) {
        self.stopped.store(true, Ordering::Release);
        let mut state = self.jobs.lock().unwrap();
        state.0.clear();
        state.1.clear();
    }
}

struct Drive {
    letter: String,
    token: String,
    child: Child,
    bridge: Arc<Bridge>,
    log: PathBuf,
}

static DRIVE: Mutex<Option<Drive>> = Mutex::new(None);

#[link(name = "kernel32")]
extern "system" {
    fn GetLogicalDrives() -> u32;
}

fn letter_used(letter: &str) -> bool {
    let bit = letter.as_bytes()[0] - b'A';
    unsafe { GetLogicalDrives() & (1 << bit) != 0 }
}

fn locate_rclone(app: &tauri::AppHandle) -> Option<PathBuf> {
    let mut locations = Vec::new();
    locations.extend(app.path().resource_dir().ok());
    locations.extend(
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf)),
    );
    if let Some(path) = std::env::var_os("PATH") {
        locations.extend(std::env::split_paths(&path));
    }
    locations
        .into_iter()
        .filter(|p| p.is_absolute())
        .map(|p| p.join("rclone.exe"))
        .find(|p| p.is_file())
}

pub fn start(app: &tauri::AppHandle, letter: &str, channel_id: &str) -> Result<(), String> {
    if letter.len() != 1 || !matches!(letter.as_bytes()[0], b'D'..=b'Z') {
        return Err("Escolha uma letra entre D e Z.".into());
    }
    if channel_id.is_empty() || channel_id.len() > 40 {
        return Err("Canal indisponível.".into());
    }
    let mut drive = DRIVE.lock().map_err(|e| e.to_string())?;
    if drive.is_some() {
        return Err("Desmonte a unidade atual primeiro.".into());
    }
    if letter_used(letter) {
        return Err(format!("A unidade {letter}: já está ocupada."));
    }
    let rclone = locate_rclone(app)
        .ok_or("O rclone não foi encontrado. Atualize pelo instalador do TELEHD.")?;
    let root = app
        .path()
        .app_local_data_dir()
        .map_err(|e| e.to_string())?
        .join("windows-drive");
    let account = format!("{:x}", Sha256::digest(channel_id.as_bytes()));
    let cache = root.join(account);
    fs::create_dir_all(&cache).map_err(|e| e.to_string())?;
    let log = root.join("rclone.log");
    let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|e| e.to_string())?;
    let address = listener.local_addr().map_err(|e| e.to_string())?;
    let server = Server::from_listener(listener, None).map_err(|e| e.to_string())?;
    let token = Uuid::new_v4().simple().to_string();
    let child = Command::new(rclone)
        .creation_flags(0x08000000)
        .args([
            "mount",
            "telehd:",
            &format!("{letter}:"),
            "--config",
            "NUL",
            "--volname",
            "TELEHD",
            "--vfs-cache-mode",
            "writes",
            "--vfs-write-back",
            "0s",
            "--dir-cache-time",
            "2s",
            "--vfs-cache-poll-interval",
            "5s",
            "--timeout",
            "1h",
            "--cache-dir",
        ])
        .arg(&cache)
        .env("RCLONE_CONFIG_TELEHD_TYPE", "webdav")
        .env(
            "RCLONE_CONFIG_TELEHD_URL",
            format!("http://{address}/{token}/"),
        )
        .env("RCLONE_CONFIG_TELEHD_VENDOR", "other")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(File::create(&log).map_err(|e| e.to_string())?)
        .spawn()
        .map_err(|e| e.to_string())?;
    let bridge = Arc::new(Bridge::default());
    let service = Arc::clone(&bridge);
    let route_token = token.clone();
    thread::spawn(move || {
        while !service.stopped.load(Ordering::Acquire) {
            match server.recv_timeout(Duration::from_millis(250)) {
                Ok(Some(request)) => {
                    if service.active.fetch_add(1, Ordering::AcqRel) >= 16 {
                        service.active.fetch_sub(1, Ordering::AcqRel);
                        send(request, 503);
                        continue;
                    }
                    let worker = Arc::clone(&service);
                    let token = route_token.clone();
                    let root = root.clone();
                    thread::spawn(move || {
                        serve(request, &worker, &token, &root);
                        worker.active.fetch_sub(1, Ordering::AcqRel);
                    });
                }
                Ok(None) => {}
                Err(_) => break,
            }
        }
    });
    *drive = Some(Drive {
        letter: letter.to_owned(),
        token,
        child,
        bridge,
        log,
    });
    Ok(())
}

pub fn status() -> Result<Value, String> {
    let mut guard = DRIVE.lock().map_err(|e| e.to_string())?;
    let Some(drive) = guard.as_mut() else {
        return Ok(Value::Null);
    };
    if drive.child.try_wait().map_err(|e| e.to_string())?.is_some() {
        let drive = guard.take().unwrap();
        drive.bridge.cancel();
        let diagnostic = fs::read_to_string(&drive.log)
            .unwrap_or_default()
            .replace(&drive.token, "[local]");
        return Err(format!(
            "Não foi possível manter a unidade montada. Confira se o WinFsp está instalado. {}",
            diagnostic.lines().last().unwrap_or_default()
        ));
    }
    Ok(json!({"letter": drive.letter, "ready": letter_used(&drive.letter)}))
}

pub fn stop(force: bool) -> Result<(), String> {
    let mut guard = DRIVE.lock().map_err(|e| e.to_string())?;
    if !force
        && guard
            .as_ref()
            .is_some_and(|d| d.bridge.active.load(Ordering::Acquire) > 0)
    {
        return Err("Há uma operação em andamento. Aguarde terminar para desmontar.".into());
    }
    if let Some(drive) = guard.as_mut() {
        if drive.child.try_wait().map_err(|e| e.to_string())?.is_none() {
            drive.child.kill().map_err(|e| e.to_string())?;
            let _ = drive.child.wait();
        }
        drive.bridge.cancel();
        guard.take();
    }
    Ok(())
}

fn bridge() -> Option<Arc<Bridge>> {
    DRIVE.lock().ok()?.as_ref().map(|d| Arc::clone(&d.bridge))
}

pub fn next() -> Option<Value> {
    bridge()?.jobs.lock().ok()?.0.pop_front()
}

pub fn complete(id: String, status: u16, payload: Value) {
    if let Some(bridge) = bridge() {
        if let Some(sender) = bridge.jobs.lock().unwrap().1.remove(&id) {
            let _ = sender.send((status, payload));
        }
    }
}

#[derive(Deserialize)]
struct Entry {
    path: String,
    folder: bool,
    size: u64,
    modified: u64,
}

fn send(request: Request, status: u16) {
    let _ = request.respond(Response::empty(StatusCode(status)));
}

fn header<'a>(request: &'a Request, name: &'static str) -> Option<&'a str> {
    request
        .headers()
        .iter()
        .find(|h| h.field.equiv(name))
        .map(|h| h.value.as_str())
}

fn request_path(url: &str, token: &str) -> Option<String> {
    let prefix = format!("/{token}/");
    let raw = url
        .split('?')
        .next()?
        .strip_prefix(&prefix)?
        .trim_end_matches('/');
    if raw.is_empty() {
        return Some("/".into());
    }
    let parts = raw
        .split('/')
        .map(|piece| {
            let part = percent_decode_str(piece).decode_utf8().ok()?;
            if part.is_empty() || part == "." || part == ".." || part.contains(['/', '\\', '\0']) {
                return None;
            }
            Some(part.into_owned())
        })
        .collect::<Option<Vec<_>>>()?;
    Some(format!("/{}", parts.join("/")))
}

fn property(entry: Entry, token: &str) -> String {
    let encoded = entry
        .path
        .split('/')
        .map(|component| utf8_percent_encode(component, NON_ALPHANUMERIC).to_string())
        .collect::<Vec<_>>()
        .join("/");
    let slash = if entry.folder && !encoded.ends_with('/') {
        "/"
    } else {
        ""
    };
    let kind = if entry.folder { "<d:collection/>" } else { "" };
    let time = httpdate::fmt_http_date(
        UNIX_EPOCH + Duration::from_millis(entry.modified.min(253402300799000)),
    );
    format!("<d:response><d:href>/{token}{encoded}{slash}</d:href><d:propstat><d:prop><d:resourcetype>{kind}</d:resourcetype><d:getcontentlength>{}</d:getcontentlength><d:getlastmodified>{time}</d:getlastmodified></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>", entry.size)
}

fn byte_range(raw: &str, size: u64) -> Option<(u64, u64)> {
    let (start, end) = raw.strip_prefix("bytes=")?.split_once('-')?;
    if size == 0 {
        return None;
    }
    if start.is_empty() {
        let suffix: u64 = end.parse().ok()?;
        return (suffix != 0).then_some((size.saturating_sub(suffix), size - 1));
    }
    let start: u64 = start.parse().ok()?;
    let end = if end.is_empty() {
        size - 1
    } else {
        end.parse::<u64>().ok()?.min(size - 1)
    };
    (start <= end).then_some((start, end))
}

fn entry(result: Reply) -> Result<Entry, u16> {
    if result.0 != 200 {
        return Err(result.0);
    }
    serde_json::from_value(result.1).map_err(|_| 500)
}

fn serve(mut request: Request, bridge: &Bridge, token: &str, root: &Path) {
    let Some(path) = request_path(request.url(), token) else {
        send(request, 404);
        return;
    };
    match request.method().as_str() {
        "OPTIONS" => {
            let res = Response::empty(StatusCode(200))
                .with_header(Header::from_bytes("DAV", "1").unwrap())
                .with_header(
                    Header::from_bytes(
                        "Allow",
                        "OPTIONS, HEAD, GET, PROPFIND, MKCOL, PUT, MOVE, DELETE",
                    )
                    .unwrap(),
                );
            let _ = request.respond(res);
        }
        "PROPFIND" => {
            let operation = if header(&request, "Depth") == Some("0") {
                "stat"
            } else {
                "list"
            };
            let (status, value) = bridge.call(operation, &path, None, 0);
            if status != 200 {
                send(request, status);
                return;
            }
            let values = if value.is_array() {
                value
            } else {
                Value::Array(vec![value])
            };
            let Ok(entries) = serde_json::from_value::<Vec<Entry>>(values) else {
                send(request, 500);
                return;
            };
            let mut xml = String::from(
                "<?xml version=\"1.0\" encoding=\"utf-8\"?><d:multistatus xmlns:d=\"DAV:\">",
            );
            for entry in entries {
                xml.push_str(&property(entry, token));
            }
            xml.push_str("</d:multistatus>");
            let _ = request.respond(
                Response::from_string(xml)
                    .with_status_code(StatusCode(207))
                    .with_header(
                        Header::from_bytes("Content-Type", "application/xml; charset=utf-8")
                            .unwrap(),
                    ),
            );
        }
        "HEAD" | "GET" => {
            let data = match entry(bridge.call("stat", &path, None, 0)) {
                Ok(data) => data,
                Err(status) => {
                    send(request, status);
                    return;
                }
            };
            if data.folder {
                send(request, 405);
                return;
            }
            if request.method().as_str() == "HEAD" || data.size == 0 {
                let res = Response::new(
                    StatusCode(200),
                    vec![],
                    io::empty(),
                    usize::try_from(data.size).ok(),
                    None,
                );
                let _ = request.respond(res);
                return;
            }
            let parsed = header(&request, "Range").map(|range| byte_range(range, data.size));
            if parsed == Some(None) {
                send(request, 416);
                return;
            }
            let Ok(directory) = tempfile::tempdir_in(root) else {
                send(request, 507);
                return;
            };
            let file_path = directory.path().join("download");
            let (status, _) = bridge.call("get", &path, Some(&file_path), data.size);
            if status != 200 {
                send(request, status);
                return;
            }
            let Ok(mut reader) = File::open(file_path) else {
                send(request, 500);
                return;
            };
            if reader.metadata().map(|meta| meta.len()).ok() != Some(data.size) {
                send(request, 409);
                return;
            }
            let (start, end) = parsed.flatten().unwrap_or((0, data.size - 1));
            if reader.seek(SeekFrom::Start(start)).is_err() {
                send(request, 500);
                return;
            }
            let count = end - start + 1;
            let mut headers = vec![Header::from_bytes("Accept-Ranges", "bytes").unwrap()];
            if parsed.is_some() {
                headers.push(
                    Header::from_bytes(
                        "Content-Range",
                        format!("bytes {start}-{end}/{}", data.size),
                    )
                    .unwrap(),
                );
            }
            let res = Response::new(
                StatusCode(if parsed.is_some() { 206 } else { 200 }),
                headers,
                reader.take(count),
                usize::try_from(count).ok(),
                None,
            );
            let _ = request.respond(res);
        }
        "PUT" => {
            let Ok(mut file) = tempfile::NamedTempFile::new_in(root) else {
                send(request, 507);
                return;
            };
            let Ok(size) = io::copy(request.as_reader(), file.as_file_mut()) else {
                send(request, 507);
                return;
            };
            let (status, _) = bridge.call("put", &path, Some(file.path()), size);
            send(request, status);
        }
        "MKCOL" | "DELETE" => {
            let op = if request.method().as_str() == "MKCOL" {
                "mkdir"
            } else {
                "delete"
            };
            let (status, _) = bridge.call(op, &path, None, 0);
            send(request, status);
        }
        "MOVE" => {
            let dest = header(&request, "Destination").and_then(|input| {
                if input.starts_with('/') {
                    return request_path(input, token);
                }
                let url = url::Url::parse(input).ok()?;
                if url.host_str() != Some("127.0.0.1") {
                    return None;
                }
                request_path(url.path(), token)
            });
            let Some(dest) = dest else {
                send(request, 400);
                return;
            };
            let overwrite = u64::from(header(&request, "Overwrite") != Some("F"));
            let (status, _) = bridge.call("move", &path, Some(Path::new(&dest)), overwrite);
            send(request, status);
        }
        _ => send(request, 405),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_drive_serves_an_actual_rclone_webdav_client() {
        let rclone = Path::new(env!("CARGO_MANIFEST_DIR")).join("native-tools/rclone.exe");
        assert!(
            rclone.is_file(),
            "prepare the official rclone binary before this test"
        );
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let server = Server::from_listener(listener, None).unwrap();
        let bridge = Arc::new(Bridge::default());
        let scratch = tempfile::tempdir().unwrap();
        let root = scratch.path().to_path_buf();
        let worker = Arc::clone(&bridge);
        let server_thread = thread::spawn(move || {
            while !worker.stopped.load(Ordering::Acquire) {
                if let Some(request) = server.recv_timeout(Duration::from_millis(30)).unwrap() {
                    serve(request, &worker, "fixture-secret", &root);
                }
            }
        });
        let worker = Arc::clone(&bridge);
        let copied = Arc::new(AtomicBool::new(false));
        let copy_result = Arc::clone(&copied);
        let fixture_thread = thread::spawn(move || {
            let root = json!({"path":"/", "folder":true, "size":0, "modified":0});
            let file = json!({"path":"/café & teste.txt", "folder":false, "size":5, "modified":0});
            while !worker.stopped.load(Ordering::Acquire) {
                let job = worker.jobs.lock().unwrap().0.pop_front();
                let Some(job) = job else {
                    thread::sleep(Duration::from_millis(10));
                    continue;
                };
                let path = job["path"].as_str().unwrap();
                let result = match (job["operation"].as_str(), path) {
                    (Some("list"), "/") => (200, json!([root.clone(), file.clone()])),
                    (Some("stat"), "/") => (200, root.clone()),
                    (Some("stat" | "list"), "/café & teste.txt") => (200, file.clone()),
                    (Some("stat" | "list"), "/novo.txt") if copy_result.load(Ordering::Acquire) => {
                        (
                            200,
                            json!({"path":"/novo.txt", "folder":false, "size":14, "modified":0}),
                        )
                    }
                    (Some("get"), "/café & teste.txt") => {
                        fs::write(job["localPath"].as_str().unwrap(), b"abcde").unwrap();
                        (200, Value::Null)
                    }
                    (Some("put"), "/novo.txt") => {
                        let bytes = fs::read(job["localPath"].as_str().unwrap()).unwrap();
                        copy_result.store(bytes == b"upload fixture", Ordering::Release);
                        (201, Value::Null)
                    }
                    _ => (404, Value::Null),
                };
                if let Some(answer) = worker
                    .jobs
                    .lock()
                    .unwrap()
                    .1
                    .remove(job["id"].as_str().unwrap())
                {
                    let _ = answer.send(result);
                }
            }
        });
        let run = |args: &[&str]| {
            Command::new(&rclone)
                .args(args)
                .args([
                    "--config",
                    "NUL",
                    "--retries",
                    "1",
                    "--low-level-retries",
                    "1",
                    "--timeout",
                    "10s",
                ])
                .env("RCLONE_CONFIG_TELEHD_TYPE", "webdav")
                .env(
                    "RCLONE_CONFIG_TELEHD_URL",
                    format!("http://{address}/fixture-secret/"),
                )
                .env("RCLONE_CONFIG_TELEHD_VENDOR", "other")
                .output()
                .unwrap()
        };
        let incoming = scratch.path().join("incoming.txt");
        fs::write(&incoming, b"upload fixture").unwrap();
        let catalogue = run(&["lsf", "telehd:"]);
        let read = run(&[
            "cat",
            "telehd:café & teste.txt",
            "--offset",
            "1",
            "--count",
            "2",
        ]);
        let upload = run(&[
            "copyto",
            incoming.to_str().unwrap(),
            "telehd:novo.txt",
            "--ignore-times",
            "--ignore-checksum",
        ]);
        bridge.cancel();
        server_thread.join().unwrap();
        fixture_thread.join().unwrap();
        assert!(
            catalogue.status.success(),
            "{}",
            String::from_utf8_lossy(&catalogue.stderr)
        );
        assert!(String::from_utf8_lossy(&catalogue.stdout).contains("café & teste.txt"));
        assert!(
            read.status.success(),
            "{}",
            String::from_utf8_lossy(&read.stderr)
        );
        assert_eq!(read.stdout, b"bc");
        assert!(
            upload.status.success(),
            "{}",
            String::from_utf8_lossy(&upload.stderr)
        );
        assert!(copied.load(Ordering::Acquire));
    }
}
