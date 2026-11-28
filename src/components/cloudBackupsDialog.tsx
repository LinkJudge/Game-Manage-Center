import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { Cloud, Download, Loader2, RefreshCw } from "lucide-react";
import { errText, localeTag, useI18n } from "@/i18n";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { LineSave, LineTrainer } from "@/components/lineIcon";
import { SearchField } from "@/components/searchField";

type BackupKind = "save" | "trainer";

interface CloudBackupEntry {
  path: string;
  size: number;
  modified: string | null;
  kind: BackupKind;
}

const DAV = "settings.extensions.webdav.";

function displayBackup(entry: CloudBackupEntry) {
  const file = entry.path.slice(entry.path.lastIndexOf("/") + 1);
  const stem = file.replace(/\.zip$/i, "");
  const remoteTime = Date.parse(entry.modified ?? "");
  if (entry.kind === "trainer") {
    const label = stem.replace(/__[0-9a-f]{64}$/i, "");
    const [title, ...packageParts] = label.split("__");
    return { title, detail: packageParts.join(" · "), file, time: remoteTime };
  }

  const match = stem.match(/^(.*)__(\d{4}-\d{2}-\d{2})_(\d{2}-\d{2}(?:-\d{2})?)(?:_\d+)?$/);
  if (!match) return { title: stem, detail: "", file, time: remoteTime };
  const backupTime = Date.parse(`${match[2]}T${match[3].replace(/-/g, ":")}`);
  return { title: match[1], detail: "", file, time: Number.isFinite(backupTime) ? backupTime : remoteTime };
}

function formatSize(bytes: number, number: Intl.NumberFormat) {
  if (bytes <= 0) return "—";
  if (bytes >= 1024 ** 3) return `${number.format(bytes / 1024 ** 3)} GB`;
  if (bytes >= 1024 ** 2) return `${number.format(bytes / 1024 ** 2)} MB`;
  if (bytes >= 1024) return `${number.format(bytes / 1024)} KB`;
  return `${number.format(bytes)} B`;
}

