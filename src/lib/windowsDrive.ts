import { invoke } from "@tauri-apps/api/core";
import { isBackupItem } from "@/lib/backup/visibility";
import { logger } from "@/lib/logger";
import { isTauriRuntime } from "@/lib/runtime/bridge";
import { enqueueSave } from "@/lib/storage/indexQueue";
import { folderIdForPath } from "@/lib/storage/metadataStore";
import { getStorageChannelId } from "@/lib/telegram/channelManager";
import { streamFileToLocalPath } from "@/lib/telegram/downloader";
import { isIndexReady } from "@/lib/telegram/indexReadiness";
import { canonicalChannelId } from "@/lib/telegram/peerId";
import type { TeleFile } from "@/lib/types";
import { addFilesToUploadQueue } from "@/lib/upload/uploadManager";
import { normalizeFolderPath } from "@/lib/utils";
import { useAppLockStore } from "@/stores/appLockStore";
import { useAuthStore } from "@/stores/authStore";
import { useFileStore } from "@/stores/fileStore";

type DriveJob = { id: string; operation: string; path: string; localPath: string | null; size: number; fileId: string | null };
type DriveStatus = { letter: string; ready: boolean; warning: string | null };
type Session = { channel: string; phone: string | null | undefined; abort: AbortController; ready: boolean; projected?: TeleFile[] };
type Reply = [number, unknown?];

let session: Session | undefined;
let writes = Promise.resolve<unknown>(undefined);

export function supportsWindowsDrive() {
  return isTauriRuntime() && /Windows/i.test(navigator.userAgent);
}

function authorized(active: Session) {
  const auth = useAuthStore.getState();
  return !active.abort.signal.aborted && auth.isAuthenticated && auth.phoneNumber === active.phone
    && !useAppLockStore.getState().isLocked;
}

async function onMountedChannel(active: Session) {
  if (!authorized(active)) return false;
  const channel = await getStorageChannelId(active.phone);
  if (channel && channel !== active.channel && session === active) {
    void unmountWindowsDrive(true).catch((error) => logger.error("Falha ao desmontar a unidade TELEHD", error));
  }
  return channel === active.channel && authorized(active);
}

export async function mountWindowsDrive(letter: string) {
  if (session) throw new Error("Já existe uma montagem em andamento.");
  if (!isIndexReady()) throw new Error("Aguarde o carregamento do seu drive no Telegram.");
  const phone = useAuthStore.getState().phoneNumber;
  const channel = await getStorageChannelId(phone);
  if (!channel) throw new Error("Conecte um canal de armazenamento no TELEHD.");
  const active: Session = { channel, phone, abort: new AbortController(), ready: false };
  if (session || !authorized(active)) throw new Error("Desbloqueie o TELEHD para montar a unidade.");
  session = active;
  try {
    await invoke("drive_start", { letter, channelId: channel });
    active.ready = true;
  } catch (error) {
    active.abort.abort();
    if (session === active) session = undefined;
    throw error;
  }
}

export async function unmountWindowsDrive(force = false) {
  const active = session;
  if (force) active?.abort.abort();
  await invoke("drive_stop", { force });
  active?.abort.abort();
  if (active === session) session = undefined;
}

export async function windowsDriveStatus() {
  try {
    return await invoke<DriveStatus | null>("drive_status");
  } catch (error) {
    session?.abort.abort();
    session = undefined;
    throw error;
  }
}

function folder(file: TeleFile) {
  return file.mime === "inode/directory" || file.mime === "application/x-directory";
}

function pathFor(file: TeleFile) {
  const parent = normalizeFolderPath(file.folderPath);
  return parent === "/" ? `/${file.name}` : `${parent}/${file.name}`;
}

