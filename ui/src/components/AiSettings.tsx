import { useEffect, useState } from "react";
import {
  Badge,
  Button,
  Caption1,
  Card,
  Combobox,
  Field,
  Input,
  makeStyles,
  Menu,
  MenuItem,
  MenuList,
  MenuPopover,
  MenuTrigger,
  MessageBar,
  MessageBarBody,
  Option,
  Select,
  SpinButton,
  Spinner,
  Switch,
  Text,
  Title3,
  tokens,
} from "@fluentui/react-components";
import { AddRegular, ArrowSyncRegular, DeleteRegular, StarRegular } from "@fluentui/react-icons";
import { api } from "../api";
import { BUILTIN_PRESETS } from "../ai/presets";
import { new_id } from "../config/ids";
import { useSettings } from "../config/store";
import type { AiProvider, AiProviderKind, AiSettings as AiSettingsT } from "../config/types";
import { isLocalAddress } from "../paste";
import { TextInput } from "./TerminalSettingsForm";

const useStyles = makeStyles({
  heading: { display: "block", marginBottom: "4px", marginTop: "24px" },
  first: { marginTop: 0 },
  lead: { display: "block", color: tokens.colorNeutralForeground3, marginBottom: "16px", maxWidth: "760px" },
  list: { display: "flex", flexDirection: "column", gap: "10px", maxWidth: "860px" },
  card: { padding: "12px 14px", display: "flex", flexDirection: "column", gap: "10px" },
  head: { display: "flex", alignItems: "center", gap: "8px" },
  title: { fontWeight: tokens.fontWeightSemibold, flexGrow: 1 },
  grid: { display: "grid", gridTemplateColumns: "1fr 1fr", gap: "10px 16px", alignItems: "start" },
  row: { display: "flex", gap: "8px", alignItems: "center" },
  fields: { display: "flex", flexDirection: "column", gap: "14px", maxWidth: "560px" },
  hint: { color: tokens.colorNeutralForeground3 },
  preset: {
    display: "grid",
    gridTemplateColumns: "200px minmax(0, 1fr) 32px",
    gap: "8px",
    alignItems: "center",
    maxWidth: "860px",
  },
});

const TEMPLATES: Record<AiProviderKind, Omit<AiProvider, "id">> = {
  anthropic: { name: "Claude", kind: "anthropic", base_url: "", model: "claude-opus-5-5" },
  openai: { name: "OpenAI-compatible", kind: "openai", base_url: "https://api.openai.com/v1", model: "" },
  ollama: { name: "Ollama (local)", kind: "ollama", base_url: "", model: "" },
};

const KIND_LABEL: Record<AiProviderKind, string> = {
  anthropic: "Anthropic Claude",
  openai: "OpenAI-compatible",
  ollama: "Ollama",
};

const DEFAULT_URL: Record<AiProviderKind, string> = {
  anthropic: "https://api.anthropic.com",
  openai: "https://api.openai.com/v1",
  ollama: "http://127.0.0.1:11434",
};

function isRemoteHttp(baseUrl: string, kind: AiProviderKind): boolean {
  const effective = baseUrl.trim() || DEFAULT_URL[kind];
  if (isLocalAddress(baseUrl, kind)) return false;
  try {
    return new URL(effective).protocol === "http:";
  } catch {
    return false;
  }
}

