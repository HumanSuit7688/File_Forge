import { useEffect, useRef, useState } from "react";
import { ArrowLeft, ArrowRight, RotateCw } from "lucide-react";
import { Button } from "../components/ui/button";
import { pdfIpc, type PageEdit } from "./ipc";

export interface EditablePage extends PageEdit {
  included: boolean;
}

export function initialPages(count: number): EditablePage[] {
  return Array.from({ length: count }, (_, i) => ({
    page: i + 1,
    rotation: 0,
    included: true,
  }));
}

function Thumbnail({
  id,
  page,
  rotation,
}: {
  id: number;
  page: number;
  rotation: number;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const [image, setImage] = useState("");
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    const target = ref.current;
    if (!target) return;
    let active = true;
    const observer = new IntersectionObserver(
      (entries) => {
        if (!entries.some((entry) => entry.isIntersecting)) return;
        observer.disconnect();
        void pdfIpc.thumbnail(id, page).then(
          (bytes) => {
            if (active) setImage(bytes);
          },
          () => {
            if (active) setFailed(true);
          },
        );
      },
      { rootMargin: "90px" },
    );
    observer.observe(target);
    return () => {
      active = false;
      observer.disconnect();
    };
  }, [id, page]);

  return (
    <div ref={ref} className="pdf-thumb">
      {image ? (
        <img
          src={`data:image/png;base64,${image}`}
          alt={`Страница ${page}`}
          style={{ transform: `rotate(${rotation}deg)` }}
        />
      ) : (
        <span>{failed ? "Нет миниатюры" : "Загрузка…"}</span>
      )}
    </div>
  );
}

interface Props {
  fileId: number;
  pages: EditablePage[];
  edit: (pages: EditablePage[]) => void;
  thumbnails: boolean;
}

export function PageEditor({ fileId, pages, edit, thumbnails }: Props) {
  const [start, setStart] = useState(0);
  const size = 18;
  function move(from: number, direction: number) {
    const next = [...pages];
    const to = from + direction;
    if (to < 0 || to >= next.length) return;
    [next[to], next[from]] = [next[from], next[to]];
    edit(next);
  }
  return (
    <section className="pdf-editor" aria-labelledby="pdf-pages">
      <div className="section-head">
        <h2 id="pdf-pages">Страницы</h2>
        <button
          className="text-button"
          onClick={() => {
            edit(initialPages(pages.length));
            setStart(0);
          }}
        >
          Сбросить изменения
        </button>
      </div>
      <p className="muted">
        Оставьте нужные страницы, измените порядок или поверните их.
      </p>
      <ol className="pdf-grid" start={start + 1}>
        {pages.slice(start, start + size).map((page, index) => {
          const i = start + index;
          const change = (changes: Partial<EditablePage>) =>
            edit(
              pages.map((entry) =>
                entry.page === page.page ? { ...entry, ...changes } : entry,
              ),
            );
          return (
            <li
              key={page.page}
              className={page.included ? "pdf-page" : "pdf-page pdf-excluded"}
            >
              {thumbnails && (
                <Thumbnail
                  id={fileId}
                  page={page.page}
                  rotation={page.rotation}
                />
              )}
              <label>
                <input
                  type="checkbox"
                  checked={page.included}
                  onChange={(event) =>
                    change({ included: event.target.checked })
                  }
                />{" "}
                Страница {page.page}
              </label>
              <div className="pdf-page-actions">
                <button
                  className="icon-button"
                  aria-label={`Переместить страницу ${page.page} раньше`}
                  title="Переместить раньше"
                  disabled={i === 0}
                  onClick={() => move(i, -1)}
                >
                  <ArrowLeft size={16} />
                </button>
                <button
                  className="icon-button"
                  aria-label={`Переместить страницу ${page.page} позже`}
                  title="Переместить позже"
                  disabled={i === pages.length - 1}
                  onClick={() => move(i, 1)}
                >
                  <ArrowRight size={16} />
                </button>
                <button
                  className="icon-button"
                  aria-label={`Повернуть страницу ${page.page}`}
                  title={`Повернуть на 90° · сейчас ${page.rotation}°`}
                  onClick={() =>
                    change({ rotation: (page.rotation + 90) % 360 })
                  }
                >
                  <RotateCw size={16} />
                </button>
              </div>
            </li>
          );
        })}
      </ol>
      {pages.length > size && (
        <div className="pdf-pager">
          <Button
            variant="outline"
            disabled={start === 0}
            onClick={() => setStart(start - size)}
          >
            Назад
          </Button>
          <span>
            {start + 1}–{Math.min(start + size, pages.length)} из {pages.length}
          </span>
          <Button
            variant="outline"
            disabled={start + size >= pages.length}
            onClick={() => setStart(start + size)}
          >
            Дальше
          </Button>
        </div>
      )}
    </section>
  );
}
