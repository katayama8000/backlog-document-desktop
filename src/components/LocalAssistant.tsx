import type { Editor } from "@tiptap/react";
import { fitsLocalModel, localContext } from "../localContext";
import { useState } from "react";
import { api, errorMessage } from "../api";

export function LocalAssistant({ editor }: { editor: Editor }) {
  const [question, setQuestion] = useState("");
  const [busy, setBusy] = useState(false);
  const [answer, setAnswer] = useState("");
  const [error, setError] = useState("");
  const [source, setSource] = useState("");

  async function ask() {
    if (busy || !question.trim()) return;
    const { doc, selection } = editor.state;
    const { context, source } = localContext(doc, selection);
    setSource(source);
    setAnswer("");
    if (!fitsLocalModel(question.trim(), context)) {
      setError("Too much text for the local model. Select a shorter passage and ask again.");
      return;
    }
    setError("");
    setBusy(true);
    try {
      setAnswer(await api.askLocal(question.trim(), context));
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <details className="local-assistant">
      <summary>Ask locally</summary>
      <p className="small">Uses selected text or the whole document on this device. Each question starts fresh.</p>
      <form onSubmit={(event) => { event.preventDefault(); void ask(); }}>
        <input aria-label="Question" placeholder="Summarize this in three bullets" maxLength={500}
          value={question} disabled={busy} onChange={(event) => setQuestion(event.target.value)} />
        <button disabled={busy || !question.trim()}>Ask</button>
      </form>
      <div role="status">
        {busy && <p>{source} · Thinking…</p>}
        {error && <p className="error">{error}</p>}
        {answer && <p className="local-answer"><strong>{source}</strong>{"\n"}{answer}</p>}
      </div>
    </details>
  );
}