export function AiSettingsSection() {
  const styles = useStyles();
  const { config, updateConfig } = useSettings();
  const ai = config.ai;
  const setAi = (patch: Partial<AiSettingsT> | ((prev: AiSettingsT) => AiSettingsT)) =>
    updateConfig((c) => ({
      ...c,
      ai: typeof patch === "function" ? patch(c.ai) : { ...c.ai, ...patch },
    }));
  const updateProvider = (id: string, patch: Partial<AiProvider>) =>
    setAi((prev) => ({
      ...prev,
      providers: prev.providers.map((p) => (p.id === id ? { ...p, ...patch } : p)),
    }));

  const add = (kind: AiProviderKind) => {
    const p: AiProvider = { id: new_id(), ...TEMPLATES[kind] };
    setAi((prev) => ({
      ...prev,
      providers: [...prev.providers, p],
      default_provider: prev.default_provider || p.id,
    }));
  };
  const remove = (id: string) => {
    void api.aiForgetKey(id);
    setAi((prev) => {
      const providers = prev.providers.filter((p) => p.id !== id);
      return {
        ...prev,
        providers,
        default_provider: prev.default_provider === id ? (providers[0]?.id ?? "") : prev.default_provider,
      };
    });
  };

  return (
    <>
      <Title3 className={`${styles.heading} ${styles.first}`}>AI assistant</Title3>
      <Text className={styles.lead}>
        Ask about terminal output: select text and press Ctrl+Shift+A. Use Claude, any OpenAI-compatible
        server (OpenAI, LM Studio, llama.cpp, OpenRouter…) or local models through Ollama. API keys are stored
        in your system credential store. Suggested commands are only inserted into the terminal, never run.
      </Text>

      <div style={{ marginBottom: 12 }}>
        <Menu>
          <MenuTrigger disableButtonEnhancement>
            <Button icon={<AddRegular />}>Add provider</Button>
          </MenuTrigger>
          <MenuPopover>
            <MenuList>
              <MenuItem onClick={() => add("anthropic")}>Anthropic Claude</MenuItem>
              <MenuItem onClick={() => add("openai")}>OpenAI-compatible server</MenuItem>
              <MenuItem onClick={() => add("ollama")}>Ollama (local models)</MenuItem>
            </MenuList>
          </MenuPopover>
        </Menu>
      </div>

      <div className={styles.list}>
        {ai.providers.length === 0 && <Text className={styles.hint}>No providers yet.</Text>}
        {ai.providers.map((p) => (
          <ProviderCard
            key={p.id}
            provider={p}
            isDefault={p.id === ai.default_provider}
            onChange={(patch) => updateProvider(p.id, patch)}
            onMakeDefault={() => setAi({ default_provider: p.id })}
            onRemove={() => remove(p.id)}
          />
        ))}
      </div>

      <Title3 className={styles.heading}>Privacy and context</Title3>
      <div className={styles.fields}>
        <Switch
          checked={ai.redact}
          onChange={(_, d) => setAi({ redact: d.checked })}
          label="Mask passwords, tokens and keys before sending to providers on the internet"
        />
        <Switch
          checked={ai.redact_local}
          onChange={(_, d) => setAi({ redact_local: d.checked })}
          label="Also mask them for providers on this computer"
        />
        <Switch
          checked={ai.include_hostname}
          onChange={(_, d) => setAi({ include_hostname: d.checked })}
          label="Tell the model which SSH host the text came from"
        />
        <Field
          label="Recent output sent with a selection"
          hint="Lines of terminal history that give the model context. 0 sends only the selection."
        >
          <SpinButton
            value={ai.context_lines}
            min={0}
            max={500}
            step={10}
            onChange={(_, d) => {
              const v = d.value ?? Number(d.displayValue);
              if (Number.isFinite(v)) setAi({ context_lines: Math.max(0, Math.min(500, Math.round(v))) });
            }}
          />
        </Field>
      </div>

      <Title3 className={styles.heading}>Quick questions</Title3>
      <Text className={styles.lead}>
        Shown as buttons when you ask about a selection. The built-in ones are always there.
      </Text>
      <div className={styles.list}>
        {BUILTIN_PRESETS.map((p) => (
          <div key={p.id} className={styles.preset}>
            <Text>{p.name}</Text>
            <Caption1 className={styles.hint}>{p.prompt}</Caption1>
            <span />
          </div>
        ))}
        {ai.presets.map((p) => (
          <div key={p.id} className={styles.preset}>
            <TextInput
              value={p.name}
              onCommit={(name) =>
                setAi((prev) => ({
                  ...prev,
                  presets: prev.presets.map((x) => (x.id === p.id ? { ...x, name } : x)),
                }))
              }
            />
            <TextInput
              value={p.prompt}
              onCommit={(prompt) =>
                setAi((prev) => ({
                  ...prev,
                  presets: prev.presets.map((x) => (x.id === p.id ? { ...x, prompt } : x)),
                }))
              }
            />
            <Button
              size="small"
              appearance="subtle"
              icon={<DeleteRegular />}
              aria-label={`Delete ${p.name}`}
              onClick={() =>
                setAi((prev) => ({ ...prev, presets: prev.presets.filter((x) => x.id !== p.id) }))
              }
            />
          </div>
        ))}
        <div>
          <Button
            size="small"
            icon={<AddRegular />}
            onClick={() =>
              setAi((prev) => ({
                ...prev,
                presets: [
                  ...prev.presets,
                  { id: new_id(), name: "New question", prompt: "Is this safe to run?" },
                ],
              }))
            }
          >
            Add question
          </Button>
        </div>
      </div>
    </>
  );
}

