import { useEffect, useState } from "react";
import { ExternalLink, Film, FolderOpen, Settings2, X } from "lucide-react";
import { Button } from "../components/ui/button";
import { Card } from "../components/ui/card";
import { ipc } from "../lib/ipc";
import { errorText } from "../lib/use-workspace";
import type { SelectedFile, Settings } from "../types";
import {
  mediaIpc,
  type Codec,
  type Container,
  type EngineStatus,
  type MediaAction,
  type MediaMetadata,
  type Mode,
} from "./ipc";

const codecs: Record<Codec, string> = {
  h264: "H.264",
  hevc: "H.265 (HEVC)",
  vp9: "VP9",
  mpeg4: "MPEG-4",
};
const profiles = {
  compact: { label: "Компактный", height: 720, video: 1200, audio: 96 },
  balanced: {
    label: "Сбалансированный",
    height: 1080,
    video: 3500,
    audio: 160,
  },
  quality: { label: "Высокое качество", height: 0, video: 8000, audio: 256 },
} as const;
type Profile = keyof typeof profiles;

function formatDuration(ms: number) {
  const seconds = Math.floor(ms / 1000);
  const parts = [
    Math.floor(seconds / 3600),
    Math.floor(seconds / 60) % 60,
    seconds % 60,
  ];
  return parts.map((value) => String(value).padStart(2, "0")).join(":");
}

interface Props {
  incoming?: SelectedFile;
  directory: string | null;
  updateSettings: (settings: Settings) => void;
  onSubmit: () => void;
}

