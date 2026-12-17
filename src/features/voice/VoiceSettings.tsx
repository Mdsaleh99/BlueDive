import { Callout, Card, Flex, Heading, SegmentedControl, Select, Switch, Text, TextField } from "@radix-ui/themes";
import { useEffect, useState } from "react";
import { CloudConsentDialog } from "./CloudConsentDialog";
import { MicrophoneTest } from "./MicrophoneTest";
import { ModelManager } from "./ModelManager";
import { useInputDevices } from "./useInputDevices";
import { useMicrophoneTest } from "./useMicrophoneTest";
import { useVoiceModels } from "./useVoiceModels";
import { useVoiceSettings } from "./useVoiceSettings";
import type { SpeechEngineChoice, VoiceApi } from "./voiceApi";
import {
  AUTOMATIC_LANGUAGE_VALUE,
  SYSTEM_DEFAULT_DEVICE_VALUE,
  deviceChoices,
  languageChoices,
} from "./voiceChoices";

/** The longest review time offered, in seconds. A longer wait would only slow the user down. */
const MAXIMUM_REVIEW_SECONDS = 10;

/** What the user is being asked to agree to before cloud speech is turned on. */
type PendingConsent = "cloudEngine" | "cloudInHandsFree";

const CONSENT_FEATURE_NAME: Record<PendingConsent, string> = {
  cloudEngine: "Gemini speech",
  cloudInHandsFree: "Gemini speech in hands-free mode",
};

interface VoiceSettingsProps {
  api: VoiceApi;
}

