import { useEffect, useState } from "react";
import { type InputDevice, type VoiceApi, describeCoreError } from "./voiceApi";

/** The microphones Windows reports. A failure leaves the list empty and says why. */
export function useInputDevices(api: VoiceApi): { devices: InputDevice[]; error: string | null } {
  const [devices, setDevices] = useState<InputDevice[]>([]);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let isMounted = true;
    async function readDevices(): Promise<void> {
      try {
        const listedDevices = await api.listInputDevices();
        if (isMounted) setDevices(listedDevices);
      } catch (listError) {
        if (isMounted) setError(describeCoreError(listError));
      }
    }
    void readDevices();
    return () => {
      isMounted = false;
    };
  }, [api]);

  return { devices, error };
}