export function MediaWorkspace({
  incoming,
  directory,
  updateSettings,
  onSubmit,
}: Props) {
  const [engine, setEngine] = useState<EngineStatus>();
  const [settings, setSettings] = useState(false);
  const [selected, setSelected] = useState<{
    file: SelectedFile;
    metadata: MediaMetadata;
  }>();
  const [mode, setMode] = useState<Mode>("video");
  const [formatChoice, setFormatChoice] = useState<Container>("mp4");
  const [codecChoice, setCodecChoice] = useState<Codec>("h264");
  const [track, setTrack] = useState<number | null>(null);
  const [height, setHeight] = useState(1080);
  const [fps, setFps] = useState(0);
  const [videoRate, setVideoRate] = useState(3500);
  const [audioRate, setAudioRate] = useState(160);
  const [profile, setProfile] = useState<Profile | "custom">("balanced");
  const [start, setStart] = useState("");
  const [end, setEnd] = useState("");
  const [saved, setSaved] = useState(Boolean(directory));
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    let active = true;
    void mediaIpc.engine().then(
      (status) => {
        if (active) setEngine(status);
      },
      (reason) => {
        if (active) setError(errorText(reason));
      },
    );
    return () => {
      active = false;
    };
  }, []);

  useEffect(() => {
    if (!incoming) return;
    let active = true;
    void mediaIpc.metadata(incoming.id).then(
      (metadata) => {
        if (!active) return;
        setSelected({ file: incoming, metadata });
        setTrack(metadata.audio[0]?.index ?? null);
        setMode(metadata.video ? "video" : "audio");
      },
      (reason) => {
        if (active) setError(errorText(reason));
      },
    );
    return () => {
      active = false;
    };
  }, [incoming]);

  const metadata = selected?.metadata;
  const caps = engine?.capabilities;
  const formats: Container[] = !caps
    ? []
    : mode === "audio"
      ? caps.audio
      : mode === "remux"
        ? caps.remux.filter((container) =>
            metadata?.remux.some((option) => option.container === container),
          )
        : [...new Set(caps.video.map((profile) => profile.container))];
  const container = formats.includes(formatChoice) ? formatChoice : formats[0];
  const videoProfiles =
    caps?.video.filter((profile) => profile.container === container) ?? [];
  const codec =
    videoProfiles.find((profile) => profile.codec === codecChoice) ??
    videoProfiles[0];
  const remux = metadata?.remux.find(
    (option) => option.container === container,
  );
  const lossyAudio = container !== "wav" && container !== "flac";
  const startMs =
    mode === "remux" || start === "" ? 0 : Math.round(Number(start) * 1000);
  const endMs =
    mode === "remux" || end === "" ? null : Math.round(Number(end) * 1000);
  const trackDuration =
    mode === "audio"
      ? metadata?.audio.find((item) => item.index === track)?.durationMs
      : null;
  const timelineMs = trackDuration ?? metadata?.durationMs;
  const final = endMs ?? timelineMs;
  const intervalValid =
    Number.isSafeInteger(startMs) &&
    startMs >= 0 &&
    (final == null
      ? startMs === 0
      : Number.isSafeInteger(final) && final > startMs && final <= 7_200_000) &&
    (endMs == null ||
      (endMs - startMs >= 100 && (timelineMs == null || endMs <= timelineMs)));
  const trackValid =
    mode === "audio"
      ? track !== null
      : track === null ||
        (mode === "video"
          ? codec?.audio === true
          : remux?.audioTracks.includes(track) === true);
  const bitrateValid =
    (mode !== "video" ||
      (Number.isInteger(videoRate) &&
        videoRate >= 100 &&
        videoRate <= 30_000)) &&
    (mode === "remux" ||
      track === null ||
      !lossyAudio ||
      (Number.isInteger(audioRate) && audioRate >= 32 && audioRate <= 320));
  const estimate =
    final && final > startMs && mode !== "remux" && lossyAudio && bitrateValid
      ? ((final - startMs) *
          ((mode === "video" ? videoRate : 0) +
            (track === null ? 0 : audioRate))) /
        8
      : 0;

  async function act(action: () => Promise<void>) {
    setBusy(true);
    setError("");
    try {
      await action();
    } catch (reason) {
      setError(errorText(reason));
    } finally {
      setBusy(false);
    }
  }

  function applyProfile(id: Profile | "custom") {
    setProfile(id);
    if (id === "custom") return;
    const preset = profiles[id];
    setHeight(preset.height);
    setVideoRate(preset.video);
    setAudioRate(preset.audio);
    setFps(0);
  }

  function options(): MediaAction | undefined {
    if (!container) return;
    if (mode === "audio")
      return { kind: mode, container, audioKbps: audioRate };
    if (mode === "remux") return { kind: mode, container };
    if (codec)
      return {
        kind: mode,
        container,
        codec: codec.codec,
        height: height || null,
        fps: fps || null,
        videoKbps: videoRate,
        audioKbps: audioRate,
      };
  }

  const action = options();
  const valid = Boolean(
    selected &&
    engine?.version &&
    action &&
    intervalValid &&
    trackValid &&
    bitrateValid,
  );

  return (
    <div className="converter">
      <div className="section-head">
        <p className="muted">
          Конвертация, извлечение звука и смена контейнера
        </p>
        <Button
          variant="outline"
          disabled={busy}
          aria-expanded={settings}
          onClick={() => setSettings(!settings)}
        >
          <Settings2 size={16} />
          FFmpeg
        </Button>
      </div>
      {!engine && !error && (
        <p role="status" className="muted">
          Проверяем FFmpeg…
        </p>
      )}
      {error && (
        <p className="notice" role="alert">
          {error}
        </p>
      )}
      {(settings || engine?.problem) && (
        <Card className="settings-card">
          <h2>FFmpeg и ffprobe</h2>
          <p className={engine?.problem ? "problem" : "muted"}>
            {engine?.problem?.message ?? engine?.version}
          </p>
          {engine?.license && (
            <p className="muted">
              {engine.source === "manual"
                ? "Выбран вручную"
                : engine.source === "bundled"
                  ? "Установлен вместе с FileForge"
                  : "Системная установка"}{" "}
              · {engine.license}
            </p>
          )}
          {engine?.path && <p className="path">{engine.path}</p>}
          <div className="engine-actions">
            <Button
              variant="outline"
              disabled={busy}
              onClick={() =>
                void act(async () => {
                  const status = await mediaIpc.pickEngine();
                  if (status) {
                    setEngine(status);
                    setSelected(undefined);
                  }
                })
              }
            >
              Указать путь
            </Button>
            <Button
              variant="outline"
              disabled={busy}
              onClick={() =>
                void act(async () => {
                  setEngine(await mediaIpc.engine());
                })
              }
            >
              Проверить снова
            </Button>
            {engine?.source === "manual" && (
              <Button
                variant="outline"
                disabled={busy}
                onClick={() =>
                  void act(async () => {
                    setEngine(await mediaIpc.resetEngine());
                    setSelected(undefined);
                  })
                }
              >
                Автопоиск
              </Button>
            )}
            <Button
              variant="outline"
              disabled={busy}
              onClick={() => void act(() => mediaIpc.website())}
            >
              <ExternalLink size={16} />
              Официальная страница
            </Button>
          </div>
        </Card>
      )}
      {engine?.version && !selected && (
        <Card className="dropzone">
          <span className="empty-icon">
            <Film size={26} />
          </span>
          <h2>Добавьте видео или аудио</h2>
          <Button
            disabled={busy}
            onClick={() =>
              void act(async () => {
                const file = (await mediaIpc.pick())?.files[0];
                if (!file) return;
                const metadata = await mediaIpc.metadata(file.id);
                setSelected({ file, metadata });
                setTrack(metadata.audio[0]?.index ?? null);
                setMode(metadata.video ? "video" : "audio");
                setStart("");
                setEnd("");
              })
            }
          >
            {busy ? "Подождите…" : "Выбрать медиафайл"}
          </Button>
        </Card>
      )}
      {selected && metadata && (
        <>
          <Card className="settings-card">
            <div className="section-head">
              <div className="job-name">
                <h2>{selected.file.name}</h2>
                <p className="muted">
                  {metadata.durationMs == null
                    ? "Длительность неизвестна"
                    : formatDuration(metadata.durationMs)}
                  {metadata.video &&
                    ` · ${metadata.video.width} × ${metadata.video.height} · ${metadata.video.codec.toUpperCase()}`}
                  {metadata.video?.fps &&
                    ` · ${metadata.video.fps.toLocaleString("ru-RU", { maximumFractionDigits: 2 })} кадр/с`}
                </p>
              </div>
              <button
                className="icon-button"
                aria-label="Убрать медиафайл"
                disabled={busy}
                onClick={() => setSelected(undefined)}
              >
                <X size={18} />
              </button>
            </div>
            <div className="form-grid pdf-fields">
              <label>
                Операция
                <select
                  value={mode}
                  disabled={busy}
                  onChange={(event) => setMode(event.target.value as Mode)}
                >
                  {metadata.video && (
                    <>
                      <option value="video">Перекодировать видео</option>
                      <option value="remux">
                        Сменить контейнер без перекодирования
                      </option>
                    </>
                  )}
                  {metadata.audio.length > 0 && (
                    <option value="audio">
                      {metadata.video ? "Извлечь звук" : "Конвертировать аудио"}
                    </option>
                  )}
                </select>
              </label>
              <label>
                Формат
                <select
                  value={container ?? ""}
                  disabled={busy || !formats.length}
                  onChange={(event) =>
                    setFormatChoice(event.target.value as Container)
                  }
                >
                  {!formats.length && (
                    <option value="">Нет совместимых форматов</option>
                  )}
                  {formats.map((format) => (
                    <option key={format} value={format}>
                      {format.toUpperCase()}
                    </option>
                  ))}
                </select>
              </label>
              {mode === "video" && (
                <label>
                  Видеокодек
                  <select
                    value={codec?.codec ?? ""}
                    disabled={busy || !videoProfiles.length}
                    onChange={(event) =>
                      setCodecChoice(event.target.value as Codec)
                    }
                  >
                    {!videoProfiles.length && (
                      <option value="">Нет доступных кодеков</option>
                    )}
                    {videoProfiles.map((profile) => (
                      <option key={profile.codec} value={profile.codec}>
                        {codecs[profile.codec]}
                      </option>
                    ))}
                  </select>
                </label>
              )}
              <label>
                Звуковая дорожка
                <select
                  value={track ?? ""}
                  disabled={busy}
                  onChange={(event) =>
                    setTrack(
                      event.target.value === ""
                        ? null
                        : Number(event.target.value),
                    )
                  }
                >
                  <option value="" disabled={mode === "audio"}>
                    Без звука
                  </option>
                  {metadata.audio.map((item) => (
                    <option key={item.index} value={item.index}>
                      {item.index + 1} · {item.codec.toUpperCase()}
                      {item.language && ` · ${item.language}`}
                      {item.channels && ` · каналов: ${item.channels}`}
                    </option>
                  ))}
                </select>
              </label>
            </div>
            {mode === "remux" && (
              <p className="muted">
                Потоки переносятся целиком. Для обрезки выберите
                перекодирование.
              </p>
            )}
            {!trackValid && (
              <p className="problem" role="status">
                {mode === "audio"
                  ? "Выберите звуковую дорожку."
                  : "Эта дорожка несовместима с выбранной комбинацией. Выберите другую дорожку или вариант «Без звука»."}
              </p>
            )}
          </Card>
          {mode !== "remux" && (
            <Card className="settings-card">
              <h2>Качество и обрезка</h2>
              <div className="form-grid pdf-fields">
                <label>
                  Профиль
                  <select
                    value={profile}
                    disabled={busy}
                    onChange={(event) =>
                      applyProfile(event.target.value as Profile | "custom")
                    }
                  >
                    {Object.entries(profiles).map(([id, entry]) => (
                      <option key={id} value={id}>
                        {entry.label}
                      </option>
                    ))}
                    <option value="custom">Свои параметры</option>
                  </select>
                </label>
                {mode === "video" && (
                  <>
                    <label>
                      Высота видео
                      <select
                        value={height}
                        disabled={busy}
                        onChange={(event) => {
                          setHeight(Number(event.target.value));
                          setProfile("custom");
                        }}
                      >
                        <option value={0}>Как в исходнике</option>
                        {[360, 480, 720, 1080, 1440, 2160].map((value) => (
                          <option key={value} value={value}>
                            До {value} пкс
                          </option>
                        ))}
                      </select>
                    </label>
                    <label>
                      Частота кадров
                      <select
                        value={fps}
                        disabled={busy}
                        onChange={(event) => {
                          setFps(Number(event.target.value));
                          setProfile("custom");
                        }}
                      >
                        <option value={0}>Как в исходнике</option>
                        {[15, 24, 25, 30, 50, 60].map((value) => (
                          <option key={value} value={value}>
                            {value} кадр/с
                          </option>
                        ))}
                      </select>
                    </label>
                    <label>
                      Битрейт видео, кбит/с
                      <input
                        type="number"
                        min={100}
                        max={30000}
                        step={100}
                        value={videoRate || ""}
                        disabled={busy}
                        onChange={(event) => {
                          setVideoRate(event.target.valueAsNumber || 0);
                          setProfile("custom");
                        }}
                      />
                    </label>
                  </>
                )}
                {track !== null && lossyAudio && (
                  <label>
                    Битрейт звука, кбит/с
                    <input
                      type="number"
                      min={32}
                      max={320}
                      value={audioRate || ""}
                      disabled={busy}
                      onChange={(event) => {
                        setAudioRate(event.target.valueAsNumber || 0);
                        setProfile("custom");
                      }}
                    />
                  </label>
                )}
                <label>
                  Начало, с
                  <input
                    type="number"
                    min={0}
                    step={0.001}
                    value={start}
                    placeholder="0"
                    disabled={busy}
                    onChange={(event) => setStart(event.target.value)}
                  />
                </label>
                <label>
                  Конец, с
                  <input
                    type="number"
                    min={0}
                    step={0.001}
                    value={end}
                    placeholder={
                      timelineMs == null
                        ? "До конца файла"
                        : String(timelineMs / 1000)
                    }
                    disabled={busy}
                    onChange={(event) => setEnd(event.target.value)}
                  />
                </label>
              </div>
              {!intervalValid && (
                <p className="problem" role="status">
                  Проверьте границы фрагмента. Можно обработать до 2 часов.
                </p>
              )}
              {!bitrateValid && (
                <p className="problem" role="status">
                  Допустимый битрейт видео от 100 до 30 000 кбит/с, звука от 32
                  до 320 кбит/с.
                </p>
              )}
              {estimate > 0 && intervalValid && (
                <p className="muted">
                  Примерный размер результата —{" "}
                  {(estimate / 1048576).toLocaleString("ru-RU", {
                    maximumFractionDigits: 1,
                  })}{" "}
                  МиБ
                </p>
              )}
            </Card>
          )}
          <Card className="settings-card">
            <h2>Сохранение результата</h2>
            <div className="destination">
              <label>
                Папка результата
                <select
                  disabled={busy}
                  value={saved && directory ? "chosen" : "source"}
                  onChange={(event) =>
                    setSaved(event.target.value === "chosen")
                  }
                >
                  <option value="source">Рядом с исходным файлом</option>
                  {directory && <option value="chosen">Выбранная папка</option>}
                </select>
              </label>
              <Button
                variant="outline"
                disabled={busy}
                onClick={() =>
                  void act(async () => {
                    const settings = await ipc.chooseDirectory();
                    if (settings) {
                      updateSettings(settings);
                      setSaved(true);
                    }
                  })
                }
              >
                <FolderOpen size={16} />
                Выбрать папку
              </Button>
            </div>
            {saved && directory && <p className="path">{directory}</p>}
          </Card>
          <div className="convert-footer">
            <Button
              disabled={!valid || busy}
              onClick={() =>
                void act(async () => {
                  if (!action) return;
                  await mediaIpc.submit({
                    input: selected.file.id,
                    action,
                    audioTrack: track,
                    startMs,
                    endMs,
                    useSavedDirectory: Boolean(saved && directory),
                  });
                  onSubmit();
                })
              }
            >
              {busy ? "Подождите…" : "Запустить обработку"}
            </Button>
          </div>
        </>
      )}
    </div>
  );
}
