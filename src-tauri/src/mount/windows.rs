use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    ffi::c_void,
    fs::{self, File, OpenOptions},
    io,
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc, Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};
use tauri::Manager;
use uuid::Uuid;

type Reply = (u16, Value);
type Jobs = (VecDeque<Value>, HashMap<String, mpsc::SyncSender<Reply>>);
type Download = unsafe extern "C" fn(*mut c_void, *const u8, u32, *mut u16, u32) -> i32;

extern "C" {
    fn telehd_cloud_open(
        root: *const u16,
        letter: *const u16,
        download: Download,
        context: *mut c_void,
        result: *mut usize,
    ) -> i32;
    fn telehd_cloud_close(handle: usize);
    fn telehd_cloud_create(
        parent: *const u16,
        name: *const u16,
        identity: *const u8,
        length: u32,
        size: i64,
        modified: u64,
    ) -> i32;
    fn telehd_cloud_inspect(path: *const u16, identity: *mut u8, length: *mut u32) -> i32;
    fn telehd_cloud_remove(path: *const u16, identity: *const u8, length: u32) -> i32;
    fn telehd_cloud_mark(
        file: *mut c_void,
        identity: *const u8,
        length: u32,
        placeholder: bool,
    ) -> i32;
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Entry {
    id: String,
    path: String,
    folder: bool,
    size: u64,
    modified: u64,
}

#[derive(Default)]
struct Bridge {
    jobs: Mutex<Jobs>,
    catalog: Mutex<Option<Vec<Entry>>>,
    error: Mutex<Option<String>>,
    stopped: AtomicBool,
    active: AtomicUsize,
    stage: Option<tempfile::TempDir>,
}

struct Active<'a>(&'a AtomicUsize);

impl Drop for Active<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

impl Bridge {
    fn call(
        &self,
        operation: &str,
        path: &str,
        local: Option<&Path>,
        size: u64,
        file_id: Option<&str>,
    ) -> Reply {
        let id = Uuid::new_v4().simple().to_string();
        let (sender, receiver) = mpsc::sync_channel(1);
        {
            let mut state = self.jobs.lock().unwrap();
            if self.stopped.load(Ordering::Acquire) {
                return (503, Value::Null);
            }
            self.active.fetch_add(1, Ordering::AcqRel);
            state
                .0
                .push_back(json!({"id": id, "operation": operation, "path": path,
                "localPath": local, "size": size, "fileId": file_id}));
            state.1.insert(id.clone(), sender);
        }
        let _active = Active(&self.active);
        let result = receiver
            .recv_timeout(Duration::from_secs(3700))
            .unwrap_or((503, Value::Null));
        let mut state = self.jobs.lock().unwrap();
        state.1.remove(&id);
        state
            .0
            .retain(|item| item["id"].as_str() != Some(id.as_str()));
        result
    }

    fn cancel(&self, force: bool) -> bool {
        let mut state = self.jobs.lock().unwrap();
        if !force && self.active.load(Ordering::Acquire) != 0 {
            return false;
        }
        self.stopped.store(true, Ordering::Release);
        state.0.clear();
        state.1.clear();
        true
    }

    fn stage_path(&self) -> PathBuf {
        self.stage
            .as_ref()
            .unwrap()
            .path()
            .join(Uuid::new_v4().simple().to_string())
    }
}

struct Drive {
    letter: String,
    handle: usize,
    bridge: Arc<Bridge>,
    worker: thread::JoinHandle<()>,
}

static DRIVE: Mutex<Option<Drive>> = Mutex::new(None);

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

fn identity(entry: &Entry) -> Option<Vec<u8>> {
    let data = serde_json::to_vec(&(&entry.path, &entry.id, entry.size, entry.modified)).ok()?;
    (data.len() <= 4096).then_some(data)
}

unsafe extern "C" fn download(
    context: *mut c_void,
    identity: *const u8,
    length: u32,
    output: *mut u16,
    capacity: u32,
) -> i32 {
    if context.is_null() || identity.is_null() || length > 4096 {
        return 0;
    }
    let bridge = &*context.cast::<Bridge>();
    let bytes = std::slice::from_raw_parts(identity, length as usize);
    let Ok((path, id, size, _)) = serde_json::from_slice::<(String, String, u64, u64)>(bytes)
    else {
        return 0;
    };
    if bridge.active.load(Ordering::Acquire) > 16 {
        return 0;
    }
    let staging = bridge.stage_path();
    let encoded = wide(&staging);
    if encoded.len() > capacity as usize {
        return 0;
    }
    let (status, _) = bridge.call("get", &path, Some(&staging), size, Some(&id));
    if status != 200 {
        let _ = fs::remove_file(&staging);
        return 0;
    }
    std::ptr::copy_nonoverlapping(encoded.as_ptr(), output, encoded.len());
    1
}