/** Settings > Voice: how BlueDive hears the user, and a way to check that it can. */
export function VoiceSettings({ api }: VoiceSettingsProps) {
  const { settings, saveChanges, error: settingsError } = useVoiceSettings(api);
  const voiceModels = useVoiceModels(api);
  const { devices, error: devicesError } = useInputDevices(api);
  const microphoneTest = useMicrophoneTest(api);
  const [pendingConsent, setPendingConsent] = useState<PendingConsent | null>(null);

  // Text fields are saved when the user leaves them, not on every key, so typing is never
  // interrupted by a save. These hold what is being typed.
  const [wakeWordDraft, setWakeWordDraft] = useState("");
  const [reviewSecondsDraft, setReviewSecondsDraft] = useState("");
  useEffect(() => {
    if (settings === null) return;
    setWakeWordDraft(settings.wakeWord);
    setReviewSecondsDraft(String(settings.reviewSeconds));
  }, [settings?.wakeWord, settings?.reviewSeconds]);

  if (settings === null) {
    return (
      <Card asChild>
        <section aria-label="Voice settings">
          <Heading size="3">Voice</Heading>
          {settingsError !== null ? (
            <Callout.Root color="red" role="alert">
              <Callout.Text>{settingsError}</Callout.Text>
            </Callout.Root>
          ) : (
            <Text size="2" color="gray">
              Loading…
            </Text>
          )}
        </section>
      </Card>
    );
  }

  const installedModels = voiceModels.models.filter((model) => model.isInstalled);
  const hasInstalledModel = installedModels.length > 0;
  const needsFirstChoice = !hasInstalledModel && settings.engine === "local";
  // A saved model that has been removed since must not look selected.
  const selectedModelId = installedModels.find((model) => model.id === settings.localModelId)?.id;

  function chooseEngine(choice: string) {
    if (choice === "cloud" && !settings?.hasAcceptedCloudConsent) {
      setPendingConsent("cloudEngine");
    } else {
      void saveChanges({ engine: choice as SpeechEngineChoice });
    }
  }

  function chooseCloudInHandsFree(isAllowed: boolean) {
    if (isAllowed && !settings?.hasAcceptedCloudConsent) {
      setPendingConsent("cloudInHandsFree");
    } else {
      void saveChanges({ allowCloudInHandsFree: isAllowed });
    }
  }

  function acceptConsent() {
    const accepted = pendingConsent;
    setPendingConsent(null);
    if (accepted === "cloudEngine") {
      void saveChanges({ engine: "cloud", hasAcceptedCloudConsent: true });
    } else if (accepted === "cloudInHandsFree") {
      void saveChanges({ allowCloudInHandsFree: true, hasAcceptedCloudConsent: true });
    }
  }

  function saveWakeWord() {
    const trimmedWakeWord = wakeWordDraft.trim();
    if (trimmedWakeWord === "") {
      setWakeWordDraft(settings?.wakeWord ?? "");
    } else if (trimmedWakeWord !== settings?.wakeWord) {
      void saveChanges({ wakeWord: trimmedWakeWord });
    }
  }

  function saveReviewSeconds() {
    const typedSeconds = Number(reviewSecondsDraft);
    if (reviewSecondsDraft.trim() === "" || !Number.isFinite(typedSeconds)) {
      setReviewSecondsDraft(String(settings?.reviewSeconds ?? 0));
      return;
    }
    const validSeconds = Math.min(MAXIMUM_REVIEW_SECONDS, Math.max(0, typedSeconds));
    setReviewSecondsDraft(String(validSeconds));
    if (validSeconds !== settings?.reviewSeconds) void saveChanges({ reviewSeconds: validSeconds });
  }

  return (
    <Card asChild>
      <section aria-label="Voice settings">
        <Flex direction="column" gap="3">
          <Heading size="3">Voice</Heading>

          {needsFirstChoice && (
            <Callout.Root color="blue" role="note">
              <Callout.Text>
                Choose how BlueDive hears you. On this computer: download a model below, and your voice
                stays here. Gemini: your voice is sent to Google with your API key.
              </Callout.Text>
            </Callout.Root>
          )}

          <Flex direction="column" gap="1">
            <Text as="label" size="2" weight="medium" id="voice-engine-label">
              Speech recognition
            </Text>
            <SegmentedControl.Root
              value={settings.engine}
              onValueChange={chooseEngine}
              aria-labelledby="voice-engine-label"
            >
              <SegmentedControl.Item value="local">This computer</SegmentedControl.Item>
              <SegmentedControl.Item value="cloud">Gemini</SegmentedControl.Item>
            </SegmentedControl.Root>
            <Text size="1" color="gray">
              If the one you choose cannot work, BlueDive tries the other one when it is ready: a
              downloaded model, or Gemini with your key and your agreement.
            </Text>
          </Flex>

          <Flex direction="column" gap="1">
            <Text size="2" weight="medium">
              Model on this computer
            </Text>
            <Select.Root
              value={selectedModelId}
              onValueChange={(modelId) => void saveChanges({ localModelId: modelId })}
              disabled={!hasInstalledModel}
            >
              <Select.Trigger
                aria-label="Model on this computer"
                placeholder={hasInstalledModel ? "Choose a model" : "Download a model below first"}
              />
              <Select.Content>
                {installedModels.map((model) => (
                  <Select.Item key={model.id} value={model.id}>
                    {model.name}
                  </Select.Item>
                ))}
              </Select.Content>
            </Select.Root>
          </Flex>

          <Flex direction="column" gap="1">
            <Text size="2" weight="medium">
              Spoken language
            </Text>
            <Select.Root
              value={settings.spokenLanguage ?? AUTOMATIC_LANGUAGE_VALUE}
              onValueChange={(language) =>
                void saveChanges({ spokenLanguage: language === AUTOMATIC_LANGUAGE_VALUE ? null : language })
              }
            >
              <Select.Trigger aria-label="Spoken language" />
              <Select.Content>
                {languageChoices().map((choice) => (
                  <Select.Item key={choice.value} value={choice.value}>
                    {choice.label}
                  </Select.Item>
                ))}
              </Select.Content>
            </Select.Root>
          </Flex>

          <Flex direction="column" gap="1">
            <Text size="2" weight="medium">
              Microphone
            </Text>
            <Select.Root
              value={settings.inputDeviceName ?? SYSTEM_DEFAULT_DEVICE_VALUE}
              onValueChange={(deviceName) =>
                void saveChanges({
                  inputDeviceName: deviceName === SYSTEM_DEFAULT_DEVICE_VALUE ? null : deviceName,
                })
              }
            >
              <Select.Trigger aria-label="Microphone" />
              <Select.Content>
                {deviceChoices(devices, settings.inputDeviceName).map((choice) => (
                  <Select.Item key={choice.value} value={choice.value}>
                    {choice.label}
                  </Select.Item>
                ))}
              </Select.Content>
            </Select.Root>
            {devicesError !== null && (
              <Text size="1" color="red" role="alert">
                {devicesError}
              </Text>
            )}
          </Flex>

          <Flex direction="column" gap="1">
            <Text as="label" size="2" weight="medium" htmlFor="voice-wake-word">
              Wake word
            </Text>
            <TextField.Root
              id="voice-wake-word"
              value={wakeWordDraft}
              onChange={(event) => setWakeWordDraft(event.target.value)}
              onBlur={saveWakeWord}
              autoComplete="off"
            />
            <Text size="1" color="gray">
              In hands-free mode, start your request with this word, for example “{settings.wakeWord},
              open Notepad”.
            </Text>
          </Flex>

          <Flex direction="column" gap="1">
            <Text as="label" size="2" weight="medium" htmlFor="voice-review-seconds">
              Review time (seconds)
            </Text>
            <TextField.Root
              id="voice-review-seconds"
              type="number"
              min={0}
              max={MAXIMUM_REVIEW_SECONDS}
              step={0.5}
              value={reviewSecondsDraft}
              onChange={(event) => setReviewSecondsDraft(event.target.value)}
              onBlur={saveReviewSeconds}
            />
            <Text size="1" color="gray">
              How long what you said stays on screen before it starts. 0 starts it at once. Applies when
              BlueDive drives your screen.
            </Text>
          </Flex>

          <Text as="label" size="2">
            <Flex gap="2" align="center">
              <Switch
                checked={settings.allowCloudInHandsFree}
                onCheckedChange={chooseCloudInHandsFree}
                aria-label="Allow Gemini in hands-free mode"
              />
              Allow Gemini in hands-free mode
            </Flex>
          </Text>
          <Text size="1" color="gray">
            Hands-free keeps the microphone open, so Gemini would hear everything said nearby. This is off
            unless you turn it on.
          </Text>

          <MicrophoneTest microphoneTest={microphoneTest} />

          {settingsError !== null && (
            <Callout.Root color="red" role="alert">
              <Callout.Text>{settingsError}</Callout.Text>
            </Callout.Root>
          )}

          <ModelManager voiceModels={voiceModels} />
        </Flex>

        {pendingConsent !== null && (
          <CloudConsentDialog
            featureName={CONSENT_FEATURE_NAME[pendingConsent]}
            onAccept={acceptConsent}
            onDecline={() => setPendingConsent(null)}
          />
        )}
      </section>
    </Card>
  );
}
