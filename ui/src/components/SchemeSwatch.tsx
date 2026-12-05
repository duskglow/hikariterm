import { makeStyles, tokens } from "@fluentui/react-components";
import type { ColorScheme } from "../config/types";

const useStyles = makeStyles({
  root: {
    borderRadius: tokens.borderRadiusMedium,
    border: `1px solid ${tokens.colorNeutralStroke2}`,
    padding: "8px 10px",
    fontFamily: '"Cascadia Mono", Consolas, monospace',
    fontSize: "12px",
    lineHeight: "18px",
  },
  compact: { marginTop: "6px", padding: "6px 8px" },
  chips: { display: "flex", gap: "3px", marginTop: "6px" },
  chip: { width: "16px", height: "12px", borderRadius: "2px" },
});

const ORDER = ["black", "red", "green", "yellow", "blue", "magenta", "cyan", "white"] as const;

/** Small live preview of a color scheme: sample text plus the 16 ANSI colors. */
export function SchemeSwatch({ scheme, compact }: { scheme: ColorScheme; compact?: boolean }) {
  const styles = useStyles();
  return (
    <div
      className={`${styles.root} ${compact ? styles.compact : ""}`}
      style={{ background: scheme.background, color: scheme.foreground }}
    >
      <div>
        <span style={{ color: scheme.green }}>user@host</span>:
        <span style={{ color: scheme.blue }}>~/src</span>$ <span style={{ color: scheme.yellow }}>git</span>{" "}
        status <span style={{ background: scheme.cursor, color: scheme.background }}> </span>
      </div>
      {!compact && (
        <div>
          <span style={{ color: scheme.red }}>error:</span> build failed{" "}
          <span style={{ color: scheme.magenta }}>0x1f</span> <span style={{ color: scheme.cyan }}>ok</span>
        </div>
      )}
      <div className={styles.chips}>
        {ORDER.map((c) => (
          <span key={c} className={styles.chip} style={{ background: scheme[c] }} title={c} />
        ))}
      </div>
      <div className={styles.chips} style={{ marginTop: 3 }}>
        {ORDER.map((c) => (
          <span
            key={c}
            className={styles.chip}
            style={{ background: scheme[`bright_${c}`] }}
            title={`bright ${c}`}
          />
        ))}
      </div>
    </div>
  );
}
