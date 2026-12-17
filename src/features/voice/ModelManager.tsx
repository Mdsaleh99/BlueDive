import { Callout, Flex, Heading, Text } from "@radix-ui/themes";
import { VoiceModelRow } from "./VoiceModelRow";
import type { VoiceModels } from "./useVoiceModels";

interface ModelManagerProps {
  voiceModels: VoiceModels;
}

/** The list of speech models that can be downloaded to this computer. */
export function ModelManager({ voiceModels }: ModelManagerProps) {
  const { models, downloadProgress, startDownload, cancelDownload, removeModel, error } = voiceModels;

  return (
    <Flex direction="column" gap="2">
      <Heading as="h4" size="2">
        Models on this computer
      </Heading>
      <Text size="2" color="gray">
        A model is downloaded once and then works offline. Your voice never leaves this computer.
      </Text>
      <Flex asChild direction="column" gap="2" p="0" m="0" style={{ listStyle: "none" }}>
        <ul aria-label="Speech models">
          {models.map((model) => (
            <VoiceModelRow
              key={model.id}
              model={model}
              progress={downloadProgress[model.id]}
              onDownload={() => void startDownload(model.id)}
              onCancel={() => void cancelDownload(model.id)}
              onRemove={() => void removeModel(model.id)}
            />
          ))}
        </ul>
      </Flex>
      {error !== null && (
        <Callout.Root color="red" role="alert">
          <Callout.Text>{error}</Callout.Text>
        </Callout.Root>
      )}
    </Flex>
  );
}
