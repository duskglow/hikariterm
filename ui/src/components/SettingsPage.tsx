import { useEffect, useMemo, useRef, useState } from "react";
import {
  Badge,
  Button,
  Caption1,
  Card,
  Field,
  makeStyles,
  MessageBar,
  MessageBarBody,
  Select,
  Switch,
  Tab,
  TabList,
  Text,
  Textarea,
  Title3,
  tokens,
} from "@fluentui/react-components";
import {
  AddRegular,
  ArrowImportRegular,
  DeleteRegular,
  DismissRegular,
  EyeOffRegular,
  EyeRegular,
  FolderOpenRegular,
  StarRegular,
} from "@fluentui/react-icons";
import { openPath } from "@tauri-apps/plugin-opener";
import { new_id } from "../config/ids";
import { resolveLayers } from "../config/resolve";
import { allSchemes, BUILTIN_SCHEMES, importSchemes, SYSTEM_SCHEME } from "../config/schemes";
import { useSettings } from "../config/store";
import type { ColorScheme, CustomProfile, General } from "../config/types";
import { SHORTCUT_HELP } from "../shortcuts";
import { SchemeSwatch } from "./SchemeSwatch";
import { TerminalSettingsForm, TextInput } from "./TerminalSettingsForm";
import { KeysSection, KnownHostsSection } from "./SshSettings";
import { AiSettingsSection } from "./AiSettings";
import { McpSettingsSection } from "./McpSettings";
import { AboutSection } from "./AboutSettings";

export type Section =
  | "general"
  | "terminal"
  | "profiles"
  | "schemes"
  | "keys"
  | "known-hosts"
  | "ai"
  | "mcp"
  | "keyboard"
  | "about";

const useStyles = makeStyles({
  root: {
    position: "absolute",
    inset: 0,
    display: "flex",
    backgroundColor: tokens.colorNeutralBackground1,
    zIndex: 10,
  },
  nav: {
    width: "200px",
    flexShrink: 0,
    padding: "16px 8px",
    borderRight: `1px solid ${tokens.colorNeutralStroke2}`,
    backgroundColor: tokens.colorNeutralBackground2,
  },
  main: { flexGrow: 1, overflowY: "auto", padding: "20px 32px 48px", position: "relative" },
  close: { position: "absolute", top: "12px", right: "20px", zIndex: 1 },
  heading: { display: "block", marginBottom: "4px" },
  lead: { display: "block", color: tokens.colorNeutralForeground3, marginBottom: "16px", maxWidth: "720px" },
  fields: { display: "flex", flexDirection: "column", gap: "16px", maxWidth: "520px" },
  list: { display: "flex", flexDirection: "column", gap: "8px", maxWidth: "820px" },
  card: { padding: "12px 14px" },
  cardHead: { display: "flex", alignItems: "center", gap: "8px" },
  cardTitle: { fontWeight: tokens.fontWeightSemibold, flexGrow: 1, minWidth: 0 },
  mono: {
    fontFamily: '"Cascadia Mono", Consolas, monospace',
    fontSize: "12px",
    color: tokens.colorNeutralForeground3,
    wordBreak: "break-all",
  },
  profileFields: { display: "grid", gridTemplateColumns: "1fr 1fr", gap: "10px 16px", marginTop: "10px" },
  span2: { gridColumn: "1 / -1" },
  schemes: {
    display: "grid",
    gridTemplateColumns: "repeat(auto-fill, minmax(260px, 1fr))",
    gap: "12px",
    maxWidth: "1100px",
  },
  toolbar: { display: "flex", gap: "8px", marginBottom: "16px", flexWrap: "wrap" },
  keys: { borderCollapse: "collapse", "& td": { padding: "6px 24px 6px 0" } },
  kbd: { fontFamily: '"Cascadia Mono", Consolas, monospace', whiteSpace: "nowrap" },
});

