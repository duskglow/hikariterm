//! The user guide (`docs/guide/*.md`), embedded at build time so the
//! assistant's answers about HikariTerm always match the installed version.
//!
//! Help questions get the guide in the system prompt. Cloud providers get
//! all of it, unchanged between requests so prompt caching applies. Local
//! models (Ollama, or any provider on this machine) usually have a small
//! context window, so they get only the sections that best match the
//! question, picked by keyword scoring over headings and text.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use hikari_llm::{ChatMessage, Role};

/// Guide files in reading order. `every_guide_file_is_embedded` checks this
/// list against the folder.
pub const FILES: &[(&str, &str)] = &[
    (
        "01-getting-started.md",
        include_str!("../../docs/guide/01-getting-started.md"),
    ),
    (
        "02-tabs-and-panes.md",
        include_str!("../../docs/guide/02-tabs-and-panes.md"),
    ),
    ("03-ssh.md", include_str!("../../docs/guide/03-ssh.md")),
    (
        "04-key-manager.md",
        include_str!("../../docs/guide/04-key-manager.md"),
    ),
    ("05-sftp.md", include_str!("../../docs/guide/05-sftp.md")),
    (
        "06-settings-and-themes.md",
        include_str!("../../docs/guide/06-settings-and-themes.md"),
    ),
    (
        "07-ai-assistant.md",
        include_str!("../../docs/guide/07-ai-assistant.md"),
    ),
    ("08-mcp.md", include_str!("../../docs/guide/08-mcp.md")),
    (
        "09-keyboard-shortcuts.md",
        include_str!("../../docs/guide/09-keyboard-shortcuts.md"),
    ),
    (
        "10-updates-and-installers.md",
        include_str!("../../docs/guide/10-updates-and-installers.md"),
    ),
];

/// Ollama context window for help questions: room for the selected
/// sections, the conversation and the answer. Its default (2048 or 4096
/// tokens, depending on the version) silently cuts the prompt.
pub const LOCAL_CONTEXT_WINDOW: u32 = 8192;

/// How much guide text a local model gets, in characters (about 4 per
/// token, so roughly 2,500 tokens).
const LOCAL_BUDGET_CHARS: usize = 10_000;

const HELP_INSTRUCTIONS: &str = "You are the assistant built into HikariTerm, a terminal \
application for Windows and Linux with local shells, SSH, SFTP, an AI assistant and an MCP server. \
The user is asking how to use HikariTerm itself. Answer from the HikariTerm user guide below, \
which describes the version they have installed.

- Answer directly, as short numbered steps when there are several, using the exact names of \
menus, buttons, settings and shortcuts from the guide.
- Only describe what the guide says. If it doesn't cover the question, say so plainly and \
suggest the closest thing it does cover; never invent settings, shortcuts or features.
- When a step is a shell command, put it in its own fenced code block tagged with the shell. \
The user can insert it into the terminal; it only runs when they press Enter.
- Text may contain [REDACTED] where secrets were removed before sending. Don't ask for them.";

/// The help system prompt with the whole guide. Built once, so every
/// request sends identical bytes and the cached prefix is reused.
pub fn full_prompt() -> &'static str {
    static PROMPT: OnceLock<String> = OnceLock::new();
    PROMPT.get_or_init(|| {
        let guide: Vec<&str> = FILES.iter().map(|(_, text)| text.trim()).collect();
        wrap(&guide.join("\n\n"))
    })
}

/// The help system prompt with only the sections that match the
/// conversation, within `budget` characters of guide text.
pub fn selected_prompt(messages: &[ChatMessage], budget: usize) -> String {
    let sections = sections();
    let picked = select(sections, &query(messages), budget);
    let mut text = String::from("Contents of the full guide, for reference:\n");
    for s in sections {
        if s.heading.is_empty() {
            text.push_str(&format!("- {}\n", s.topic));
        } else {
            text.push_str(&format!("  - {}\n", s.heading));
        }
    }
    text.push_str("\nSections that match the question:\n\n");
    let parts: Vec<&str> = picked.iter().map(|&i| sections[i].text.as_str()).collect();
    text.push_str(&parts.join("\n\n"));
    wrap(&text)
}

/// The prompt for a local model, see [`LOCAL_BUDGET_CHARS`].
pub fn local_prompt(messages: &[ChatMessage]) -> String {
    selected_prompt(messages, LOCAL_BUDGET_CHARS)
}

fn wrap(guide: &str) -> String {
    format!(
        "{HELP_INSTRUCTIONS}\n\nHikariTerm version: {}\n\n<guide>\n{guide}\n</guide>",
        env!("CARGO_PKG_VERSION")
    )
}

