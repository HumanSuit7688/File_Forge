import { useState } from "react";
import { FolderOpen } from "lucide-react";
import { Button } from "../components/ui/button";
import { Card } from "../components/ui/card";
import { ipc } from "../lib/ipc";
import { errorText } from "../lib/use-workspace";
import { Licenses } from "./Licenses";
import type { Parallelism, Settings } from "../types";

export function SettingsPage({
  settings,
  update,
}: {
  settings: Settings;
  update: (settings: Settings) => void;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [showLicenses, setShowLicenses] = useState(false);

  async function save(action: () => Promise<Settings | null>) {
    setBusy(true);
    setError("");
    try {
      const next = await action();
      if (next) update(next);
    } catch (reason) {
      setError(errorText(reason));
    } finally {
      setBusy(false);
    }
  }

  if (showLicenses) return <Licenses back={() => setShowLicenses(false)} />;

  return (
    <div className="converter">
      {error && (
        <p className="notice" role="alert">
          {error}
        </p>
      )}
      <Card className="settings-card">
        <h2>Очередь</h2>
        <label className="pdf-select">
          Режим обработки
          <select
            value={settings.parallelism}
            disabled={busy}
            onChange={(event) => {
              const policy = event.target.value as Parallelism;
              void save(() => ipc.setParallelism(policy));
            }}
          >
            <option value="balanced">Сбалансированный · до двух задач</option>
            <option value="sequential">Последовательный · одна задача</option>
          </select>
        </label>
        <p className="muted">
          Новый режим применяется к ожидающим задачам. Одновременно выполняется
          не более одной задачи FFmpeg.
        </p>
      </Card>
      <Card className="settings-card">
        <h2>Папка результата</h2>
        {settings.directory && <p className="path">{settings.directory}</p>}
        <Button
          variant="outline"
          disabled={busy}
          onClick={() => void save(ipc.chooseDirectory)}
        >
          <FolderOpen size={16} /> Выбрать папку
        </Button>
      </Card>
      <Card className="settings-card">
        <h2>О FileForge</h2>
        <Button variant="outline" onClick={() => setShowLicenses(true)}>
          Лицензии сторонних компонентов
        </Button>
      </Card>
    </div>
  );
}