pub fn start(app: &tauri::AppHandle, letter: &str, channel: &str) -> Result<(), String> {
    if letter.len() != 1 || !matches!(letter.as_bytes()[0], b'D'..=b'Z') {
        return Err("Escolha uma letra entre D e Z.".into());
    }
    if channel.is_empty() || channel.len() > 40 {
        return Err("Canal indisponível.".into());
    }
    let mut drive = DRIVE.lock().map_err(|e| e.to_string())?;
    if drive.is_some() {
        return Err("Desmonte a unidade atual primeiro.".into());
    }
    let base = app
        .path()
        .app_local_data_dir()
        .map_err(|e| e.to_string())?
        .join("unidade-nativa")
        .join(format!("{:x}", Sha256::digest(channel.as_bytes())));
    let root = base.join("arquivos");
    fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    for path in [&base, &root] {
        if fs::symlink_metadata(path)
            .map_err(|e| e.to_string())?
            .file_attributes()
            & 0x400
            != 0
        {
            return Err("A pasta da unidade foi redirecionada.".into());
        }
    }
    let stage = tempfile::tempdir_in(&base).map_err(|e| e.to_string())?;
    let bridge = Arc::new(Bridge {
        stage: Some(stage),
        ..Bridge::default()
    });
    let mut handle = 0;
    let result = unsafe {
        telehd_cloud_open(
            wide(&root).as_ptr(),
            wide(Path::new(&format!("{letter}:"))).as_ptr(),
            download,
            Arc::as_ptr(&bridge).cast_mut().cast(),
            &mut handle,
        )
    };
    if result < 0 {
        return Err(match result as u32 {
            0x80070055 => format!("A unidade {letter}: já está ocupada."),
            0x80070005 => "O Windows negou acesso à pasta da unidade TELEHD.".into(),
            _ => format!(
                "O Windows não conseguiu montar a unidade {letter}: (0x{:08X}).",
                result as u32
            ),
        });
    }
    let service = Arc::clone(&bridge);
    let worker = thread::spawn(move || synchronize(&root, &service));
    *drive = Some(Drive {
        letter: letter.into(),
        handle,
        bridge,
        worker,
    });
    Ok(())
}

pub fn status() -> Result<Value, String> {
    let drive = DRIVE.lock().map_err(|e| e.to_string())?;
    let Some(drive) = drive.as_ref() else {
        return Ok(Value::Null);
    };
    let warning = drive.bridge.error.lock().unwrap().clone();
    Ok(json!({"letter": drive.letter, "ready": true, "warning": warning}))
}

pub fn stop(force: bool) -> Result<(), String> {
    let mut guard = DRIVE.lock().map_err(|e| e.to_string())?;
    if guard
        .as_ref()
        .is_some_and(|drive| !drive.bridge.cancel(force))
    {
        return Err("Há uma transferência em andamento. Aguarde para desmontar.".into());
    }
    if let Some(drive) = guard.take() {
        let _ = drive.worker.join();
        unsafe { telehd_cloud_close(drive.handle) };
    }
    Ok(())
}

fn bridge() -> Option<Arc<Bridge>> {
    DRIVE.lock().ok()?.as_ref().map(|d| Arc::clone(&d.bridge))
}