/// One `##` section of a guide file (or the text before the first one),
/// with the file's `#` title so it reads on its own.
struct Section {
    topic: String,
    heading: String,
    text: String,
    heading_terms: HashSet<String>,
    body_terms: HashSet<String>,
}

fn sections() -> &'static [Section] {
    static SECTIONS: OnceLock<Vec<Section>> = OnceLock::new();
    SECTIONS.get_or_init(|| FILES.iter().flat_map(|(_, t)| split(t)).collect())
}

fn split(file: &str) -> Vec<Section> {
    let mut topic = String::new();
    let mut out = Vec::new();
    let mut heading = String::new();
    let mut body = String::new();
    let flush = |topic: &str, heading: &str, body: &str, out: &mut Vec<Section>| {
        if body.trim().is_empty() && heading.is_empty() {
            return;
        }
        let title = if heading.is_empty() {
            format!("# {topic}")
        } else {
            format!("# {topic}\n## {heading}")
        };
        out.push(Section {
            topic: topic.to_string(),
            heading: heading.to_string(),
            text: format!("{title}\n{}", body.trim_end()),
            heading_terms: terms(&format!("{topic} {heading}")).collect(),
            body_terms: terms(body).collect(),
        });
    };
    let mut in_code = false;
    for line in file.lines() {
        if line.trim_start().starts_with("```") {
            in_code = !in_code;
        }
        if !in_code {
            if let Some(t) = line.strip_prefix("# ") {
                topic = t.trim().to_string();
                continue;
            }
            if let Some(h) = line.strip_prefix("## ") {
                flush(&topic, &heading, &body, &mut out);
                heading = h.trim().to_string();
                body.clear();
                continue;
            }
        }
        body.push_str(line);
        body.push('\n');
    }
    flush(&topic, &heading, &body, &mut out);
    out
}

/// The words to match: the latest question counts twice, earlier ones once,
/// so a follow-up like "and on Linux?" keeps the earlier topic.
fn query(messages: &[ChatMessage]) -> Vec<String> {
    let mut users = messages.iter().filter(|m| m.role == Role::User).rev();
    let mut q: Vec<String> = Vec::new();
    if let Some(last) = users.next() {
        q.extend(terms(&last.content));
        q.extend(terms(&last.content));
    }
    for m in users {
        q.extend(terms(&m.content));
    }
    q
}

/// Section indexes to include, in guide order. Each query word scores by
/// how rare it is across sections (so "host" counts less than "jump"),
/// three times over when it is in the heading.
fn select(sections: &[Section], query: &[String], budget: usize) -> Vec<usize> {
    let n = sections.len() as f64;
    let mut df: HashMap<&str, usize> = HashMap::new();
    for s in sections {
        for t in s.heading_terms.union(&s.body_terms) {
            *df.entry(t.as_str()).or_default() += 1;
        }
    }
    let mut scored: Vec<(usize, f64)> = sections
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let score = query
                .iter()
                .map(|t| {
                    let Some(&d) = df.get(t.as_str()) else {
                        return 0.0;
                    };
                    let idf = (n / d as f64).ln() + 0.1;
                    let hit = if s.heading_terms.contains(t) {
                        3.0
                    } else if s.body_terms.contains(t) {
                        1.0
                    } else {
                        0.0
                    };
                    hit * idf
                })
                .sum::<f64>();
            (i, score)
        })
        .filter(|&(_, score)| score > 0.0)
        .collect();
    scored.sort_by(|a, b| b.1.total_cmp(&a.1));
    // Nothing matched: start from the beginning of the guide.
    if scored.is_empty() {
        scored = (0..sections.len()).map(|i| (i, 0.0)).collect();
    }
    let mut used = 0;
    let mut picked = Vec::new();
    for (i, _) in scored {
        let len = sections[i].text.len() + 2;
        if used + len > budget {
            // Always give the best match, even when it alone is too long, and
            // count its length so subsequent sections don't double the budget.
            if picked.is_empty() {
                used += len;
                picked.push(i);
            }
            continue;
        }
        used += len;
        picked.push(i);
    }
    picked.sort_unstable();
    picked
}

