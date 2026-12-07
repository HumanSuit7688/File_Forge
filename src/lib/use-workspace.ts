import { useEffect, useState } from "react";
import { ipc } from "./ipc";
import { useQueue } from "../stores/queue";
import type { RegisteredOperation, Settings } from "../types";

export function errorText(error: unknown) {
  if (
    typeof error === "object" &&
    error &&
    "message" in error &&
    typeof error.message === "string"
  )
    return error.message;
  return typeof error === "string" ? error : "Не удалось получить ответ ядра.";
}

export function useWorkspace() {
  const [operations, setOperations] = useState<RegisteredOperation[]>([]);
  const [settings, setSettings] = useState<Settings>({
    theme: null,
    directory: null,
    parallelism: "balanced",
    tourDismissed: false,
  });
  const [phase, setPhase] = useState<"loading" | "ready" | "error">("loading");
  const [error, setError] = useState("");
  const [attempt, setAttempt] = useState(0);
  const receive = useQueue((s) => s.receive);

  useEffect(() => {
    let active = true;
    let stop: undefined | (() => void);
    async function connect() {
      try {
        if (!ipc.available())
          throw Error("Откройте FileForge в отдельном окне приложения.");
        stop = await ipc.listen((snapshot) => {
          if (active) receive(snapshot);
        });
        if (!active) {
          stop();
          return;
        }
        const [ops, snapshot, settings] = await Promise.all([
          ipc.operations(),
          ipc.snapshot(),
          ipc.settings(),
        ]);
        if (!active) return;
        receive(snapshot);
        setOperations(ops);
        setSettings(settings);
        setPhase("ready");
      } catch (reason) {
        if (active) {
          stop?.();
          stop = undefined;
          setError(errorText(reason));
          setPhase("error");
        }
      }
    }
    void connect();
    return () => {
      active = false;
      stop?.();
    };
  }, [attempt, receive]);

  return {
    operations,
    settings,
    setSettings,
    phase,
    error,
    reconnect: () => {
      setError("");
      setPhase("loading");
      setAttempt((n) => n + 1);
    },
  };
}
