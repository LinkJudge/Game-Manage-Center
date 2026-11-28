import { useEffect, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Button } from "@/components/ui/button";
import { useI18n } from "@/i18n";

interface UpdateStatus {
  revision: number;
  checked: boolean;
  required: boolean;
  latestVersion: string | null;
  minimumVersion: string | null;
  message: string;
  releaseUrl: string | null;
}

/** Mount no business UI until native policy checks complete. No dismiss path when required. */
export function RequiredUpdateGate({ children }: { children: ReactNode }) {
  const { t } = useI18n();
  const [status, setStatus] = useState<UpdateStatus | null>(null);
  const [failed, setFailed] = useState(false);
  const [attempt, setAttempt] = useState(0);
  const [actionError, setActionError] = useState("");

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    const receive = (value: UpdateStatus) => {
      if (!disposed) {
        setStatus((previous) => {
          if (previous && ((value.revision ?? 0) < (previous.revision ?? 0)
            || (previous.checked && !value.checked && value.revision === previous.revision))) return previous;
          return value;
        });
        setFailed(false); setActionError("");
      }
    };
    void listen<UpdateStatus>("required-update-status", (e) => receive(e.payload))
      .then((stop) => { if (disposed) stop(); else unlisten = stop; }).catch(() => {});
    void (async () => {
      try {
        receive(await invoke<UpdateStatus>("required_update_status"));
        receive(await invoke<UpdateStatus>("check_required_update"));
      } catch {
        if (!disposed) setFailed(true); // A known mandatory rule stays visible on transport errors.
      }
    })();
    return () => { disposed = true; unlisten?.(); };
  }, [attempt]);

  const exit = () => void invoke("exit_app").catch(() => setActionError(t("update.exitFailed")));
  const openUpdate = () => void invoke("open_required_update").catch(() => setActionError(t("update.openFailed")));

  if (status?.checked && !status.required) return children;
  const required = status?.required === true;
  return (
    <main className="gm-app-shell flex h-screen items-center justify-center p-8">
      <section role={required ? "alertdialog" : "status"} aria-modal={required || undefined}
        aria-labelledby="update-heading" aria-describedby="update-description"
        className="w-full max-w-md rounded-2xl border bg-card/90 p-8 shadow-lg">
        <img src="/icons/app.svg" alt="" className="mb-6 size-12" />
        <h1 id="update-heading" data-tauri-drag-region className="text-xl font-semibold tracking-tight">
          {t(required ? "update.required" : "update.checking")}
        </h1>
        <p id="update-description" className="mt-3 text-sm leading-relaxed text-muted-foreground">
          {required ? t("update.requiredDescription", { version: status.minimumVersion ?? "" }) : failed ? t("update.checkFailed") : t("update.checkDescription")}
        </p>
        {required && status.message && <p className="mt-3 whitespace-pre-wrap break-words text-sm">{status.message}</p>}
        {actionError && <p role="alert" className="mt-3 text-sm text-destructive">{actionError}</p>}
        <div className="mt-7 flex justify-end gap-3">
          <Button variant="outline" onClick={exit}>{t("update.exit")}</Button>
          {required ? <Button onClick={openUpdate}>{t("update.install")}</Button>
            : failed && <Button onClick={() => { setFailed(false); setAttempt((n) => n + 1); }}>{t("update.retry")}</Button>}
        </div>
      </section>
    </main>
  );
}
