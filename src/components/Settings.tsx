import { Button, Card, Flex, Heading, Text, TextField } from "@radix-ui/themes";
import { Form } from "radix-ui";
import { type FormEvent, useEffect, useState } from "react";
import type { Api } from "../lib/api";

interface SettingsProps {
  api: Api;
}

/**
 * Lets the user save, replace or remove their Gemini API key.
 * The key goes straight to the Windows Credential Manager. It is never shown again, never kept
 * in this component's state after saving, and never returned by the core.
 */
export function Settings({ api }: SettingsProps) {
  const [hasSavedKey, setHasSavedKey] = useState<boolean | null>(null);
  const [apiKeyInput, setApiKeyInput] = useState("");
  const [statusMessage, setStatusMessage] = useState<string | null>(null);

  // Find out whether a key is already saved. The flag stops an update after unmount.
  useEffect(() => {
    let isMounted = true;
    api
      .hasKey()
      .then((isKeySaved) => isMounted && setHasSavedKey(isKeySaved))
      .catch((error) => isMounted && setStatusMessage(String(error)));
    return () => {
      isMounted = false;
    };
  }, [api]);

  async function saveApiKey(event: FormEvent) {
    event.preventDefault();
    if (!apiKeyInput.trim()) return;
    try {
      await api.saveKey(apiKeyInput);
      setHasSavedKey(true);
      setStatusMessage("Key saved securely in the Windows Credential Manager.");
    } catch (error) {
      setStatusMessage(String(error));
    } finally {
      setApiKeyInput(""); // Never keep the key around longer than needed.
    }
  }

  async function removeApiKey() {
    try {
      await api.deleteKey();
      setHasSavedKey(false);
      setStatusMessage("Key removed.");
    } catch (error) {
      setStatusMessage(String(error));
    }
  }

  return (
    <Card asChild>
      <section aria-label="Settings">
        <Flex direction="column" gap="2">
          <Heading size="3">Gemini API key</Heading>
          <Text size="2" color="gray">
            Get a free key at Google AI Studio. BlueDive sends screenshots only to Google, using your key.
          </Text>
          <Form.Root onSubmit={saveApiKey} style={{ display: "flex", gap: "var(--space-2)" }}>
            <Form.Field name="apiKey" style={{ flex: 1, display: "flex" }}>
              <Form.Control asChild>
                <TextField.Root
                  style={{ flex: 1 }}
                  type="password"
                  aria-label="Gemini API key"
                  placeholder={
                    hasSavedKey ? "A key is saved. Paste a new one to replace it." : "Paste your API key"
                  }
                  autoComplete="off"
                  value={apiKeyInput}
                  onChange={(event) => setApiKeyInput(event.target.value)}
                />
              </Form.Control>
            </Form.Field>
            <Form.Submit asChild>
              <Button disabled={!apiKeyInput.trim()}>Save key</Button>
            </Form.Submit>
            {hasSavedKey && (
              <Button color="red" onClick={removeApiKey}>
                Remove key
              </Button>
            )}
          </Form.Root>
          <Text role="status" size="2">
            {hasSavedKey === null ? "" : hasSavedKey ? "A key is saved." : "No key saved yet."}
          </Text>
          {statusMessage && (
            <Text role="status" size="2">
              {statusMessage}
            </Text>
          )}
        </Flex>
      </section>
    </Card>
  );
}
