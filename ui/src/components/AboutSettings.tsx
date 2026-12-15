import { useEffect, useState, type ReactNode } from "react";
import {
  Button,
  Card,
  Dialog,
  DialogActions,
  DialogBody,
  DialogContent,
  DialogSurface,
  DialogTitle,
  Link,
  makeStyles,
  MessageBar,
  MessageBarBody,
  ProgressBar,
  Spinner,
  Switch,
  Text,
  Title3,
  tokens,
} from "@fluentui/react-components";
import { ArrowDownloadRegular, ArrowSyncRegular } from "@fluentui/react-icons";
import { openUrl } from "@tauri-apps/plugin-opener";
import { useSettings } from "../config/store";
import { checkForUpdates, installUpdate, loadAppInfo, useUpdates } from "../updates";

const REPO = "https://github.com/duskglow/hikariterm";

/** A link that opens in the default browser, not inside the app's window. */
function WebLink({ href, children }: { href: string; children: ReactNode }) {
  return (
    <Link
      href={href}
      title={href}
      onClick={(e) => {
        e.preventDefault();
        void openUrl(href);
      }}
    >
      {children}
    </Link>
  );
}

const useStyles = makeStyles({
  heading: { display: "block", marginBottom: "4px", marginTop: "28px" },
  first: { marginTop: 0 },
  lead: { display: "block", color: tokens.colorNeutralForeground3, marginBottom: "16px", maxWidth: "720px" },
  fields: { display: "flex", flexDirection: "column", gap: "14px", maxWidth: "640px" },
  facts: { borderCollapse: "collapse", "& td": { padding: "3px 24px 3px 0" } },
  label: { color: tokens.colorNeutralForeground3 },
  row: { display: "flex", gap: "8px", alignItems: "center", flexWrap: "wrap" },
  card: { padding: "12px 14px", maxWidth: "640px" },
  notes: {
    whiteSpace: "pre-wrap",
    maxHeight: "220px",
    overflowY: "auto",
    color: tokens.colorNeutralForeground2,
    marginTop: "6px",
  },
});

export function AboutSection() {
  const styles = useStyles();
  const { config, updateConfig } = useSettings();
  const { state, info } = useUpdates();
  const [confirm, setConfirm] = useState(false);

  useEffect(() => {
    void loadAppInfo();
  }, []);

  const busy = state.kind === "checking" || state.kind === "downloading" || state.kind === "installing";

  return (
    <>
      <Title3 className={`${styles.heading} ${styles.first}`}>About HikariTerm</Title3>
      <Text className={styles.lead}>
        A terminal for local shells and SSH, with SFTP, an AI assistant and MCP.
      </Text>
      <table className={styles.facts}>
        <tbody>
          <tr>
            <td className={styles.label}>Version</td>
            <td>{info?.version ?? "…"}</td>
          </tr>
          <tr>
            <td className={styles.label}>Platform</td>
            <td>{info ? `${info.os} ${info.arch}` : "…"}</td>
          </tr>
          <tr>
            <td className={styles.label}>Author</td>
            <td>Russell Miller</td>
          </tr>
          <tr>
            <td className={styles.label}>License</td>
            <td>
              <WebLink href={`${REPO}/blob/main/LICENSE`}>Apache License 2.0</WebLink>
            </td>
          </tr>
          <tr>
            <td className={styles.label}>Website</td>
            <td>
              <WebLink href="https://hikariterm.com">hikariterm.com</WebLink>
            </td>
          </tr>
          <tr>
            <td className={styles.label}>Source</td>
            <td>
              <WebLink href={REPO}>github.com/duskglow/hikariterm</WebLink>
            </td>
          </tr>
          <tr>
            <td className={styles.label}>Problems</td>
            <td>
              <WebLink href={`${REPO}/issues`}>Report a bug or ask for a feature</WebLink>
            </td>
          </tr>
        </tbody>
      </table>

      <Title3 className={styles.heading}>Updates</Title3>
      {info?.managedExternally ? (
        <Text className={styles.lead}>
          Updating is managed externally.
          {info.packagedBy && ` Packaged by ${info.packagedBy}.`}
        </Text>
      ) : info && !info.updater ? (
        <Text className={styles.lead}>
          This build doesn't update itself. Release builds from the project's GitHub page check for new
          versions.
        </Text>
      ) : (
        <div className={styles.fields}>
          <Switch
            label="Check for updates when HikariTerm starts"
            checked={config.general.check_updates}
            onChange={(_, d) =>
              updateConfig((c) => ({ ...c, general: { ...c.general, check_updates: d.checked } }))
            }
          />
          <div className={styles.row}>
            <Button
              icon={state.kind === "checking" ? <Spinner size="tiny" /> : <ArrowSyncRegular />}
              disabled={busy || !info}
              onClick={() => void checkForUpdates()}
            >
              Check for updates
            </Button>
            {state.kind === "none" && <Text>HikariTerm is up to date.</Text>}
          </div>
          {state.kind === "error" && (
            <MessageBar intent="error">
              <MessageBarBody>
                {state.during === "install" ? "The update wasn't installed" : "Couldn't check for updates"}:{" "}
                {state.message}
              </MessageBarBody>
            </MessageBar>
          )}
          {(state.kind === "available" || state.kind === "downloading" || state.kind === "installing") && (
            <Card className={styles.card}>
              <Text weight="semibold">
                Version {state.update.version} is available (you have {state.update.currentVersion}).
              </Text>
              {state.update.body && <Text className={styles.notes}>{state.update.body}</Text>}
              {state.kind === "available" && (
                <div className={styles.row}>
                  <Button
                    appearance="primary"
                    icon={<ArrowDownloadRegular />}
                    onClick={() => setConfirm(true)}
                  >
                    Install and restart
                  </Button>
                </div>
              )}
              {state.kind === "downloading" && (
                <ProgressBar
                  value={state.total ? state.done / state.total : undefined}
                  thickness="large"
                  aria-label="Download progress"
                />
              )}
              {state.kind === "installing" && (
                <Spinner size="tiny" label="Installing…" labelPosition="after" />
              )}
            </Card>
          )}
        </div>
      )}

      <Dialog open={confirm} onOpenChange={(_, d) => setConfirm(d.open)}>
        <DialogSurface>
          <DialogBody>
            <DialogTitle>Install the update now?</DialogTitle>
            <DialogContent>
              HikariTerm will close to install the update and then start again. Open shells and SSH
              connections will be closed, and transfers in progress will stop.
            </DialogContent>
            <DialogActions>
              <Button onClick={() => setConfirm(false)}>Not now</Button>
              <Button
                appearance="primary"
                onClick={() => {
                  setConfirm(false);
                  void installUpdate();
                }}
              >
                Install and restart
              </Button>
            </DialogActions>
          </DialogBody>
        </DialogSurface>
      </Dialog>
    </>
  );
}