pub fn catalog(entries: Vec<Entry>) {
    if let Some(bridge) = bridge() {
        *bridge.catalog.lock().unwrap() = Some(entries);
    }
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

fn relative(path: &str) -> Option<PathBuf> {
    let mut output = PathBuf::new();
    for part in path.strip_prefix('/')?.split('/') {
        if part.is_empty()
            || part == "."
            || part == ".."
            || part.ends_with(['.', ' '])
            || part
                .chars()
                .any(|character| character < ' ' || "<>:\"/\\|?*".contains(character))
        {
            return None;
        }
        let base = part.split('.').next()?.to_uppercase();
        if matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            || ["COM", "LPT"].iter().any(|prefix| {
                base.strip_prefix(*prefix).is_some_and(|suffix| {
                    matches!(
                        suffix,
                        "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                    )
                })
            })
        {
            return None;
        }
        output.push(part);
    }
    Some(output)
}

fn key(path: &Path) -> String {
    path.to_string_lossy().to_uppercase()
}

fn inspect(path: &Path) -> (i32, Vec<u8>) {
    let mut bytes = vec![0; 4096];
    let mut length = bytes.len() as u32;
    let state =
        unsafe { telehd_cloud_inspect(wide(path).as_ptr(), bytes.as_mut_ptr(), &mut length) };
    bytes.truncate(length as usize);
    (state, bytes)
}

fn create(path: &Path, entry: &Entry, bytes: &[u8]) -> bool {
    let name = wide(Path::new(path.file_name().unwrap()));
    let parent = wide(path.parent().unwrap());
    unsafe {
        telehd_cloud_create(
            parent.as_ptr(),
            name.as_ptr(),
            bytes.as_ptr(),
            bytes.len() as u32,
            entry.size.min(i64::MAX as u64) as i64,
            entry.modified.min(253402300799000),
        ) >= 0
    }
}

fn safe_directories(root: &Path, relative: &Path) -> io::Result<()> {
    let mut current = root.to_owned();
    for part in relative {
        current.push(part);
        match fs::create_dir(&current) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                let item = fs::symlink_metadata(&current)?;
                if !item.is_dir() || item.file_attributes() & 0x400 != 0 {
                    return Err(error);
                }
            }
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

fn synchronize(root: &Path, bridge: &Bridge) {
    let mut remote = HashMap::new();
    let mut ready = false;
    let mut pending = HashMap::new();
    let history = root.with_file_name("pastas-sincronizadas.json");
    let mut managed: HashSet<String> = fs::read(&history)
        .ok()
        .and_then(|data| serde_json::from_slice(&data).ok())
        .unwrap_or_default();
    while !bridge.stopped.load(Ordering::Acquire) {
        let previous_count = managed.len();
        let entries = bridge.catalog.lock().unwrap().take();
        if let Some(entries) = entries {
            remote = entries
                .into_iter()
                .filter_map(|entry| {
                    let path = relative(&entry.path)?;
                    Some((key(&path), (path, entry)))
                })
                .collect();
            for (path, entry) in remote.values() {
                let parent = if entry.folder {
                    Some(path.as_path())
                } else {
                    path.parent()
                };
                if let Some(parent) = parent {
                    managed.extend(
                        parent
                            .ancestors()
                            .filter(|p| !p.as_os_str().is_empty())
                            .map(key),
                    );
                }
            }
            ready = true;
        }
        if ready {
            let mut warning = None;
            for (path, entry) in remote.values() {
                if bridge.stopped.load(Ordering::Acquire) {
                    return;
                }
                let parent = if entry.folder {
                    path
                } else {
                    path.parent().unwrap()
                };
                if safe_directories(root, parent).is_err() {
                    warning = Some("Alguns caminhos do Telegram não puderam ser exibidos.".into());
                    continue;
                }
                if entry.folder {
                    continue;
                }
                let full = root.join(path);
                let Some(bytes) = identity(entry) else {
                    continue;
                };
                if full.symlink_metadata().is_err() && !create(&full, entry, &bytes) {
                    warning = Some("Alguns arquivos do Telegram não puderam ser exibidos.".into());
                }
            }
            scan(
                root,
                bridge,
                &mut remote,
                &mut pending,
                &mut managed,
                &mut warning,
            );
            pending.retain(|path, _| path.exists());
            if previous_count != managed.len() {
                let saved = serde_json::to_vec(&managed).ok().is_some_and(|data| {
                    let temporary = history.with_extension("tmp");
                    fs::write(&temporary, data)
                        .and_then(|()| fs::rename(temporary, &history))
                        .is_ok()
                });
                if !saved {
                    warning = Some("O histórico de pastas da unidade não pôde ser salvo.".into());
                }
            }
            *bridge.error.lock().unwrap() = warning;
        }
        thread::park_timeout(Duration::from_secs(2));
    }
}

type Remote = HashMap<String, (PathBuf, Entry)>;
type Pending = HashMap<PathBuf, (u64, u64, Instant)>;

fn scan(
    root: &Path,
    bridge: &Bridge,
    remote: &mut Remote,
    pending: &mut Pending,
    managed: &mut HashSet<String>,
    warning: &mut Option<String>,
) {
    let mut folders = vec![root.to_owned()];
    while let Some(directory) = folders.pop() {
        let Ok(items) = fs::read_dir(directory) else {
            continue;
        };
        for item in items.flatten() {
            if bridge.stopped.load(Ordering::Acquire) {
                return;
            }
            let full = item.path();
            let path = full.strip_prefix(root).unwrap();
            let logical = format!("/{}", path.to_string_lossy().replace('\\', "/"));
            if relative(&logical).is_none() {
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(&full) else {
                continue;
            };
            let lookup = key(path);
            if meta.is_dir() {
                if meta.file_attributes() & 0x400 != 0 {
                    continue;
                }
                if !remote.contains_key(&lookup) {
                    if managed.contains(&lookup) {
                        // A removed cloud folder must never be recreated by a scan.
                        // An ordinary local directory can only be removed when empty.
                        if fs::remove_dir(&full).is_ok() {
                            managed.remove(&lookup);
                            continue;
                        }
                        folders.push(full);
                        continue;
                    }
                    let (status, payload) = bridge.call("mkdir", &logical, None, 0, None);
                    match serde_json::from_value::<Entry>(payload)
                        .ok()
                        .filter(|_| status == 201)
                    {
                        Some(entry) => {
                            managed.insert(lookup.clone());
                            remote.insert(lookup, (path.to_owned(), entry));
                        }
                        None => {
                            *warning = Some("Uma pasta local ainda não foi sincronizada.".into());
                            continue;
                        }
                    }
                }
                folders.push(full);
                continue;
            }
            let (state, previous) = inspect(&full);
            if state < 0 {
                continue;
            }
            if state == 1 {
                let expected = remote.get(&lookup).and_then(|(_, entry)| identity(entry));
                if expected.as_deref() != Some(&previous) && !previous.is_empty() {
                    let removed = unsafe {
                        telehd_cloud_remove(
                            wide(&full).as_ptr(),
                            previous.as_ptr(),
                            previous.len() as u32,
                        )
                    };
                    if removed >= 0 {
                        if let Some((_, entry)) = remote.get(&lookup) {
                            if let Some(data) = expected {
                                create(&full, entry, &data);
                            }
                        }
                    }
                }
                continue;
            }
            let version = (meta.len(), meta.last_write_time());
            let retry = pending
                .entry(full.clone())
                .or_insert_with(|| (version.0, version.1, Instant::now()));
            if (retry.0, retry.1) != version {
                *retry = (version.0, version.1, Instant::now());
                continue;
            }
            if Instant::now().saturating_duration_since(retry.2) < Duration::from_secs(2) {
                continue;
            }
            if meta.len() == 0 {
                *warning = Some("Arquivos vazios ficam na unidade local.".into());
                continue;
            }
            retry.2 = Instant::now() + Duration::from_secs(30);
            match upload(bridge, &full, &logical, version, state == 2) {
                Ok(entry) => {
                    remote.insert(lookup, (path.to_owned(), entry));
                    pending.remove(&full);
                }
                Err(()) => {
                    *warning = Some("Um arquivo local ainda não foi enviado ao Telegram.".into())
                }
            }
        }
    }
}

fn upload(
    bridge: &Bridge,
    full: &Path,
    logical: &str,
    version: (u64, u64),
    placeholder: bool,
) -> Result<Entry, ()> {
    const READ_AND_WRITE_FILE_DATA: u32 = 0x103;
    let open = || {
        OpenOptions::new()
            .read(true)
            .access_mode(READ_AND_WRITE_FILE_DATA)
            .share_mode(1)
            .open(full)
            .map_err(|_| ())
    };
    let same = |file: &File| {
        file.metadata()
            .ok()
            .is_some_and(|meta| (meta.len(), meta.last_write_time()) == version)
    };
    let mut file = open()?;
    if !same(&file) {
        return Err(());
    }
    let stage = bridge.stage_path();
    let outcome = (|| {
        let mut staged = File::create(&stage).map_err(|_| ())?;
        if io::copy(&mut file, &mut staged).map_err(|_| ())? != version.0 {
            return Err(());
        }
        drop(staged);
        drop(file);
        let (status, payload) = bridge.call("put", logical, Some(&stage), version.0, None);
        if !matches!(status, 200 | 201 | 204) {
            return Err(());
        }
        let entry = serde_json::from_value::<Entry>(payload).map_err(|_| ())?;
        if let Ok(file) = open() {
            if same(&file) {
                let bytes = identity(&entry).ok_or(())?;
                let hr = unsafe {
                    telehd_cloud_mark(
                        file.as_raw_handle(),
                        bytes.as_ptr(),
                        bytes.len() as u32,
                        placeholder,
                    )
                };
                if hr < 0 {
                    return Err(());
                }
            }
        }
        Ok(entry)
    })();
    let _ = fs::remove_file(stage);
    outcome
}
