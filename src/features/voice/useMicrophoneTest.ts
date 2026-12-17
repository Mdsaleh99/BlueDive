import { useCallback, useEffect, useRef, useState } from "react";
import { type MicrophoneReport, type VoiceApi, describeCoreError } from "./voiceApi";

export interface MicrophoneTest {
  /** How loud the sound is right now while testing, from 0 to 1. */
  level: number;
  /** What the last test found, or `null` before the first test. */
  report: MicrophoneReport | null;
  isTesting: boolean;
  runTest: () => Promise<void>;
  error: string | null;
}

/**
 * Runs the two-second microphone check. The core stops listening by itself when the check ends;
 * if the page is closed before that, the late results are simply ignored.
 */
export function useMicrophoneTest(api: VoiceApi): MicrophoneTest {
  const [level, setLevel] = useState(0);
  const [report, setReport] = useState<MicrophoneReport | null>(null);
  const [isTesting, setIsTesting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const isMountedRef = useRef(true);

  useEffect(() => {
    isMountedRef.current = true;
    return () => {
      isMountedRef.current = false;
    };
  }, []);

  const runTest = useCallback(async (): Promise<void> => {
    setIsTesting(true);
    setReport(null);
    setError(null);
    setLevel(0);
    try {
      const finishedReport = await api.testMicrophone((measuredLevel) => {
        if (isMountedRef.current) setLevel(measuredLevel);
      });
      if (isMountedRef.current) setReport(finishedReport);
    } catch (testError) {
      if (isMountedRef.current) setError(describeCoreError(testError));
    } finally {
      if (isMountedRef.current) {
        setIsTesting(false);
        setLevel(0);
      }
    }
  }, [api]);

  return { level, report, isTesting, runTest, error };
}
