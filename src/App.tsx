import { lazy, Suspense, useEffect, useState, type CSSProperties } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { toast } from "sonner";
import { RequiredUpdateGate } from "@/components/requiredUpdateGate";
import { Toaster } from "@/components/ui/sonner";
import { Copy, Minus, Square, X } from "lucide-react";
import { LineSettings } from "@/components/lineIcon";
import { Button } from "@/components/ui/button";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { ActionTooltip, TooltipProvider } from "@/components/ui/tooltip";
const BackupTab = lazy(() => import("@/backupTab").then(m => ({ default: m.BackupTab })));
const TrainersTab = lazy(() => import("@/trainersTab").then(m => ({ default: m.TrainersTab })));
const SettingsDialog = lazy(() => import("@/settingsDialog").then(m => ({ default: m.SettingsDialog })));
import { useScanStore, useUpdateStore } from "@/store";
import { ErrorBoundary } from "@/components/errorBoundary";
import { useI18n } from "@/i18n";

function App() {
  return <RequiredUpdateGate><Workspace /></RequiredUpdateGate>;
}

function Workspace() {
  const { t } = useI18n();
  const autoScanOnStartup = useScanStore((s) => s.autoScanOnStartup);
  const autoScanIntervalMin = useScanStore((s) => s.autoScanIntervalMin);
  const runScan = useScanStore((s) => s.runScan);
  const scanOutput = useScanStore((s) => s.scanOutput);
  const refreshGameStarts = useScanStore((s) => s.refreshGameStarts);
  const updateCheckMode = useUpdateStore((s) => s.updateCheckMode);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [activeTab, setActiveTab] = useState("saves");
  const [tabInput, setTabInput] = useState("pointer");
  // 最大化状态下显示"还原"图标（Windows 标准行为）
  const [isMaximized, setIsMaximized] = useState(false);

  useEffect(() => {
    const win = getCurrentWindow();
    const update = () => win.isMaximized().then(setIsMaximized).catch(() => {});
    update();
    const unlisten = win.onResized(update);
    return () => {
      unlisten.then((fn) => fn());
    };
  }, []);

  useEffect(() => {
    let pending = false;
    const refresh = async () => {
      if (pending) return;
      pending = true;
      try {
        await refreshGameStarts();
      } catch {
        // A transient process-query error shouldn't interrupt the game list.
      } finally {
        pending = false;
      }
    };
    refresh();
    const timer = setInterval(refresh, 5_000);
    window.addEventListener("focus", refresh);
    return () => {
      clearInterval(timer);
      window.removeEventListener("focus", refresh);
    };
  }, [scanOutput, refreshGameStarts]);

  // 启动时自动扫描（persist 重hydration 后触发一次）
  useEffect(() => {
    if (autoScanOnStartup) {
      const timer = setTimeout(() => runScan(), 600);
      return () => clearTimeout(timer);
    }
  }, []);

  // 定时自动重扫
  useEffect(() => {
    if (autoScanIntervalMin <= 0) return;
    const id = setInterval(() => runScan(), autoScanIntervalMin * 60_000);
    return () => clearInterval(id);
  }, [autoScanIntervalMin]);

  // 按设置频率检查软件更新（每次启动 / 每隔 N 天 / 从不）；发现新版弹可点击通知
  useEffect(() => {
    if (updateCheckMode === "never") return;
    const timer = setTimeout(() => {
      const { lastUpdateCheckAt, markUpdateChecked } = useUpdateStore.getState();
      const intervalMs = updateCheckMode === "startup" ? 0 : Number(updateCheckMode) * 86_400_000;
      if (lastUpdateCheckAt && Date.now() - lastUpdateCheckAt < intervalMs) return;
      invoke<{ hasUpdate: boolean; latestVersion: string | null; releaseUrl: string }>(
        "check_app_update",
      )
        .then((r) => {
          markUpdateChecked();
          if (r.hasUpdate) {
            toast.info(t("app.update.found", { version: r.latestVersion ?? "" }), {
              description: t("app.update.desc"),
              duration: 12_000,
              action: {
                label: t("app.update.action"),
                onClick: () => {
                  import("@tauri-apps/plugin-opener").then(({ openUrl }) =>
                    openUrl(r.releaseUrl).catch(() => {}),
                  );
                },
              },
            });
          }
        })
        .catch(() => {}); // 静默：网络不通不打扰用户
    }, 2_500);
    return () => clearTimeout(timer);
  }, [updateCheckMode]);

  return (
    <TooltipProvider>
      <main data-tab-input={tabInput} className={`gm-app-shell gm-tab-${activeTab} flex h-screen flex-col overflow-hidden text-foreground`}>
        <Tabs value={activeTab} onValueChange={setActiveTab} className="flex min-h-0 flex-1 flex-col">
        {/* 自绘标题栏与页面标题共用主背景。 */}
        <div className="gm-titlebar z-40">
          {/* 第一行：品牌名居左（macOS 版红绿灯按钮的预留位），窗口控制居右 */}
          <div className="flex h-10 items-center justify-between pl-3 pr-2" data-tauri-drag-region>
            <span className="flex items-center gap-2 text-[0.72rem] font-semibold tracking-[0.01em] text-muted-foreground" data-tauri-drag-region>
              <span className="gm-brand-mark">
                <img src="/icons/app.svg" alt="" />
              </span>
              {t("app.name")}
            </span>
            <div className="flex items-center gap-1.5">
              <ActionTooltip content={t("app.win.minimize")}>
                <button
                  onClick={() => getCurrentWindow().minimize()}
                  aria-label={t("app.win.minimize")}
                  className="gm-window-button gm-window-minimize"
                >
                  <Minus className="size-3.5" />
                </button>
              </ActionTooltip>
              <ActionTooltip
                content={isMaximized ? t("app.win.restore") : t("app.win.maximize")}
              >
                <button
                  onClick={() => getCurrentWindow().toggleMaximize()}
                  aria-label={isMaximized ? t("app.win.restore") : t("app.win.maximize")}
                  className="gm-window-button gm-window-maximize"
                >
                  {isMaximized ? (
                    <Copy className="size-3 -scale-x-100" />
                  ) : (
                    <Square className="size-3" />
                  )}
                </button>
              </ActionTooltip>
              <ActionTooltip content={t("app.win.close")}>
                <button
                  onClick={() => getCurrentWindow().close()}
                  aria-label={t("app.win.close")}
                  className="gm-window-button gm-window-close"
                >
                  <X className="size-3.5" />
                </button>
              </ActionTooltip>
            </div>
          </div>
          {/* 第二行：顶层模块导航（与 gm-core module 注册表对应）+ 设置 */}
          <div className="gm-module-toolbar flex items-center gap-2 px-4 pb-3 pt-2" data-tauri-drag-region>
            <TabsList
              className="gm-main-tabs"
              data-input={tabInput}
              style={{ "--gm-segment-index": ["saves", "trainers", "mods"].indexOf(activeTab) } as CSSProperties}
              onPointerDownCapture={() => setTabInput("pointer")}
              onKeyDownCapture={() => setTabInput("keyboard")}
            >
              <span className="gm-segment-indicator" aria-hidden="true" />
              <TabsTrigger value="saves" className="gm-main-tab">
                <span className="gm-nav-icon gm-nav-icon-bare"><img src="/icons/save.svg" alt="" /></span>
                {t("nav.saves")}
              </TabsTrigger>
              <TabsTrigger value="trainers" className="gm-main-tab">
                <span className="gm-nav-icon gm-nav-icon-bare"><img src="/icons/trainer.svg" alt="" /></span>
                {t("nav.trainers")}
              </TabsTrigger>
              <TabsTrigger value="mods" className="gm-main-tab">
                <span className="gm-nav-icon gm-nav-icon-bare"><img src="/icons/mod.svg" alt="" /></span>
                {t("nav.mods")}
              </TabsTrigger>
            </TabsList>
            <div className="h-6 flex-1" data-tauri-drag-region />
            <Button
              variant="outline"
              size="sm"
              className="gm-settings-button gap-1.5 rounded-full"
              onClick={() => setSettingsOpen(true)}
            >
              <LineSettings className="size-[1.05rem]" />
              {t("nav.settings")}
            </Button>
          </div>
        </div>

        <ErrorBoundary><Suspense fallback={null}><SettingsDialog open={settingsOpen} onOpenChange={setSettingsOpen} /></Suspense></ErrorBoundary>

        {/* 存档模块：备份、恢复与记录合并为同一游戏列表 */}
        <TabsContent
          value="saves"
          forceMount
          className="flex min-h-0 flex-1 flex-col overflow-hidden data-[state=inactive]:hidden"
        >
          <div className="gm-page-hero flex items-center gap-3 px-7 pb-2 pt-3">
            <span className="gm-page-icon gm-page-icon-bare">
              <img src="/icons/save.svg" alt="" />
            </span>
            <div>
              <h1 className="text-[1.65rem] font-semibold tracking-[-0.03em]">{t("saves.title")}</h1>
              <p className="mt-0.5 text-xs leading-relaxed text-muted-foreground">
                {t("saves.subtitle")}
              </p>
            </div>
          </div>
          <div className="gm-scroll-area min-h-0 flex-1 overflow-y-auto px-7 pb-7 pt-3">
            <ErrorBoundary><Suspense fallback={<div role="status" aria-busy="true" />}><BackupTab active={activeTab === "saves"} /></Suspense></ErrorBoundary>
          </div>
        </TabsContent>

        {/* 修改器模块：目录搜索 + 一键下载安装（标题区/内容区间距与存档页同构，含二级 Tabs 的 gap-2） */}
        <TabsContent
          value="trainers"
          forceMount
          className="flex min-h-0 flex-1 flex-col overflow-hidden data-[state=inactive]:hidden"
        >
          <div className="gm-page-hero flex items-center gap-3 px-7 pb-2 pt-3">
            <span className="gm-page-icon gm-page-icon-bare">
              <img src="/icons/trainer.svg" alt="" />
            </span>
            <div>
              <h1 className="text-[1.65rem] font-semibold tracking-[-0.03em]">{t("trainers.title")}</h1>
              <p className="mt-0.5 text-xs leading-relaxed text-muted-foreground">
                {t("trainers.subtitle")}
              </p>
            </div>
          </div>
          <div className="gm-scroll-area min-h-0 flex-1 overflow-y-auto px-7 pb-7 pt-3">
            <ErrorBoundary><Suspense fallback={<div role="status" aria-busy="true" />}><TrainersTab active={activeTab === "trainers"} /></Suspense></ErrorBoundary>
          </div>
        </TabsContent>
        {/* MOD 模块：先开放入口，内容待实现 */}
        <TabsContent
          value="mods"
          forceMount
          className="flex min-h-0 flex-1 flex-col overflow-hidden data-[state=inactive]:hidden"
        >
          <div className="gm-page-hero flex items-center gap-3 px-7 pb-2 pt-3">
            <span className="gm-page-icon gm-page-icon-bare">
              <img src="/icons/mod.svg" alt="" />
            </span>
            <div>
              <h1 className="text-[1.65rem] font-semibold tracking-[-0.03em]">{t("mods.title")}</h1>
              <p className="mt-0.5 text-xs leading-relaxed text-muted-foreground">
                {t("mods.subtitle")}
              </p>
            </div>
          </div>
          <div className="gm-scroll-area min-h-0 flex-1 overflow-y-auto px-7 pb-7 pt-3">
            <div className="rounded-2xl border border-dashed bg-card/40 px-6 py-16 text-center">
              <h2 className="text-sm font-medium text-foreground">{t("mods.planned.title")}</h2>
              <p className="mx-auto mt-2 max-w-md text-xs leading-relaxed text-muted-foreground">
                {t("mods.planned.desc")}
              </p>
            </div>
          </div>
        </TabsContent>
      </Tabs>
      </main>
      <Toaster richColors position="bottom-right" duration={1500} />
    </TooltipProvider>
  );
}

export default App;