function usableName(s: string) {
  return s.length > 0 && s.length <= 255 && s !== "." && s !== ".."
    && !/[. ]$/.test(s) && !/[<>:"/\\|?*\u0000-\u001f]/.test(s)
    && !/^(con|prn|aux|nul|com[1-9¹²³]|lpt[1-9¹²³])(?:\.|$)/i.test(s);
}

function parentAndName(path: string) {
  const split = path.lastIndexOf("/");
  return [path.slice(0, split) || "/", path.slice(split + 1)] as const;
}

function inFolder(file: TeleFile, directory: string) {
  const parent = normalizeFolderPath(file.folderPath).toUpperCase();
  const base = directory.toUpperCase();
  return parent === base || parent.startsWith(`${base}/`);
}

function describe(file: TeleFile) {
  return { id: file.id, path: pathFor(file), folder: folder(file), size: Math.max(0, Number(file.size) || 0),
    modified: Math.max(0, Number(file.uploadedAt) || 0) };
}

let cachedFiles: TeleFile[] | undefined;
let cachedCatalog = new Map<string, TeleFile>();

function catalog(files: TeleFile[]) {
  if (cachedFiles !== files) {
    cachedFiles = files;
    cachedCatalog = new Map();
    for (const file of files) {
      if (file.trashed || file.archived || isBackupItem(file) || !usableName(file.name)) continue;
      const key = pathFor(file).toUpperCase();
      if (!cachedCatalog.has(key)) cachedCatalog.set(key, file);
    }
  }
  return cachedCatalog;
}

async function commit(channel: string, allFiles: TeleFile[], updated: TeleFile[]) {
  const state = useFileStore.getState();
  state.setFiles(updated);
  const applied = useFileStore.getState().files;
  try {
    await enqueueSave(channel, applied);
  } catch (error) {
    if (useFileStore.getState().files === applied) state.setFiles(allFiles);
    throw error;
  }
}

async function sendFile(active: Session, job: DriveJob, old: TeleFile | undefined, name: string, parent: string): Promise<Reply> {
  if (!job.localPath || job.size === 0 || (old && folder(old))) return [409];
  if (old?.hash && old.size === job.size) {
    const hash = await invoke<string>("hash_file", { path: job.localPath });
    if (hash === old.hash) {
      await enqueueSave(active.channel, useFileStore.getState().files);
      return [204, describe(old)];
    }
  }
  const [id] = addFilesToUploadQueue([{ path: job.localPath, size: job.size, name,
    type: "application/octet-stream" }], parent, active.channel);
  if (!id) return [409];
  let newFile: TeleFile | undefined;
  for (let attempt = 0; attempt < 3600 && authorized(active); attempt++) {
    const state = useFileStore.getState();
    const task = state.uploadQueue.find((item) => item.id === id);
    newFile = state.files.find((file) => file.id === id);
    if (newFile || task?.status === "error" || (!task && attempt > 3)) break;
    await new Promise((resolve) => setTimeout(resolve, 1000));
  }
  if (!await onMountedChannel(active)) return [503];
  if (!newFile) {
    useFileStore.getState().removeFromQueue(id);
    return [502];
  }
  const files = useFileStore.getState().files;
  if (old) await commit(active.channel, files, files.map((f) => f.id === old.id && pathFor(f) === pathFor(old)
    ? { ...f, trashed: true } : f));
  else await enqueueSave(active.channel, files);
  return [old ? 204 : 201, describe(newFile)];
}

async function execute(active: Session, job: DriveJob): Promise<Reply> {
  if (!isIndexReady() || !await onMountedChannel(active)) return [503];
  const files = useFileStore.getState().files;
  if (files.some((file) => canonicalChannelId(file.channelId) !== active.channel)) return [503];
  const all = catalog(files);
  const [parentPath, name] = parentAndName(job.path);
  const root = job.path === "/";
  const current = all.get(job.path.toUpperCase());
  const description = current ? describe(current) : root ? { path: "/", folder: true, size: 0, modified: 0 } : null;
  if (job.operation === "stat") return description ? [200, description] : [404];
  if (job.operation === "list") {
    if (!description) return [404];
    const path = description.path.toUpperCase();
    const children = description.folder ? Array.from(all.values()).filter((file) =>
      normalizeFolderPath(file.folderPath).toUpperCase() === path).map(describe) : [];
    return [200, [description, ...children]];
  }
  if (job.operation === "get") {
    if (!current || current.id !== job.fileId || current.size !== job.size || folder(current) || !job.localPath) return [404];
    await streamFileToLocalPath(current.channelId, current.messageId, job.localPath, undefined,
      active.abort.signal, current.size, { segments: current.segments, enc: current.enc, plainSize: current.size });
    return [200];
  }
  if (root || !usableName(name)) return [403];

  const parent = all.get(parentPath.toUpperCase());
  const realParent = parentPath === "/" ? "/" : parent && folder(parent) ? pathFor(parent) : null;
  if (job.operation === "put") return realParent ? sendFile(active, job, current, name, realParent) : [409];
  if (job.operation === "mkdir") {
    if (current) return [405];
    if (!realParent) return [409];
    const full = realParent === "/" ? `/${name}` : `${realParent}/${name}`;
    const newFolder: TeleFile = { id: folderIdForPath(full), name, size: 0, mime: "inode/directory",
      folderPath: realParent, messageId: 0, channelId: active.channel, uploadedAt: Date.now() };
    await commit(active.channel, files, [...files.filter((file) => file.id !== newFolder.id), newFolder]);
    return [201, describe(newFolder)];
  }
  if (!current) return [404];
  const source = pathFor(current);
  if (job.operation === "delete") {
    await commit(active.channel, files, files.map((file) => file.id === current.id || (folder(current) && inFolder(file, source))
      ? { ...file, trashed: true } : file));
    return [204];
  }
  if (job.operation !== "move" || !job.localPath) return [405];
  const [targetParentPath, targetName] = parentAndName(job.localPath);
  if (!usableName(targetName)) return [403];
  const destParent = all.get(targetParentPath.toUpperCase());
  const targetParent = targetParentPath === "/" ? "/" : destParent && folder(destParent) ? pathFor(destParent) : null;
  if (!targetParent) return [409];
  const target = targetParent === "/" ? `/${targetName}` : `${targetParent}/${targetName}`;
  if (target === source) return [204];
  if (folder(current) && target.toUpperCase().startsWith(`${source.toUpperCase()}/`)) return [409];
  const existing = all.get(target.toUpperCase());
  const overwritten = existing && existing.id !== current.id ? existing : undefined;
  if (overwritten && !job.size) return [412];
  if (overwritten && (folder(overwritten) || folder(current))) return [409];
  await commit(active.channel, files, files.map((file) => {
    if (file.id === current.id) return { ...file, name: targetName, folderPath: targetParent };
    if (file.id === overwritten?.id) return { ...file, trashed: true };
    if (folder(current) && inFolder(file, source)) {
      return { ...file, folderPath: target + normalizeFolderPath(file.folderPath).slice(source.length) };
    }
    return file;
  }));
  return [overwritten ? 204 : 201];
}

export function watchWindowsDrive() {
  if (!supportsWindowsDrive()) return;
  let reading = false;
  const closeIfLocked = () => {
    if (session && !authorized(session)) void unmountWindowsDrive(true).catch(logger.error);
  };
  const auth = useAuthStore.subscribe(closeIfLocked);
  const lock = useAppLockStore.subscribe(closeIfLocked);
  const tick = window.setInterval(async () => {
    const active = session;
    if (!active?.ready || reading) return;
    reading = true;
    try {
      const files = useFileStore.getState().files;
      if (files !== active.projected && isIndexReady() && await onMountedChannel(active)
        && files.every((file) => canonicalChannelId(file.channelId) === active.channel)) {
        await invoke("drive_catalogue", { entries: Array.from(catalog(files).values(), describe) });
        active.projected = files;
      }
      for (let count = 0; count < 16; count++) {
        const job = await invoke<DriveJob | null>("drive_next");
        if (!job) break;
        const finish = async () => {
          let reply: Reply;
          try {
            reply = await execute(active, job);
          } catch (error) {
            logger.error("Erro da unidade TELEHD", error);
            reply = [502];
          }
          await invoke("drive_complete", { id: job.id, status: reply[0], payload: reply[1] ?? {} })
            .catch(logger.error);
        };
        if (["stat", "list", "get"].includes(job.operation)) void finish();
        else writes = writes.then(finish, finish);
      }
    } catch (error) {
      logger.error("Falha ao consultar a unidade TELEHD", error);
    } finally {
      reading = false;
    }
  }, 250);

  return () => {
    auth();
    lock();
    window.clearInterval(tick);
    if (session) void unmountWindowsDrive(true).catch(logger.error);
  };
}
