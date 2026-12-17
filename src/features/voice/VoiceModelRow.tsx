import { Badge, Button, Card, Flex, Progress, Text } from "@radix-ui/themes";
import type { DownloadProgress, VoiceModel } from "./voiceApi";
import { formatBytes } from "./voiceChoices";

interface VoiceModelRowProps {
  model: VoiceModel;
  /** Present while this model is downloading. */
  progress: DownloadProgress | undefined;
  onDownload: () => void;
  onCancel: () => void;
  onRemove: () => void;
}

/** One speech model: what it is, what it costs to keep, and the button for what comes next. */
export function VoiceModelRow({ model, progress, onDownload, onCancel, onRemove }: VoiceModelRowProps) {
  const isDownloading = progress !== undefined;
  // The total is unknown for a moment at the start, so the bar shows no progress until it is known.
  const percentDownloaded =
    progress !== undefined && progress.totalBytes > 0
      ? Math.round((progress.downloadedBytes / progress.totalBytes) * 100)
      : 0;

  return (
    <Card asChild>
      <li>
        <Flex direction="column" gap="2">
          <Flex justify="between" align="center" gap="3">
            <Flex direction="column" gap="1">
              <Flex align="center" gap="2">
                <Text weight="medium">{model.name}</Text>
                {model.isInstalled && (
                  <Badge color="green" variant="soft">
                    Installed
                  </Badge>
                )}
              </Flex>
              <Text size="2" color="gray">
                {model.languages}. {model.note}
              </Text>
              <Text size="1" color="gray">
                {formatBytes(model.sizeBytes)} · Licence: {model.licence}
              </Text>
            </Flex>
            {isDownloading ? (
              <Button variant="soft" color="gray" onClick={onCancel}>
                Cancel
              </Button>
            ) : model.isInstalled ? (
              <Button variant="soft" color="red" onClick={onRemove}>
                Remove
              </Button>
            ) : (
              <Button onClick={onDownload}>Download</Button>
            )}
          </Flex>
          {isDownloading && (
            <Progress
              value={percentDownloaded}
              max={100}
              aria-label={`Downloading ${model.name}`}
            />
          )}
        </Flex>
      </li>
    </Card>
  );
}