function ProviderCard({
  provider: p,
  isDefault,
  onChange,
  onMakeDefault,
  onRemove,
}: {
  provider: AiProvider;
  isDefault: boolean;
  onChange: (patch: Partial<AiProvider>) => void;
  onMakeDefault: () => void;
  onRemove: () => void;
}) {
  const styles = useStyles();
  const [keySaved, setKeySaved] = useState(false);
  const [keyText, setKeyText] = useState("");
  const [models, setModels] = useState<string[] | null>(null);
  const [loading, setLoading] = useState(false);
  const [message, setMessage] = useState<{ intent: "error" | "success"; text: string } | null>(null);
  const [modelText, setModelText] = useState(p.model);
  useEffect(() => setModelText(p.model), [p.model]);

  useEffect(() => {
    void api.aiKeySaved(p.id).then(setKeySaved, () => setKeySaved(false));
  }, [p.id]);

  const needsKey = p.kind === "anthropic";
  const remoteHttp = isRemoteHttp(p.base_url, p.kind);
  const showHttpToggle = remoteHttp || Boolean(p.allow_insecure_http);
  const loadModels = async () => {
    setLoading(true);
    setMessage(null);
    try {
      const list = await api.aiListModels(p);
      setModels(list);
      setMessage({
        intent: "success",
        text: `Connected. ${list.length} model${list.length === 1 ? "" : "s"} available.`,
      });
    } catch (e) {
      setMessage({ intent: "error", text: String(e) });
    } finally {
      setLoading(false);
    }
  };

  const saveKey = async () => {
    try {
      await api.aiSaveKey(p.id, keyText);
      setKeyText("");
      setKeySaved(true);
      setMessage({ intent: "success", text: "API key saved in your system credential store." });
    } catch (e) {
      setMessage({ intent: "error", text: String(e) });
    }
  };

  return (
    <Card className={styles.card}>
      <div className={styles.head}>
        <span className={styles.title}>{p.name || KIND_LABEL[p.kind]}</span>
        <Badge appearance="outline">{KIND_LABEL[p.kind]}</Badge>
        {remoteHttp && p.allow_insecure_http && (
          <Badge appearance="tint" color="warning">
            HTTP
          </Badge>
        )}
        {isDefault ? (
          <Badge appearance="tint">Default</Badge>
        ) : (
          <Button size="small" appearance="subtle" icon={<StarRegular />} onClick={onMakeDefault}>
            Make default
          </Button>
        )}
        <Button
          size="small"
          appearance="subtle"
          icon={<DeleteRegular />}
          aria-label={`Delete ${p.name}`}
          onClick={onRemove}
        />
      </div>
      <div className={styles.grid}>
        <Field label="Name">
          <TextInput value={p.name} onCommit={(name) => onChange({ name })} />
        </Field>
        <Field label="Address" hint={`Leave empty for ${DEFAULT_URL[p.kind]}`}>
          <TextInput value={p.base_url} onCommit={(base_url) => onChange({ base_url: base_url.trim() })} />
        </Field>
        <Field label="Model">
          <div className={styles.row}>
            <Combobox
              freeform
              style={{ flexGrow: 1, minWidth: 0 }}
              value={modelText}
              placeholder={p.kind === "ollama" ? "e.g. llama3.1:8b" : "Model name"}
              onChange={(e) => setModelText(e.target.value)}
              onOptionSelect={(_, d) => {
                if (d.optionText) {
                  setModelText(d.optionText);
                  onChange({ model: d.optionText });
                }
              }}
              onBlur={() => modelText.trim() !== p.model && onChange({ model: modelText.trim() })}
            >
              {(models ?? []).map((m) => (
                <Option key={m}>{m}</Option>
              ))}
            </Combobox>
            <Button
              icon={loading ? <Spinner size="tiny" /> : <ArrowSyncRegular />}
              disabled={loading}
              onClick={() => void loadModels()}
            >
              Load models
            </Button>
          </div>
        </Field>
        {p.kind === "anthropic" ? (
          <Field label="Effort" hint="How hard the model thinks. Lower is faster and cheaper.">
            <Select
              value={p.effort ?? ""}
              onChange={(_, d) => onChange({ effort: (d.value || undefined) as AiProvider["effort"] })}
            >
              <option value="">Model default</option>
              <option value="low">Low (fastest)</option>
              <option value="medium">Medium</option>
              <option value="high">High</option>
              <option value="xhigh">Extra high</option>
              <option value="max">Max</option>
            </Select>
          </Field>
        ) : (
          <span />
        )}
        <Field
          label={needsKey ? "API key" : "API key (if the server needs one)"}
          hint={keySaved ? "A key is saved in your system credential store." : undefined}
        >
          <div className={styles.row}>
            <Input
              style={{ flexGrow: 1 }}
              type="password"
              value={keyText}
              placeholder={keySaved ? "•••••••• (saved)" : needsKey ? "sk-ant-…" : ""}
              onChange={(_, d) => setKeyText(d.value)}
            />
            <Button disabled={!keyText.trim()} onClick={() => void saveKey()}>
              Save
            </Button>
            {keySaved && (
              <Button
                appearance="subtle"
                onClick={() => {
                  void api.aiForgetKey(p.id).then(() => setKeySaved(false));
                }}
              >
                Forget
              </Button>
            )}
          </div>
        </Field>
      </div>
      {showHttpToggle && (
        <div className={styles.fields}>
          <Switch
            checked={Boolean(p.allow_insecure_http)}
            onChange={(_, d) => onChange({ allow_insecure_http: d.checked ? true : undefined })}
            label="Allow unencrypted HTTP (for LAN servers such as llama.cpp without TLS)"
          />
          {remoteHttp && p.allow_insecure_http && (
            <MessageBar intent="warning">
              <MessageBarBody>
                Requests, terminal output, and any API key for this provider will be sent unencrypted over
                HTTP.
              </MessageBarBody>
            </MessageBar>
          )}
        </div>
      )}
      {message && (
        <MessageBar intent={message.intent}>
          <MessageBarBody>{message.text}</MessageBarBody>
        </MessageBar>
      )}
    </Card>
  );
}
