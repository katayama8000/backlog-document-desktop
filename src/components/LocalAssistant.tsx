import type { Editor } from "@tiptap/react";
import { askDocument, localContext } from "../localContext";
import { useEffect, useRef, useState } from "react";
import { api, errorMessage } from "../api";

export function LocalAssistant({ editor }: { editor: Editor }) {
  const [question, setQuestion] = useState("");
  const [busy, setBusy] = useState(false);
  const [answer, setAnswer] = useState("");
  const [error, setError] = useState("");
  const [source, setSource] = useState("");

  const [progress, setProgress] = useState("");
  const active = useRef<AbortController | null>(null);
  useEffect(() => () => active.current?.abort(), []);

  async function ask() {
    if (busy || !question.trim()) return;
    const { doc, selection } = editor.state;
    const { context, source } = localContext(doc, selection);
    setSource(source);
    setAnswer("");
    const controller = new AbortController();
    active.current = controller;
    setError("");
    setBusy(true);
    try {
      const result = await askDocument(question.trim(), context, api.askLocal, setProgress, controller.signal);
      if (!controller.signal.aborted) setAnswer(result);
    } catch (e) {
      if (!controller.signal.aborted) setError(errorMessage(e));
    } finally {
      active.current = null;
      setBusy(false);
    }
  }

  return (
    <details className="local-assistant">
      <summary>Ask locally</summary>
      <p className="small">Uses selected text or the whole document on this device. Long documents are processed in sections. Each question starts fresh.</p>
      <form onSubmit={(event) => { event.preventDefault(); void ask(); }}>
        <input aria-label="Question" placeholder="Summarize this in three bullets" maxLength={500}
          value={question} disabled={busy} onChange={(event) => setQuestion(event.target.value)} />
        <button disabled={busy || !question.trim()}>Ask</button>
        {busy && <button type="button" onClick={() => {
          active.current?.abort();
          setProgress("Stopping after this request…");
        }}>Stop</button>}
      </form>
      <div role="status">
        {busy && <p>{source} · {progress}</p>}
        {error && <p className="error">{error}</p>}
        {answer && <p className="local-answer"><strong>{source}</strong>{"\n"}{answer}</p>}
      </div>
    </details>
  );
}
