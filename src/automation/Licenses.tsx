import { useEffect, useState } from "react";
import { Button } from "../components/ui/button";
import { Card } from "../components/ui/card";
import { ipc, type LicenseSummary } from "../lib/ipc";
import { errorText } from "../lib/use-workspace";

export function Licenses({ back }: { back: () => void }) {
  const [items, setItems] = useState<LicenseSummary[]>();
  const [selected, setSelected] = useState<{ title: string; text: string }>();
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    let active = true;
    void ipc.licenses().then(
      (items) => {
        if (active) setItems(items);
      },
      (reason) => {
        if (active) setError(errorText(reason));
      },
    );
    return () => {
      active = false;
    };
  }, []);

  async function read(item: LicenseSummary) {
    setSelected(undefined);
    setError("");
    setLoading(true);
    try {
      setSelected({ title: item.title, text: await ipc.licenseText(item.id) });
    } catch (reason) {
      setError(errorText(reason));
    } finally {
      setLoading(false);
    }
  }

  return (
    <div className="converter">
      <div className="section-head">
        <h2>Лицензии сторонних компонентов</h2>
        <Button variant="outline" onClick={back}>
          Назад к настройкам
        </Button>
      </div>
      {error && (
        <p className="notice" role="alert">
          {error}
        </p>
      )}
      {(!items || loading) && !error && (
        <p role="status">Читаем сведения о лицензиях…</p>
      )}
      {items && (
        <Card>
          <ul className="rows">
            {items.map((item) => (
              <li key={item.id}>
                <div className="job-name">
                  <strong>{item.title}</strong>
                  {!item.available && (
                    <small>Текст отсутствует в этой сборке</small>
                  )}
                </div>
                {item.available && (
                  <Button
                    variant="outline"
                    disabled={loading}
                    aria-label={`Лицензия: ${item.title}`}
                    onClick={() => void read(item)}
                  >
                    Читать
                  </Button>
                )}
              </li>
            ))}
          </ul>
        </Card>
      )}
      {selected && (
        <Card className="settings-card">
          <h3>{selected.title}</h3>
          <pre
            className="license-text"
            tabIndex={0}
            aria-label={`Текст лицензии: ${selected.title}`}
          >
            {selected.text}
          </pre>
        </Card>
      )}
      <Card className="settings-card">
        <h3>Microsoft Edge WebView2</h3>
        <p>Условия Microsoft входят в поставку среды выполнения.</p>
      </Card>
    </div>
  );
}
