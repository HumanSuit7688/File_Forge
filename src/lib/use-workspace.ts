import { useEffect, useState } from "react";
import { ipc } from "./ipc";
import { useQueue } from "../stores/queue";
import type { Operation } from "../types";

function errorText(error: unknown) {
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
  const [operations, setOperations] = useState<Operation[]>([]);
  const [phase, setPhase] = useState<"loading" | "ready" | "error">("loading");
  const [error, setError] = useState("");
  const [attempt, setAttempt] = useState(0);
  const [submitting, setSubmitting] = useState(false);
  const receive = useQueue((s) => s.receive);
  useEffect(() => {
    let active = true;
    let stop: undefined | (() => void);
    async function connect() {
      setPhase("loading");
      setError("");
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
        const [ops, snapshot] = await Promise.all([
          ipc.operations(),
          ipc.snapshot(),
        ]);
        if (!active) return;
        receive(snapshot);
        setOperations(ops);
        setPhase("ready");
      } catch (reason) {
        if (active) {
          setPhase("error");
          setError(errorText(reason));
        }
      }
    }
    void connect();
    return () => {
      active = false;
      stop?.();
    };
  }, [attempt, receive]);

  async function submit(operationId: string) {
    setSubmitting(true);
    setError("");
    try {
      await ipc.submit({ operationId, options: {} });
      receive(await ipc.snapshot());
    } catch (reason) {
      setError(errorText(reason));
    } finally {
      setSubmitting(false);
    }
  }
  return {
    operations,
    phase,
    error,
    submitting,
    submit,
    reconnect: () => setAttempt((n) => n + 1),
  };
}