export function SettingsPage({ onClose, initialSection }: { onClose: () => void; initialSection?: Section }) {
  const styles = useStyles();
  const [section, setSection] = useState<Section>(initialSection ?? "general");
  return (
    <div className={styles.root} role="region" aria-label="Settings">
      <div className={styles.nav}>
        <TabList vertical selectedValue={section} onTabSelect={(_, d) => setSection(d.value as Section)}>
          <Tab value="general">General</Tab>
          <Tab value="terminal">Terminal</Tab>
          <Tab value="profiles">Shell profiles</Tab>
          <Tab value="schemes">Color schemes</Tab>
          <Tab value="keys">SSH keys</Tab>
          <Tab value="known-hosts">Known hosts</Tab>
          <Tab value="ai">AI assistant</Tab>
          <Tab value="mcp">Claude &amp; MCP</Tab>
          <Tab value="keyboard">Keyboard</Tab>
          <Tab value="about">About &amp; updates</Tab>
        </TabList>
      </div>
      {/* Outside the scrolling area, so it stays visible. */}
      <Button
        className={styles.close}
        appearance="subtle"
        icon={<DismissRegular />}
        aria-label="Close settings"
        onClick={onClose}
      />
      <div className={styles.main}>
        {section === "general" && <GeneralSection />}
        {section === "terminal" && <TerminalSection />}
        {section === "profiles" && <ProfilesSection />}
        {section === "schemes" && <SchemesSection />}
        {section === "keys" && <KeysSection />}
        {section === "known-hosts" && <KnownHostsSection />}
        {section === "ai" && <AiSettingsSection />}
        {section === "mcp" && <McpSettingsSection />}
        {section === "keyboard" && <KeyboardSection />}
        {section === "about" && <AboutSection />}
      </div>
    </div>
  );
}

function Header({ title, lead }: { title: string; lead?: string }) {
  const styles = useStyles();
  return (
    <>
      <Title3 className={styles.heading}>{title}</Title3>
      {lead && <Text className={styles.lead}>{lead}</Text>}
    </>
  );
}

// ------------------------------------------------------------------ general

function GeneralSection() {
  const styles = useStyles();
  const { config, updateConfig, visibleProfiles, configDir, saveError } = useSettings();
  const g = config.general;
  const setGeneral = (patch: Partial<General>) =>
    updateConfig((c) => ({ ...c, general: { ...c.general, ...patch } }));

  return (
    <>
      <Header title="General" lead="Settings are saved automatically." />
      {saveError && (
        <MessageBar intent="error" style={{ marginBottom: 16, maxWidth: 720 }}>
          <MessageBarBody>Could not save settings: {saveError}</MessageBarBody>
        </MessageBar>
      )}
      <div className={styles.fields}>
        <Field label="App theme">
          <Select value={g.theme} onChange={(_, d) => setGeneral({ theme: d.value as General["theme"] })}>
            <option value="system">Use Windows setting</option>
            <option value="light">Light</option>
            <option value="dark">Dark</option>
          </Select>
        </Field>
        <Field label="Default shell" hint="Opened at startup and by the new-tab button.">
          <Select value={g.default_profile} onChange={(_, d) => setGeneral({ default_profile: d.value })}>
            <option value="">First available ({visibleProfiles[0]?.name ?? "none"})</option>
            {visibleProfiles.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name}
              </option>
            ))}
          </Select>
        </Field>
        <Switch
          label="Open the default shell when HikariTerm starts"
          checked={g.open_on_startup}
          onChange={(_, d) => setGeneral({ open_on_startup: d.checked })}
        />
        <Switch
          label="Show the sessions sidebar (Ctrl+Shift+B)"
          checked={g.show_sidebar}
          onChange={(_, d) => setGeneral({ show_sidebar: d.checked })}
        />
        <Field
          label="Settings folder"
          hint="config.toml and sessions.toml can be edited by hand while the app is closed."
        >
          <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
            <Caption1 className={styles.mono}>{configDir ?? "Not available"}</Caption1>
            {configDir && (
              <Button
                size="small"
                icon={<FolderOpenRegular />}
                onClick={() => void openPath(configDir).catch(() => {})}
              >
                Open
              </Button>
            )}
          </div>
        </Field>
      </div>
    </>
  );
}

// ----------------------------------------------------------------- terminal

