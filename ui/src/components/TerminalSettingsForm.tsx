import { useEffect, useState, type ReactNode } from "react";
import {
  Button,
  Caption1,
  Combobox,
  Input,
  makeStyles,
  Option,
  Select,
  SpinButton,
  Subtitle2,
  Switch,
  tokens,
} from "@fluentui/react-components";
import { ArrowResetRegular } from "@fluentui/react-icons";
import type { Resolved } from "../config/resolve";
import { withSetting } from "../config/resolve";
import { allSchemes, findScheme, SYSTEM_SCHEME } from "../config/schemes";
import { useMonospaceFonts, useSettings } from "../config/store";
import type { TerminalKey, TerminalSettings } from "../config/types";
import { SchemeSwatch } from "./SchemeSwatch";

const useStyles = makeStyles({
  form: { display: "flex", flexDirection: "column", gap: "4px", maxWidth: "720px" },
  group: { marginTop: "16px", marginBottom: "4px" },
  row: {
    display: "grid",
    gridTemplateColumns: "200px minmax(0, 1fr) 32px",
    alignItems: "center",
    columnGap: "12px",
    paddingBlock: "6px",
    paddingInlineStart: "10px",
    borderInlineStartWidth: "2px",
    borderInlineStartStyle: "solid",
    borderInlineStartColor: "transparent",
  },
  overridden: { borderInlineStartColor: tokens.colorBrandStroke1 },
  label: { display: "flex", flexDirection: "column" },
  hint: { color: tokens.colorNeutralForeground3 },
  control: { minWidth: 0, maxWidth: "360px" },
});

interface FormProps {
  /** The settings stored on the layer being edited (only its overrides). */
  value: TerminalSettings;
  /** Resolved settings from the layers below this one. */
  inherited: Resolved;
  onChange: (next: TerminalSettings) => void;
}

const WEIGHTS = ["normal", "bold", "100", "200", "300", "400", "500", "600", "700", "800", "900"];

export function TerminalSettingsForm({ value, inherited, onChange }: FormProps) {
  const styles = useStyles();
  const { config, dark } = useSettings();
  const fonts = useMonospaceFonts();
  const schemes = allSchemes(config.color_schemes);

  /** Value shown for a key: this layer's own, else the inherited one. */
  const get = <K extends TerminalKey>(k: K) =>
    (value[k] ?? inherited.values[k]) as NonNullable<TerminalSettings[K]>;
  const set =
    <K extends TerminalKey>(k: K) =>
    (v: TerminalSettings[K] | undefined) =>
      onChange(withSetting(value, k, v));

  const row = (k: TerminalKey, label: string, control: ReactNode) => {
    const own = value[k] !== undefined;
    const shown = String(inherited.values[k]);
    return (
      <div key={k} className={`${styles.row} ${own ? styles.overridden : ""}`}>
        <div className={styles.label}>
          <span>{label}</span>
          <Caption1 className={styles.hint}>
            {own ? `Overrides ${inherited.sources[k]} (${truncate(shown)})` : `From ${inherited.sources[k]}`}
          </Caption1>
        </div>
        <div className={styles.control}>{control}</div>
        {own ? (
          <Button
            appearance="subtle"
            size="small"
            icon={<ArrowResetRegular />}
            title={`Reset to ${inherited.sources[k]} value`}
            aria-label={`Reset ${label}`}
            onClick={() => set(k)(undefined)}
          />
        ) : (
          <span />
        )}
      </div>
    );
  };

  const num = (k: TerminalKey, label: string, min: number, max: number, step = 1, decimals = 0) =>
    row(
      k,
      label,
      <NumberInput
        value={get(k) as number}
        min={min}
        max={max}
        step={step}
        decimals={decimals}
        onCommit={set(k)}
      />,
    );

  const select = <K extends TerminalKey>(k: K, label: string, options: [string, string][]) =>
    row(
      k,
      label,
      <Select value={String(get(k))} onChange={(_, d) => set(k)(d.value as TerminalSettings[K])}>
        {options.map(([v, text]) => (
          <option key={v} value={v}>
            {text}
          </option>
        ))}
      </Select>,
    );

  const toggle = (k: TerminalKey, label: string) =>
    row(k, label, <Switch checked={Boolean(get(k))} onChange={(_, d) => set(k)(d.checked as never)} />);

  const scheme = findScheme(get("color_scheme"), config.color_schemes, dark);

  return (
    <div className={styles.form}>
      <Subtitle2 className={styles.group}>Font</Subtitle2>
      {row(
        "font_family",
        "Font family",
        <FontPicker value={get("font_family")} fonts={fonts} onCommit={set("font_family")} />,
      )}
      {num("font_size", "Font size", 6, 72, 0.5, 1)}
      {select(
        "font_weight",
        "Font weight",
        WEIGHTS.map((w) => [w, w]),
      )}
      {select(
        "font_weight_bold",
        "Bold font weight",
        WEIGHTS.map((w) => [w, w]),
      )}
      {num("line_height", "Line height", 0.8, 3, 0.05, 2)}
      {num("letter_spacing", "Letter spacing (px)", -5, 20, 0.5, 1)}

      <Subtitle2 className={styles.group}>Colors</Subtitle2>
      {row(
        "color_scheme",
        "Color scheme",
        <div>
          <Select value={get("color_scheme")} onChange={(_, d) => set("color_scheme")(d.value)}>
            <option value={SYSTEM_SCHEME}>Follow app theme</option>
            {schemes.map((s) => (
              <option key={s.name} value={s.name}>
                {s.name}
              </option>
            ))}
          </Select>
          <SchemeSwatch scheme={scheme} compact />
        </div>,
      )}
      {toggle("bold_is_bright", "Show bold text in bright colors")}
      {num("minimum_contrast_ratio", "Minimum contrast ratio", 1, 21, 0.5, 1)}

      <Subtitle2 className={styles.group}>Cursor</Subtitle2>
      {select("cursor_style", "Cursor shape", [
        ["bar", "Bar"],
        ["block", "Block"],
        ["underline", "Underline"],
      ])}
      {toggle("cursor_blink", "Blinking cursor")}

      <Subtitle2 className={styles.group}>Behavior</Subtitle2>
      {num("scrollback", "Scrollback lines", 0, 1_000_000, 1000)}
      {select("bell", "Bell", [
        ["visual", "Flash the terminal"],
        ["sound", "Play a sound"],
        ["none", "Do nothing"],
      ])}
      {toggle("copy_on_select", "Copy text when selected")}
      {select("right_click", "Right-click", [
        ["copy-paste", "Copy selection, or paste"],
        ["paste", "Always paste"],
        ["none", "Do nothing"],
      ])}
      {row(
        "word_separators",
        "Word separators",
        <TextInput value={get("word_separators")} onCommit={set("word_separators")} />,
      )}

      <Subtitle2 className={styles.group}>Layout</Subtitle2>
      {num("padding", "Padding (px)", 0, 64, 1)}
    </div>
  );
}

