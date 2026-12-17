import { useCallback, useEffect, useRef, useState } from "react";
import {
  type DownloadProgress,
  type VoiceApi,
  type VoiceModel,
  describeCoreError,
} from "./voiceApi";

export interface VoiceModels {
  models: VoiceModel[];
  /** Progress of the downloads that are running now, by model id. */
  downloadProgress: Record<string, DownloadProgress>;
  startDownload: (modelId: string) => Promise<void>;
  cancelDownload: (modelId: string) => Promise<void>;
  removeModel: (modelId: string) => Promise<void>;
  error: string | null;
}

/** Lists the speech models and runs their downloads and removals. */
export function useVoiceModels(api: VoiceApi): VoiceModels {
  const [models, setModels] = useState<VoiceModel[]>([]);
  const [downloadProgress, setDownloadProgress] = useState<Record<string, DownloadProgress>>({});
  const [error, setError] = useState<string | null>(null);
  const isMountedRef = useRef(true);
  // A cancelled download ends with an error from the core. That is not a problem to show.
  const cancelledModelIdsRef = useRef(new Set<string>());

  useEffect(() => {
    isMountedRef.current = true;
    return () => {
      isMountedRef.current = false;
    };
  }, []);

  const refreshModels = useCallback(async (): Promise<void> => {
    try {
      const listedModels = await api.listModels();
      if (isMountedRef.current) setModels(listedModels);
    } catch (listError) {
      if (isMountedRef.current) setError(describeCoreError(listError));
    }
  }, [api]);

  useEffect(() => {
    void refreshModels();
  }, [refreshModels]);

  const startDownload = useCallback(
    async (modelId: string): Promise<void> => {
      cancelledModelIdsRef.current.delete(modelId);
      setError(null);
      setDownloadProgress((current) => ({
        ...current,
        [modelId]: { modelId, downloadedBytes: 0, totalBytes: 0 },
      }));
      try {
        await api.downloadModel(modelId, (progress) => {
          if (isMountedRef.current) {
            setDownloadProgress((current) => ({ ...current, [modelId]: progress }));
          }
        });
      } catch (downloadError) {
        if (isMountedRef.current && !cancelledModelIdsRef.current.has(modelId)) {
          setError(describeCoreError(downloadError));
        }
      } finally {
        if (isMountedRef.current) {
          setDownloadProgress((current) => {
            const { [modelId]: _finished, ...others } = current;
            return others;
          });
        }
        await refreshModels();
      }
    },
    [api, refreshModels],
  );

  const cancelDownload = useCallback(
    async (modelId: string): Promise<void> => {
      cancelledModelIdsRef.current.add(modelId);
      try {
        await api.cancelDownload(modelId);
      } catch (cancelError) {
        if (isMountedRef.current) setError(describeCoreError(cancelError));
      }
    },
    [api],
  );

  const removeModel = useCallback(
    async (modelId: string): Promise<void> => {
      setError(null);
      try {
        await api.removeModel(modelId);
      } catch (removeError) {
        if (isMountedRef.current) setError(describeCoreError(removeError));
      }
      await refreshModels();
    },
    [api, refreshModels],
  );

  return { models, downloadProgress, startDownload, cancelDownload, removeModel, error };
}
