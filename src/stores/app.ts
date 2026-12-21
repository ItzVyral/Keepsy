import { create } from "zustand";
import type { Settings } from "../bindings/Settings";
import type { Backdrop } from "../bindings/Backdrop";
import { api, errorMessage } from "../lib/api";

export type RouteName =
  | "home" | "explore" | "search" | "library" | "favorites" | "history"
  | "movies" | "series" | "anime" | "downloads" | "queue" | "download-history"
  | "indexers" | "clients" | "subtitles" | "automations" | "calendar"
  | "stats" | "logs" | "settings" | "extensions";

export interface Route {
  name: RouteName;
  params?: Record<string, string>;
}

export interface DetailTarget {
  mediaType: "movie" | "tv";
  tmdbId: number;
  tab?: "overview" | "download" | "files";
  season?: number;
  episode?: number;
}

export interface Toast {
  id: number;
  kind: "success" | "info" | "warning" | "error";
  title: string;
  message?: string;
}

interface ConfirmRequest {
  title: string;
  message: string;
  confirmLabel?: string;
  danger?: boolean;
  resolve: (ok: boolean) => void;
}

interface AppStore {
  settings: Settings | null;
  loadSettings: () => Promise<void>;
  saveSettings: (patch: (s: Settings) => Settings) => Promise<void>;

  route: Route;
  back: Route[];
  go: (name: RouteName, params?: Record<string, string>) => void;
  goBack: () => void;

  detail: DetailTarget | null;
  openDetail: (t: DetailTarget) => void;
  closeDetail: () => void;

  toasts: Toast[];
  toast: (t: Omit<Toast, "id">) => void;
  dismiss: (id: number) => void;

  confirm: ConfirmRequest | null;
  ask: (r: Omit<ConfirmRequest, "resolve">) => Promise<boolean>;
  answer: (ok: boolean) => void;

  backdrop: Backdrop | null;
  setBackdrop: (b: Backdrop | null) => void;

  paletteOpen: boolean;
  setPalette: (open: boolean) => void;
}

let toastId = 1;
let saveTimer: ReturnType<typeof setTimeout> | undefined;

export const useApp = create<AppStore>((set, get) => ({
  settings: null,
  loadSettings: async () => {
    const s = await api.settings.get();
    set({ settings: s });
  },
  // Optimistic + debounced auto-save.
  saveSettings: async (patch) => {
    const cur = get().settings;
    if (!cur) return;
    const next = patch(structuredClone(cur));
    set({ settings: next });
    clearTimeout(saveTimer);
    saveTimer = setTimeout(async () => {
      try {
        const saved = await api.settings.update(next);
        set({ settings: saved });
      } catch (e) {
        get().toast({ kind: "error", title: "Préférence non enregistrée", message: errorMessage(e) });
        set({ settings: cur });
      }
    }, 350);
  },

  route: { name: "home" },
  back: [],
  go: (name, params) => {
    const { route, back } = get();
    if (route.name === name && JSON.stringify(route.params) === JSON.stringify(params)) return;
    set({ route: { name, params }, back: [...back.slice(-30), route], detail: null });
  },
  goBack: () => {
    const { back } = get();
    if (!back.length) return;
    set({ route: back[back.length - 1], back: back.slice(0, -1) });
  },

  detail: null,
  openDetail: (t) => set({ detail: t }),
  closeDetail: () => set({ detail: null }),

  toasts: [],
  toast: (t) => {
    const id = toastId++;
    set((s) => ({ toasts: [...s.toasts.slice(-4), { ...t, id }] }));
    setTimeout(() => get().dismiss(id), t.kind === "error" ? 8000 : 4500);
  },
  dismiss: (id) => set((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) })),

  confirm: null,
  ask: (r) => new Promise<boolean>((resolve) => set({ confirm: { ...r, resolve } })),
  answer: (ok) => {
    get().confirm?.resolve(ok);
    set({ confirm: null });
  },

  backdrop: null,
  setBackdrop: (b) => set({ backdrop: b }),

  paletteOpen: false,
  setPalette: (open) => set({ paletteOpen: open }),
}));

export const toast = (t: Omit<Toast, "id">) => useApp.getState().toast(t);
export const toastError = (title: string, e: unknown) => toast({ kind: "error", title, message: errorMessage(e) });
export const confirmDialog = (r: Omit<ConfirmRequest, "resolve">) => useApp.getState().ask(r);
