import { type FormEvent, useEffect, useState } from "react";
import type { Api } from "../lib/api";

interface Props {
  api: Api;
}

/**
 * Lets the user save, replace or remove their Gemini API key.
 * The key goes straight to the Windows Credential Manager. It is never shown again, never kept
 * in this component's state after saving, and never returned by the core.
 */
export function Settings({ api }: Props) {
  const [saved, setSaved] = useState<boolean | null>(null);
  const [key, setKey] = useState("");
  const [message, setMessage] = useState<string | null>(null);

  // Find out whether a key is already saved. The flag stops an update after unmount.
  useEffect(() => {
    let active = true;
    api
      .hasKey()
      .then((has) => active && setSaved(has))
      .catch((e) => active && setMessage(String(e)));
    return () => {
      active = false;
    };
  }, [api]);

  async function save(event: FormEvent) {
    event.preventDefault();
    if (!key.trim()) return;
    try {
      await api.saveKey(key);
      setSaved(true);
      setMessage("Key saved securely in the Windows Credential Manager.");
    } catch (e) {
      setMessage(String(e));
    } finally {
      setKey(""); // Never keep the key around longer than needed.
    }
  }

  async function remove() {
    try {
      await api.deleteKey();
      setSaved(false);
      setMessage("Key removed.");
    } catch (e) {
      setMessage(String(e));
    }
  }

  return (
    <section className="settings" aria-label="Settings">
      <h2>Gemini API key</h2>
      <p className="muted">
        Get a free key at Google AI Studio. BlueDive sends screenshots only to Google, using your key.
      </p>
      <form onSubmit={save}>
        <input
          type="password"
          aria-label="Gemini API key"
          placeholder={saved ? "A key is saved. Paste a new one to replace it." : "Paste your API key"}
          autoComplete="off"
          value={key}
          onChange={(e) => setKey(e.target.value)}
        />
        <button type="submit" disabled={!key.trim()}>
          Save key
        </button>
        {saved && (
          <button type="button" className="danger" onClick={remove}>
            Remove key
          </button>
        )}
      </form>
      <p role="status">{saved === null ? "" : saved ? "A key is saved." : "No key saved yet."}</p>
      {message && <p role="status">{message}</p>}
    </section>
  );
}
