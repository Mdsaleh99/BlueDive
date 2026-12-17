import { useCallback, useEffect, useState } from "react";
import type { Api } from "../lib/api";

/**
 * Whether the user has agreed, this session, to let BlueDive click and type for real. The core
 * keeps the agreement and checks it for every run; this only mirrors it so the screen can offer
 * the acting modes.
 */
export function useActingConsent(api: Pick<Api, "grantActingConsent" | "isActingConsented">) {
  const [isAllowed, setIsAllowed] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);

  // The agreement may already exist: the dashboard can be reopened during a session.
  useEffect(() => {
    let isCurrent = true;
    async function readAgreement(): Promise<void> {
      try {
        const isConsented = await api.isActingConsented();
        if (isCurrent) setIsAllowed(isConsented);
      } catch (readError) {
        console.error("Could not read the agreement to act:", readError);
      }
    }
    void readAgreement();
    return () => {
      isCurrent = false;
    };
  }, [api]);

  const grant = useCallback(async () => {
    try {
      await api.grantActingConsent();
      setProblem(null);
      setIsAllowed(true);
    } catch (grantError) {
      console.error("Could not record the agreement to act:", grantError);
      setProblem("Could not save your agreement. Please try again.");
    }
  }, [api]);

  return { isAllowed, problem, grant };
}