function TerminalSection() {
  const { config, updateConfig } = useSettings();
  const defaults = useMemo(() => resolveLayers([]), []);
  return (
    <>
      <Header
        title="Terminal"
        lead="Defaults for every terminal. Folders and saved sessions can override any of these from their Terminal settings."
      />
      <TerminalSettingsForm
        value={config.terminal}
        inherited={defaults}
        onChange={(terminal) => updateConfig((c) => ({ ...c, terminal }))}
      />
    </>
  );
}

// ----------------------------------------------------------------- profiles

/** Splits a command line into arguments, honoring double quotes and `\"` escapes. */
export function splitArgs(s: string): string[] {
  const out: string[] = [];
  let cur = "";
  let quoted = false;
  let has = false;
  for (let i = 0; i < s.length; i++) {
    const ch = s[i];
    if (ch === "\\" && quoted && i + 1 < s.length && (s[i + 1] === '"' || s[i + 1] === "\\")) {
      cur += s[++i];
      has = true;
    } else if (ch === '"') {
      quoted = !quoted;
      has = true;
    } else if (/\s/.test(ch) && !quoted) {
      if (has) out.push(cur);
      cur = "";
      has = false;
    } else {
      cur += ch;
      has = true;
    }
  }
  if (has) out.push(cur);
  return out;
}

