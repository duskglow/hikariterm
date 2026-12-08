# The AI assistant

Select text in a terminal (an error, a log, a command) and ask about it. The assistant works with Claude (Anthropic), any OpenAI-compatible server (OpenAI, LM Studio, llama.cpp, OpenRouter and others) and local Ollama models. It never runs anything: commands it suggests run only when you press Enter.

## Set up a provider

1. Open **Settings › AI assistant** and use **Add provider**: **Anthropic Claude**, **OpenAI-compatible server** or **Ollama (local models)**.
2. Check the **Address**; leave it empty for the usual one (`https://api.anthropic.com`, `https://api.openai.com/v1`, `http://127.0.0.1:11434` for Ollama).
3. For Claude and online services, paste the **API key** and click **Save**. It goes to the operating system's credential store; **Forget** removes it.
4. Click **Load models** and choose a **Model** (or type its name).
5. For Claude, **Effort** sets how hard the model thinks; lower is faster and cheaper.

The first provider becomes the default; **Make default** changes it. A saved session can use a different provider: set **AI provider** in its **Edit…** dialog.

## Ask about terminal text

- Select text and press **Ctrl+Shift+A**, or click the **Ask AI** chip that appears on the pane.
- The selection is attached to your question, with recent output from the same terminal for context (untick **Include recent output** to send only the selection).
- Click a quick question (**What does this mean?**, **How do I fix this?**, **Explain this command**, **Summarize output**, plus your own) or type a question and press Enter.
- Follow-up questions continue the conversation. **New conversation** starts over.
- The provider dropdown at the top of the panel picks a provider for this conversation.

**Ctrl+Shift+A** with nothing selected, or the sparkle button in the toolbar, shows or hides the panel.

## Ask about HikariTerm itself

Click **Ask about HikariTerm** in the empty assistant panel (or the question-mark button in its header) and ask how to do something, for example "How do I add a jump host?". The assistant answers from this guide, which is built into the app, so it matches your version. Local models get only the parts of the guide that match the question.

To go back to questions about terminal text, click the question-mark button again or **Back to terminal questions**, or select text and press Ctrl+Shift+A. Switching starts a new conversation.

## Insert commands

Code blocks in answers have **Copy**, and shell blocks also have **Insert**. Insert pastes the command into the pane the question came from and stops: it never presses Enter. If a block has several lines and the shell doesn't protect pasted text, HikariTerm warns first (**Insert several lines?**), because each line but the last would run as it is inserted.

## Privacy

The panel footer says where a question goes ("on this computer" or "over the internet").

In **Settings › AI assistant › Privacy and context**:

- **Mask passwords, tokens and keys before sending to providers on the internet** (on by default) replaces likely secrets with `[REDACTED]`: private keys, API tokens (Anthropic, OpenAI, GitHub, GitLab, Slack, AWS, Google), JSON web tokens, `Bearer` values, passwords in URLs and connection strings, and values named like password, secret or token. An answer shows how many were masked.
- **Also mask them for providers on this computer** (off by default).
- **Recent output sent with a selection**: how many lines of history to include (40 by default; 0 sends only the selection).
- **Tell the model which SSH host the text came from** (off by default).

## Quick questions

**Settings › AI assistant › Quick questions**: **Add question** creates your own button with a name and a prompt. They appear while a selection is attached, after the built-in ones.