function truncate(s: string, n = 40) {
  return s.length > n ? `${s.slice(0, n - 1)}…` : s;
}

/** SpinButton that commits on step, Enter or blur, never on every keystroke. */
function NumberInput(props: {
  value: number;
  min: number;
  max: number;
  step: number;
  decimals: number;
  onCommit: (v: number) => void;
}) {
  const { value, min, max, step, decimals, onCommit } = props;
  return (
    <SpinButton
      value={value}
      min={min}
      max={max}
      step={step}
      precision={decimals}
      displayValue={value.toFixed(decimals)}
      onChange={(_, d) => {
        let v = d.value ?? (d.displayValue !== undefined ? parseFloat(d.displayValue) : NaN);
        if (Number.isFinite(v)) {
          if (decimals === 0) v = Math.round(v);
          onCommit(Math.min(max, Math.max(min, v)));
        }
      }}
    />
  );
}

export function TextInput({ value, onCommit }: { value: string; onCommit: (v: string) => void }) {
  const [text, setText] = useState(value);
  useEffect(() => setText(value), [value]);
  return (
    <Input
      value={text}
      onChange={(_, d) => setText(d.value)}
      onBlur={() => text !== value && onCommit(text)}
      onKeyDown={(e) => e.key === "Enter" && text !== value && onCommit(text)}
    />
  );
}

/** Free-text font family with installed monospace fonts as suggestions. */
function FontPicker({
  value,
  fonts,
  onCommit,
}: {
  value: string;
  fonts: string[];
  onCommit: (v: string) => void;
}) {
  const [text, setText] = useState(value);
  useEffect(() => setText(value), [value]);
  const matches = fonts.filter((f) => f.toLowerCase().includes(text.toLowerCase()) || text === value);
  const commit = (v: string) => {
    const t = v.trim();
    if (t && t !== value) onCommit(t);
  };
  return (
    <Combobox
      freeform
      value={text}
      placeholder="Font family"
      onChange={(e) => setText(e.target.value)}
      onOptionSelect={(_, d) => {
        if (d.optionText) {
          setText(d.optionText);
          commit(d.optionText);
        }
      }}
      onBlur={() => commit(text)}
      onKeyDown={(e) => e.key === "Enter" && commit(text)}
    >
      {matches.map((f) => (
        <Option key={f} text={f}>
          <span style={{ fontFamily: `"${f}"` }}>{f}</span>
        </Option>
      ))}
    </Combobox>
  );
}