const STOP_WORDS: &[&str] = &[
    "the",
    "and",
    "for",
    "you",
    "your",
    "can",
    "how",
    "what",
    "with",
    "this",
    "that",
    "from",
    "into",
    "are",
    "was",
    "has",
    "have",
    "does",
    "doe",
    "not",
    "but",
    "use",
    "get",
    "set",
    "its",
    "one",
    "out",
    "all",
    "any",
    "when",
    "which",
    "where",
    "why",
    "there",
    "then",
    "them",
    "they",
    "their",
    "want",
    "need",
    "way",
    "make",
    "like",
    "just",
    "also",
    "more",
    "only",
    "each",
    "hikariterm",
    "about",
    "would",
    "should",
    "could",
    "will",
    "able",
    "some",
    "it's",
    "i'm",
    "don't",
    "doesn't",
];

/// Lowercase words of three or more letters, minus common words, with plural
/// and -ing/-ed endings trimmed so "keys" matches "key" and "splitting"
/// matches "split".
fn terms(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !(c.is_alphanumeric() || c == '\''))
        .map(|w| w.trim_matches('\'').to_lowercase())
        .filter(|w| w.chars().count() >= 3)
        .map(|w| stem(&w))
        .filter(|w| w.len() >= 3 && !STOP_WORDS.contains(&w.as_str()))
}

fn stem(word: &str) -> String {
    let mut w = word.to_string();
    let es = ["sses", "xes", "ches", "shes"]
        .iter()
        .any(|e| w.ends_with(e));
    for suffix in ["ing", "ed", "es", "s"] {
        if suffix == "es" && !es {
            continue;
        }
        if w.len() >= suffix.len() + 3 && w.ends_with(suffix) && !w.ends_with("ss") {
            w.truncate(w.len() - suffix.len());
            // "splitt" -> "split", "copied"/"copies" stay close enough.
            let b = w.as_bytes();
            if b.len() >= 2
                && b[b.len() - 1].is_ascii_alphabetic()
                && b[b.len() - 1] == b[b.len() - 2]
                && !b"aeioulsz".contains(&b[b.len() - 1])
            {
                w.pop();
            }
            break;
        }
    }
    w
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(text: &str) -> ChatMessage {
        ChatMessage {
            role: Role::User,
            content: text.into(),
        }
    }

    #[test]
    fn every_guide_file_is_embedded() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/guide");
        let mut on_disk: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".md") && n != "README.md")
            .collect();
        on_disk.sort();
        let embedded: Vec<String> = FILES.iter().map(|(n, _)| n.to_string()).collect();
        assert_eq!(on_disk, embedded);
        for (name, text) in FILES {
            assert!(text.starts_with("# "), "{name} should start with a # title");
            assert!(text.len() > 200, "{name} looks empty");
        }
    }

    #[test]
    fn full_prompt_holds_the_whole_guide_and_is_stable() {
        let p = full_prompt();
        for (_, text) in FILES {
            assert!(p.contains(text.trim()));
        }
        assert!(std::ptr::eq(p, full_prompt()));
        assert!(p.contains(env!("CARGO_PKG_VERSION")));
    }

    #[test]
    fn stems() {
        assert_eq!(stem("keys"), "key");
        assert_eq!(stem("splitting"), "split");
        assert_eq!(stem("passwords"), "password");
        assert_eq!(stem("access"), "access");
        assert_eq!(stem("hosts"), "host");
        assert_eq!(stem("files"), "file");
        assert_eq!(stem("branches"), "branch");
    }

    #[test]
    fn jump_host_question_gets_the_jump_host_section() {
        let p = local_prompt(&[user("How do I add a jump host?")]);
        assert!(p.to_lowercase().contains("jump host"));
        let ssh = FILES.iter().find(|(n, _)| *n == "03-ssh.md").unwrap().1;
        let section = ssh
            .split("\n## ")
            .find(|s| s.to_lowercase().starts_with("jump host"))
            .expect("the SSH guide has a Jump hosts section");
        let first_line = section.lines().nth(2).unwrap_or_default();
        assert!(p.contains(first_line), "missing: {first_line}");
    }

    #[test]
    fn local_prompt_fits_the_budget() {
        for q in [
            "How do I add a jump host?",
            "how do I split a pane",
            "upload a file with sftp",
            "zzz qqq",
        ] {
            let p = local_prompt(&[user(q)]);
            // Instructions, contents list and markup on top of the budget.
            assert!(
                p.len() < LOCAL_BUDGET_CHARS + 6_000,
                "{q}: {} chars",
                p.len()
            );
            assert!(p.contains("<guide>"));
        }
    }

    #[test]
    fn follow_ups_keep_the_earlier_topic() {
        let p = local_prompt(&[
            user("How do I generate an SSH key?"),
            ChatMessage {
                role: Role::Assistant,
                content: "Open the key manager.".into(),
            },
            user("and then?"),
        ]);
        assert!(p.contains("# The key manager"));
    }
}
