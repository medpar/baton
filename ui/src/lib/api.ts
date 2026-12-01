// Typed bridge to the Rust side. Inside Tauri it calls the app's commands and
// listens to its events; in a plain browser it talks to the in-memory mock.

import type { AppInfo, Command, HelperInfo, Notice, SectionId, Snapshot, UpdateInfo } from "./types";

export const isTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

type Unlisten = () => void;

async function tauriInvoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<T>(cmd, args);
}

async function tauriListen<T>(event: string, cb: (payload: T) => void): Promise<Unlisten> {
  const { listen } = await import("@tauri-apps/api/event");
  return listen<T>(event, (e) => cb(e.payload));
}

async function mockBackend() {
  return (await import("./mock")).mock;
}

export async function getSnapshot(): Promise<Snapshot> {
  if (isTauri) return tauriInvoke<Snapshot>("get_snapshot");
  return (await mockBackend()).snapshot();
}

export async function engine(command: Command): Promise<void> {
  if (isTauri) return tauriInvoke<void>("engine", { command });
  (await mockBackend()).engine(command);
}

/** The optional Windows helper (sign-in screen, UAC, admin apps). */
export async function helperStatus(): Promise<HelperInfo> {
  if (isTauri) return tauriInvoke<HelperInfo>("helper_status");
  return { supported: false, installed: false, running: false };
}

export async function installHelper(uninstall: boolean): Promise<void> {
  if (isTauri) return tauriInvoke<void>("install_helper", { uninstall });
}

export async function appInfo(): Promise<AppInfo> {
  if (isTauri) return tauriInvoke<AppInfo>("app_info");
  return (await mockBackend()).appInfo();
}

export async function checkUpdate(): Promise<UpdateInfo> {
  if (isTauri) return tauriInvoke<UpdateInfo>("check_update");
  await new Promise((r) => setTimeout(r, 700));
  return (await mockBackend()).checkUpdate();
}

export async function installUpdate(): Promise<void> {
  if (isTauri) return tauriInvoke<void>("install_update");
  await new Promise((r) => setTimeout(r, 1200));
}

export async function installRaycastScripts(): Promise<string> {
  if (isTauri) return tauriInvoke<string>("install_raycast_scripts");
  return (await mockBackend()).appInfo().raycastDir;
}

export async function openFolder(kind: "logs" | "data"): Promise<void> {
  if (isTauri) return tauriInvoke<void>("open_folder", { kind });
}

export async function quit(): Promise<void> {
  if (isTauri) return tauriInvoke<void>("quit");
}

/** Open a URL in the default browser (tauri-plugin-opener, else a custom
 * `open_url` command, else window.open). */
export async function openUrl(url: string): Promise<void> {
  if (isTauri) {
    for (const [cmd, args] of [
      ["plugin:opener|open_url", { url }],
      ["open_url", { url }],
    ] as const) {
      try {
        await tauriInvoke<void>(cmd, args);
        return;
      } catch {
        // try the next mechanism
      }
    }
  }
  window.open(url, "_blank", "noopener");
}

function subscribe<T>(event: string, cb: (payload: T) => void): Unlisten {
  let un: Unlisten | null = null;
  let cancelled = false;
  const ready = isTauri
    ? tauriListen<T>(event, cb)
    : mockBackend().then((m) => m.on(event, (p) => cb(p as T)));
  ready.then((u) => {
    if (cancelled) u();
    else un = u;
  });
  return () => {
    cancelled = true;
    un?.();
  };
}

export const onSnapshot = (cb: (s: Snapshot) => void) => subscribe<Snapshot>("snapshot", cb);
export const onNotice = (cb: (n: Notice) => void) => subscribe<Notice>("notice", cb);
export const onUpdate = (cb: (u: UpdateInfo) => void) => subscribe<UpdateInfo>("update", cb);
export const onNavigate = (cb: (s: SectionId) => void) => subscribe<SectionId>("navigate", cb);