export function joinArgs(args: string[]): string {
  return args
    .map((a) => (a === "" || /[\s"]/.test(a) ? `"${a.replace(/\\/g, "\\\\").replace(/"/g, '\\"')}"` : a))
    .join(" ");
}

function ProfilesSection() {
  const styles = useStyles();
  const { profiles, config, updateConfig } = useSettings();
  const defaultId = config.general.default_profile;

  const setDefault = (id: string) =>
    updateConfig((c) => ({ ...c, general: { ...c.general, default_profile: id } }));
  const toggleHidden = (id: string) =>
    updateConfig((c) => ({
      ...c,
      hidden_profiles: c.hidden_profiles.includes(id)
        ? c.hidden_profiles.filter((x) => x !== id)
        : [...c.hidden_profiles, id],
    }));
  const updateProfile = (id: string, patch: Partial<CustomProfile>) =>
    updateConfig((c) => ({ ...c, profiles: c.profiles.map((p) => (p.id === id ? { ...p, ...patch } : p)) }));
  const addProfile = () =>
    updateConfig((c) => ({
      ...c,
      profiles: [...c.profiles, { id: new_id(), name: "New profile", command: "", args: [], env: [] }],
    }));
  const removeProfile = (id: string) =>
    updateConfig((c) => ({
      ...c,
      profiles: c.profiles.filter((p) => p.id !== id),
      general: c.general.default_profile === id ? { ...c.general, default_profile: "" } : c.general,
    }));

  return (
    <>
      <Header
        title="Shell profiles"
        lead="Shells found on this computer are listed automatically. Add your own for other shells or for a shell with specific arguments."
      />
      <div className={styles.toolbar}>
        <Button icon={<AddRegular />} onClick={addProfile}>
          Add profile
        </Button>
      </div>
      <div className={styles.list}>
        {profiles.map((p) => {
          const custom = config.profiles.find((c) => c.id === p.id);
          return (
            <Card key={p.id} className={styles.card}>
              <div className={styles.cardHead}>
                <span className={styles.cardTitle} style={{ opacity: p.hidden ? 0.55 : 1 }}>
                  {p.name}
                </span>
                {p.id === defaultId && <Badge appearance="tint">Default</Badge>}
                <Badge appearance="outline" color={p.source === "custom" ? "brand" : "informative"}>
                  {p.source === "custom" ? "Custom" : "Detected"}
                </Badge>
                {p.id !== defaultId && !p.hidden && (
                  <Button
                    size="small"
                    appearance="subtle"
                    icon={<StarRegular />}
                    onClick={() => setDefault(p.id)}
                  >
                    Make default
                  </Button>
                )}
                {p.source === "detected" ? (
                  <Button
                    size="small"
                    appearance="subtle"
                    icon={p.hidden ? <EyeRegular /> : <EyeOffRegular />}
                    onClick={() => toggleHidden(p.id)}
                  >
                    {p.hidden ? "Show" : "Hide"}
                  </Button>
                ) : (
                  <Button
                    size="small"
                    appearance="subtle"
                    icon={<DeleteRegular />}
                    aria-label={`Delete ${p.name}`}
                    onClick={() => removeProfile(p.id)}
                  />
                )}
              </div>
              {!custom && <div className={styles.mono}>{joinArgs([p.command, ...p.args])}</div>}
              {custom && (
                <div className={styles.profileFields}>
                  <Field label="Name">
                    <TextInput value={custom.name} onCommit={(name) => updateProfile(custom.id, { name })} />
                  </Field>
                  <Field label="Program" hint="Full path, or a program on PATH">
                    <TextInput
                      value={custom.command}
                      onCommit={(command) => updateProfile(custom.id, { command })}
                    />
                  </Field>
                  <Field label="Arguments" hint='Use quotes for arguments with spaces: -d "My Distro"'>
                    <TextInput
                      value={joinArgs(custom.args)}
                      onCommit={(v) => updateProfile(custom.id, { args: splitArgs(v) })}
                    />
                  </Field>
                  <Field label="Starting directory">
                    <TextInput
                      value={custom.cwd ?? ""}
                      onCommit={(v) => updateProfile(custom.id, { cwd: v.trim() || undefined })}
                    />
                  </Field>
                  <Field
                    className={styles.span2}
                    label="Environment variables"
                    hint="One NAME=value per line"
                  >
                    <EnvEditor
                      value={custom.env.map((e) => `${e.name}=${e.value}`).join("\n")}
                      onCommit={(text) =>
                        updateProfile(custom.id, {
                          env: text
                            .split(/\r?\n/)
                            .map((l) => l.trim())
                            .filter((l) => l.includes("="))
                            .map((l) => ({
                              name: l.slice(0, l.indexOf("=")).trim(),
                              value: l.slice(l.indexOf("=") + 1),
                            }))
                            .filter((e) => e.name.length > 0 && !e.name.includes("=")),
                        })
                      }
                    />
                  </Field>
                </div>
              )}
            </Card>
          );
        })}
      </div>
    </>
  );
}

function EnvEditor({ value, onCommit }: { value: string; onCommit: (v: string) => void }) {
  const [text, setText] = useState(value);
  useEffect(() => setText(value), [value]);
  return (
    <Textarea
      value={text}
      resize="vertical"
      textarea={{ style: { fontFamily: '"Cascadia Mono", Consolas, monospace' } }}
      onChange={(_, d) => setText(d.value)}
      onBlur={() => text !== value && onCommit(text)}
    />
  );
}

// ------------------------------------------------------------------ schemes

function SchemesSection() {
  const styles = useStyles();
  const { config, updateConfig } = useSettings();
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [paste, setPaste] = useState<string | null>(null);
  const fileRef = useRef<HTMLInputElement>(null);
  const schemes = allSchemes(config.color_schemes);
  const current = config.terminal.color_scheme ?? SYSTEM_SCHEME;
  const builtinNames = new Set(BUILTIN_SCHEMES.map((s) => s.name));

  const addSchemes = (list: ColorScheme[]) => {
    updateConfig((c) => {
      const names = new Set(list.map((s) => s.name));
      return { ...c, color_schemes: [...c.color_schemes.filter((s) => !names.has(s.name)), ...list] };
    });
    setError(null);
    setNotice(`Imported ${list.map((s) => `“${s.name}”`).join(", ")}.`);
  };

  const importText = (text: string, name: string) => {
    try {
      addSchemes(importSchemes(text, name));
    } catch (e) {
      setNotice(null);
      setError(e instanceof Error ? e.message : String(e));
    }
  };

  const onFile = async (file: File) => {
    if (file.size > 1024 * 1024) {
      setNotice(null);
      setError("Color scheme file is too large (max 1 MB).");
      return;
    }
    importText(await file.text(), file.name.replace(/\.[^.]+$/, ""));
  };

  const applyScheme = (name: string) =>
    updateConfig((c) => ({ ...c, terminal: { ...c.terminal, color_scheme: name } }));
  const removeScheme = (name: string) =>
    updateConfig((c) => ({
      ...c,
      color_schemes: c.color_schemes.filter((s) => s.name !== name),
      terminal: c.terminal.color_scheme === name ? { ...c.terminal, color_scheme: undefined } : c.terminal,
    }));

  return (
    <>
      <Header
        title="Color schemes"
        lead="Pick the default scheme, or import schemes from Windows Terminal (JSON) or iTerm2 (.itermcolors)."
      />
      <div className={styles.toolbar}>
        <Button icon={<ArrowImportRegular />} onClick={() => fileRef.current?.click()}>
          Import file…
        </Button>
        <Button onClick={() => setPaste(paste === null ? "" : null)}>
          {paste === null ? "Paste Windows Terminal JSON…" : "Cancel paste"}
        </Button>
        <Button
          appearance={current === SYSTEM_SCHEME ? "primary" : "secondary"}
          onClick={() => applyScheme(SYSTEM_SCHEME)}
        >
          Follow app theme
        </Button>
        <input
          ref={fileRef}
          type="file"
          accept=".json,.itermcolors,.xml"
          hidden
          onChange={(e) => {
            const f = e.target.files?.[0];
            if (f) void onFile(f);
            e.target.value = "";
          }}
        />
      </div>
      {paste !== null && (
        <div style={{ maxWidth: 720, marginBottom: 16 }}>
          <Textarea
            value={paste}
            onChange={(_, d) => setPaste(d.value)}
            placeholder='{ "name": "My Scheme", "background": "#1e1e1e", ... }'
            resize="vertical"
            style={{ width: "100%", minHeight: 140 }}
            textarea={{ style: { fontFamily: '"Cascadia Mono", Consolas, monospace' } }}
          />
          <Button
            appearance="primary"
            style={{ marginTop: 8 }}
            disabled={!paste.trim()}
            onClick={() => {
              importText(paste, "Imported scheme");
              setPaste(null);
            }}
          >
            Import
          </Button>
        </div>
      )}
      {error && (
        <MessageBar intent="error" style={{ marginBottom: 16, maxWidth: 720 }}>
          <MessageBarBody>{error}</MessageBarBody>
        </MessageBar>
      )}
      {notice && (
        <MessageBar intent="success" style={{ marginBottom: 16, maxWidth: 720 }}>
          <MessageBarBody>{notice}</MessageBarBody>
        </MessageBar>
      )}
      <div className={styles.schemes}>
        {schemes.map((s) => {
          const custom = config.color_schemes.some((c) => c.name === s.name);
          return (
            <Card key={s.name} className={styles.card}>
              <div className={styles.cardHead}>
                <span className={styles.cardTitle}>{s.name}</span>
                {custom && (
                  <Badge appearance="outline" color="brand">
                    {builtinNames.has(s.name) ? "Replaced" : "Imported"}
                  </Badge>
                )}
                {current === s.name ? (
                  <Badge appearance="tint">Default</Badge>
                ) : (
                  <Button size="small" appearance="subtle" onClick={() => applyScheme(s.name)}>
                    Use
                  </Button>
                )}
                {custom && (
                  <Button
                    size="small"
                    appearance="subtle"
                    icon={<DeleteRegular />}
                    aria-label={`Delete ${s.name}`}
                    onClick={() => removeScheme(s.name)}
                  />
                )}
              </div>
              <SchemeSwatch scheme={s} />
            </Card>
          );
        })}
      </div>
    </>
  );
}

// ----------------------------------------------------------------- keyboard

function KeyboardSection() {
  const styles = useStyles();
  return (
    <>
      <Header title="Keyboard" lead="Shortcuts are fixed for now; customizing them is planned." />
      <table className={styles.keys}>
        <tbody>
          {SHORTCUT_HELP.map(([keys, what]) => (
            <tr key={keys}>
              <td className={styles.kbd}>{keys}</td>
              <td>{what}</td>
            </tr>
          ))}
          <tr>
            <td className={styles.kbd}>Right-click</td>
            <td>Copy the selection, or paste (configurable under Terminal)</td>
          </tr>
          <tr>
            <td className={styles.kbd}>Middle-click a tab</td>
            <td>Close the tab</td>
          </tr>
        </tbody>
      </table>
    </>
  );
}
