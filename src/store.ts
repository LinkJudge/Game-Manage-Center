import { translate, errText } from "@/i18n";
import { create } from "zustand";
import { persist, createJSONStorage } from "zustand/middleware";
import { invoke } from "@tauri-apps/api/core";
import { toast } from "sonner";
import type { ScanOutput } from "@/types";

interface ScanStore {
  /** 最近一次成功扫描的结果。 */
  scanOutput: ScanOutput | null;
  lastGameStarts: Record<number, number>;
  /** 用户主动清理过的残留存档 pcgwId；常规扫描仍会看到文件夹，但不再展示 */
  dismissedLeftoverIds: number[];
  /** 最近扫描完成时间（epoch ms） */
  scannedAt: number | null;
  /** 当前运行的扫描类型，跨标签页共享。 */
  scanMode: "quick" | "deep" | null;
  /** 启动时自动扫描 */
  autoScanOnStartup: boolean;
  /** 自动重扫间隔（分钟），0 = 关闭 */
  autoScanIntervalMin: number;
  dismissLeftovers: (ids: number[]) => void;
  setPrefs: (p: Partial<Pick<ScanStore, "autoScanOnStartup" | "autoScanIntervalMin">>) => void;
  /** 触发一次常规扫描：结果直接写入 store，组件卸载也不中断 */
  runScan: () => Promise<void>;
  runDeepScan: () => Promise<ScanOutput | null>;
  refreshGameStarts: () => Promise<void>;
}

export const useScanStore = create<ScanStore>()(
  persist(
    (set, get) => ({
      scanOutput: null,
      lastGameStarts: {},
      dismissedLeftoverIds: [],
      scannedAt: null,
      scanMode: null,
      autoScanOnStartup: true,
      autoScanIntervalMin: 0,
      dismissLeftovers: (ids) =>
        set((s) => ({
          dismissedLeftoverIds: Array.from(
            new Set([...(s.dismissedLeftoverIds ?? []), ...ids]),
          ),
        })),
      setPrefs: (p) => set(p),
      refreshGameStarts: async () => {
        const games = get().scanOutput?.games ?? [];
        const installs = games
          .flatMap((game) => game.installPath
            ? (game.installPaths?.length ? game.installPaths : [game.installPath])
                .map((path) => ({ id: game.entry.pcgwId, path, packageFamilies: game.packageFamilies ?? [] }))
            : []);
        const starts = installs.length
          ? await invoke<Record<number, number>>("running_game_starts", { installs })
          : {};
        for (const game of games) {
          const id = game.entry.pcgwId;
          if (game.lastPlayedMs) starts[id] = Math.max(starts[id] ?? 0, game.lastPlayedMs);
        }
        const previous = get().lastGameStarts;
        const updated = Object.entries(starts)
          .filter(([id, started]) => started > (previous[Number(id)] ?? 0));
        if (updated.length) set({ lastGameStarts: { ...previous, ...Object.fromEntries(updated) } });
      },
      runScan: async () => {
        if (get().scanMode) return;
        set({ scanMode: "quick" });
        try {
          const previousGameIds = get().scanOutput?.games.map((game) => game.entry.pcgwId) ?? [];
          const out = await invoke<ScanOutput>("scan_installed_games", { allAccounts: false, previousGameIds });
          set({ scanOutput: { ...out, deep: false }, scannedAt: Date.now() });
        } catch (e) {
          toast.error(translate("store.scanFailed"), { description: errText(e) });
        } finally {
          set({ scanMode: null });
        }
      },
      runDeepScan: async () => {
        if (get().scanMode) return null;
        set({ scanMode: "deep" });
        try {
          const out = await invoke<ScanOutput>("scan_deep_games", { allAccounts: false });
          set({ scanOutput: { ...out, deep: true }, dismissedLeftoverIds: [], scannedAt: Date.now() });
          return out;
        } finally {
          set({ scanMode: null });
        }
      },
    }),
    {
      name: "gm-scan-store",
      version: 2,
      migrate: (persisted, version) => {
        const previous = persisted as Partial<ScanStore> & { deepOutput?: ScanOutput | null };
        // Version 1 did not record the age of each result separately.
        const recent = version === 1 ? previous.scanOutput ?? previous.deepOutput : null;
        const known = new Set(recent?.games.map((game) => game.entry.pcgwId));
        const leftovers = previous.deepOutput?.games.filter((game) =>
          !game.installPath && game.resolvedFiles.length > 0 && !known.has(game.entry.pcgwId));
        return {
          scanOutput: recent ? { ...recent, games: [...recent.games, ...(leftovers ?? [])] } : null,
          scannedAt: recent ? previous.scannedAt ?? null : null,
          lastGameStarts: previous.lastGameStarts ?? {},
          dismissedLeftoverIds: previous.dismissedLeftoverIds ?? [],
          autoScanOnStartup: previous.autoScanOnStartup ?? true,
          autoScanIntervalMin: previous.autoScanIntervalMin ?? 0,
        };
      },
      storage: createJSONStorage(() => localStorage),
      // scanMode 是瞬态状态，不持久化
      partialize: (s) => ({
        scanOutput: s.scanOutput,
        lastGameStarts: s.lastGameStarts,
        dismissedLeftoverIds: s.dismissedLeftoverIds,
        scannedAt: s.scannedAt,
        autoScanOnStartup: s.autoScanOnStartup,
        autoScanIntervalMin: s.autoScanIntervalMin,
      }),
    },
  ),
);

export type UpdateCheckMode = "startup" | "7" | "30" | "never";

interface UpdateStore {
  /** 软件更新检查频率：每次启动 / 每 7 天 / 每 30 天 / 从不 */
  updateCheckMode: UpdateCheckMode;
  /** 上次检查完成时间（epoch ms；手动检查也计入） */
  lastUpdateCheckAt: number | null;
  setUpdateCheckMode: (m: UpdateCheckMode) => void;
  markUpdateChecked: () => void;
}

export const useUpdateStore = create<UpdateStore>()(
  persist(
    (set) => ({
      updateCheckMode: "7",
      lastUpdateCheckAt: null,
      setUpdateCheckMode: (m) => set({ updateCheckMode: m }),
      markUpdateChecked: () => set({ lastUpdateCheckAt: Date.now() }),
    }),
    {
      name: "gm-update-store",
      storage: createJSONStorage(() => localStorage),
    },
  ),
);