export function CloudBackupsDialog({ onClose, downloading, onDownload }: {
  onClose: () => void;
  downloading: string | null;
  onDownload: (path: string, kind: BackupKind) => void;
}) {
  const { t, lang } = useI18n();
  const [kind, setKind] = useState<BackupKind | null>(null);
  const [search, setSearch] = useState("");
  const query = useQuery({
    queryKey: ["cloud-backups"],
    queryFn: () => invoke<CloudBackupEntry[]>("list_cloud_backups"),
    retry: false,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
    gcTime: 0,
  });
  const entries = query.data ?? [];
  const counts = { save: entries.filter((entry) => entry.kind === "save").length, trainer: 0 };
  counts.trainer = entries.length - counts.save;
  const selected = kind ?? (counts.save === 0 && counts.trainer > 0 ? "trainer" : "save");
  const term = search.trim().toLocaleLowerCase();
  const rows = entries.filter((entry) => entry.kind === selected)
    .map((entry) => ({ entry, ...displayBackup(entry) }))
    .filter(({ file, title, detail }) => `${title} ${detail} ${file}`.toLocaleLowerCase().includes(term))
    .sort((a, b) => (Number.isFinite(b.time) ? b.time : -Infinity) - (Number.isFinite(a.time) ? a.time : -Infinity)
      || a.title.localeCompare(b.title));
  const locale = localeTag(lang);
  const date = new Intl.DateTimeFormat(locale, { dateStyle: "medium" });
  const clock = new Intl.DateTimeFormat(locale, { timeStyle: "short" });
  const number = new Intl.NumberFormat(locale, { maximumFractionDigits: 1 });
  const columns = "grid grid-cols-[minmax(0,1fr)_auto] gap-x-3 sm:grid-cols-[minmax(0,1fr)_8rem_4.5rem_8rem]";

  return (
    <Dialog open onOpenChange={(open) => { if (!open) onClose(); }}>
      <DialogContent className="max-h-[calc(100dvh-2rem)] grid-rows-[auto_auto_minmax(0,1fr)] overflow-hidden p-5 sm:max-w-[44rem]">
        <DialogHeader className="pr-8">
          <DialogTitle className="flex items-center gap-2 text-lg">
            <Cloud className="size-5 text-primary" aria-hidden /> {t(DAV + "browseTitle")}
          </DialogTitle>
          <DialogDescription>{t(DAV + "browseDesc")}</DialogDescription>
        </DialogHeader>

        <div className="flex flex-wrap items-center gap-2">
          <div className="flex w-fit gap-0.5 rounded-xl border bg-muted/60 p-0.5">
            {([["save", LineSave, "kindSave"], ["trainer", LineTrainer, "kindTrainer"]] as const)
              .map(([id, Icon, label]) => (
                <Button key={id} size="sm" variant={selected === id ? "outline" : "ghost"}
                  aria-pressed={selected === id} onClick={() => setKind(id)}>
                  <Icon className="size-4" aria-hidden />
                  {t(DAV + label)}
                  <span className="min-w-4 tabular-nums text-muted-foreground">{counts[id]}</span>
                </Button>
              ))}
          </div>
          <div className="order-last flex basis-full sm:order-none sm:min-w-40 sm:flex-1 sm:basis-auto">
            <SearchField value={search} onValueChange={setSearch} placeholder={t(DAV + "search")} />
          </div>
          <Button variant="ghost" size="icon" aria-label={t("common.refresh")} title={t("common.refresh")}
            disabled={query.isFetching} onClick={() => void query.refetch()}>
            {query.isFetching ? <Loader2 className="animate-spin" /> : <RefreshCw />}
          </Button>
        </div>

        <div className="min-h-0 overflow-y-auto overscroll-contain rounded-xl border bg-background/50"
          aria-busy={query.isFetching}>
          {query.isError && (
            <div role="alert" className="px-4 py-5 text-sm">
              <p className="font-medium text-destructive">{t(DAV + "browseFailed")}</p>
              <p className="mt-1 break-words text-xs text-muted-foreground">{errText(query.error)}</p>
            </div>
          )}
          {query.isPending && (
            <p role="status" className="px-4 py-10 text-center text-muted-foreground">{t(DAV + "browseLoading")}</p>
          )}
          {!query.isError && !query.isPending && rows.length === 0 && (
            <p role="status" className="px-4 py-10 text-center text-muted-foreground">
              {t(DAV + (term && counts[selected] ? "searchEmpty" : "browseEmpty"))}
            </p>
          )}
          {rows.length > 0 && (
            <>
              <div className={`${columns} sticky top-0 z-10 hidden border-b bg-popover px-3 py-2 text-xs text-muted-foreground sm:grid`}>
                <span>{t(DAV + "columnName")}</span>
                <span>{t(DAV + "columnDate")}</span>
                <span>{t(DAV + "columnSize")}</span>
              </div>
              <ul className="divide-y">
                {rows.map(({ entry, title, detail, file, time }) => {
                  const busy = downloading === entry.path;
                  const Icon = entry.kind === "save" ? LineSave : LineTrainer;
                  return (
                    <li key={entry.path} className={`${columns} items-center px-3 py-2.5`}>
                      <div className="flex min-w-0 items-center gap-2.5">
                        <span className="grid size-8 shrink-0 place-items-center rounded-lg bg-muted text-muted-foreground">
                          <Icon className="size-4" aria-hidden />
                        </span>
                        <div className="min-w-0">
                          <p className="truncate font-medium" title={file}>{title}</p>
                          {detail && <p className="truncate text-xs text-muted-foreground" title={detail}>{detail}</p>}
                        </div>
                      </div>
                      <div className="col-start-1 mt-1 pl-10 text-xs tabular-nums text-muted-foreground sm:col-auto sm:mt-0 sm:pl-0">
                        {Number.isFinite(time) ? (
                          <time dateTime={new Date(time).toISOString()}>
                            <span className="sm:block">{date.format(time)}</span>{" "}
                            <span>{clock.format(time)}</span>
                          </time>
                        ) : "—"}
                        <span className="sm:hidden"> · {formatSize(entry.size, number)}</span>
                      </div>
                      <span className="hidden text-xs tabular-nums text-muted-foreground sm:block">
                        {formatSize(entry.size, number)}
                      </span>
                      <Button variant="outline" size="sm"
                        className="col-start-2 row-start-1 row-span-2 justify-self-end sm:col-auto sm:row-auto"
                        disabled={downloading !== null} onClick={() => onDownload(entry.path, entry.kind)}>
                        {busy ? <Loader2 className="animate-spin" /> : <Download />}
                        {t(DAV + (busy ? "downloading" : entry.kind === "save" ? "download" : "restoreTrainer"))}
                      </Button>
                    </li>
                  );
                })}
              </ul>
            </>
          )}
        </div>
      </DialogContent>
    </Dialog>
  );
}
