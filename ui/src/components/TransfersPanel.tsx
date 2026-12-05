import { Button, Caption1, makeStyles, ProgressBar, Text, tokens, Tooltip } from "@fluentui/react-components";
import {
  ArrowDownloadRegular,
  ArrowUploadRegular,
  DismissRegular,
  FolderOpenRegular,
  StopRegular,
} from "@fluentui/react-icons";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { formatBytes, isFinished, useTransfers, type TransferView } from "../transfers";

const useStyles = makeStyles({
  root: {
    height: "200px",
    flexShrink: 0,
    display: "flex",
    flexDirection: "column",
    borderTop: `1px solid ${tokens.colorNeutralStroke2}`,
    backgroundColor: tokens.colorNeutralBackground2,
  },
  head: { display: "flex", alignItems: "center", gap: "8px", padding: "4px 8px 4px 12px" },
  title: { fontWeight: tokens.fontWeightSemibold, flexGrow: 1 },
  list: { overflowY: "auto", flexGrow: 1, padding: "0 8px 8px" },
  row: {
    display: "grid",
    gridTemplateColumns: "20px minmax(0, 1fr) auto",
    alignItems: "center",
    columnGap: "10px",
    padding: "6px 4px",
    borderBottom: `1px solid ${tokens.colorNeutralStroke3}`,
  },
  main: { minWidth: 0, display: "flex", flexDirection: "column", gap: "3px" },
  name: { overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" },
  detail: {
    color: tokens.colorNeutralForeground3,
    overflow: "hidden",
    textOverflow: "ellipsis",
    whiteSpace: "nowrap",
  },
  error: { color: tokens.colorPaletteRedForeground1 },
  empty: { color: tokens.colorNeutralForeground3, padding: "12px 4px" },
});

function describe(t: TransferView): string {
  const files = t.filesTotal > 1 ? ` · ${t.filesDone} of ${t.filesTotal} files` : "";
  const skipped = t.skipped ? ` · ${t.skipped} skipped` : "";
  switch (t.state) {
    case "queued":
      return "Waiting…";
    case "running":
      return `${formatBytes(t.bytes)} of ${formatBytes(t.total)}${files}${t.speed > 0 ? ` · ${formatBytes(t.speed)}/s` : ""}`;
    case "done":
      return `Done · ${formatBytes(t.total)}${files}${skipped}`;
    case "skipped":
      return "Skipped (already exists)";
    case "cancelled":
      return "Cancelled";
    case "failed":
      return "Failed";
  }
}

export function TransfersPanel() {
  const styles = useStyles();
  const { transfers, active, cancel, clearFinished, setPanelOpen } = useTransfers();

  return (
    <section className={styles.root} aria-label="Transfers">
      <div className={styles.head}>
        <span className={styles.title}>Transfers{active ? ` (${active} active)` : ""}</span>
        <Button
          size="small"
          appearance="subtle"
          disabled={transfers.every((t) => !isFinished(t))}
          onClick={clearFinished}
        >
          Clear finished
        </Button>
        <Button
          size="small"
          appearance="subtle"
          icon={<DismissRegular />}
          aria-label="Hide transfers"
          onClick={() => setPanelOpen(false)}
        />
      </div>
      <div className={styles.list}>
        {transfers.length === 0 && (
          <Text className={styles.empty}>
            No transfers yet. Drop files on an SSH terminal or use the Files panel to upload or download.
          </Text>
        )}
        {transfers.map((t) => {
          const fraction = t.total > 0 ? t.bytes / t.total : t.state === "done" ? 1 : 0;
          const where = t.direction === "upload" ? `to ${t.destination}` : `to ${t.destination}`;
          return (
            <div key={t.id} className={styles.row}>
              {t.direction === "upload" ? <ArrowUploadRegular /> : <ArrowDownloadRegular />}
              <div className={styles.main}>
                <Text className={styles.name} title={t.source}>
                  {t.name} <Caption1 className={styles.detail}>{where}</Caption1>
                </Text>
                {!isFinished(t) && (
                  <ProgressBar
                    value={t.state === "queued" ? undefined : fraction}
                    thickness="medium"
                    shape="rounded"
                  />
                )}
                <Caption1 className={t.state === "failed" ? styles.error : styles.detail}>
                  {describe(t)}
                  {t.error ? `: ${t.error}` : ""}
                </Caption1>
              </div>
              <div>
                {!isFinished(t) && (
                  <Tooltip content="Cancel" relationship="label">
                    <Button
                      size="small"
                      appearance="subtle"
                      icon={<StopRegular />}
                      onClick={() => cancel(t.id)}
                    />
                  </Tooltip>
                )}
                {t.state === "done" && t.direction === "download" && t.result && (
                  <Tooltip content="Show in folder" relationship="label">
                    <Button
                      size="small"
                      appearance="subtle"
                      icon={<FolderOpenRegular />}
                      onClick={() => void revealItemInDir(t.result!).catch(() => {})}
                    />
                  </Tooltip>
                )}
              </div>
            </div>
          );
        })}
      </div>
    </section>
  );
}
