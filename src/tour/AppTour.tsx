import { useLayoutEffect, useRef, useState } from "react";
import { Button } from "../components/ui/button";
import "./tour.css";

const steps = [
  {
    targets: ["dropzone"],
    title: "Добавьте файлы",
    description:
      "Перетащите файлы сюда или нажмите «Добавить файлы». FileForge определит их типы и предложит доступные действия.",
  },
  {
    targets: ["shortcuts"],
    title: "Выберите операцию",
    description:
      "Быстрые действия открывают нужный инструмент. Перед запуском выберите формат и папку результата. Для изображений можно проверить предпросмотр.",
  },
  {
    targets: ["queue", "history"],
    title: "Следите за обработкой",
    description:
      "В «Очереди» виден ход работы. В «Истории» можно открыть готовый результат или повторить поддерживаемую операцию.",
  },
  {
    targets: ["automation"],
    title: "Сохраните повторяющиеся действия",
    description:
      "В «Автоматизации» можно сохранить цепочку действий как пресет. Например, преобразовать Markdown в DOCX, а затем в PDF.",
  },
  {
    targets: ["settings", "training"],
    title: "Настройте FileForge под себя",
    description:
      "В «Настройках» можно выбрать папку для результатов. Чтобы снова пройти этот тур, нажмите «Обучение» в боковой панели.",
  },
];

type Bounds = Pick<DOMRect, "left" | "top" | "right" | "bottom">;

const margin = 14;
const gap = 12;

function frame(bounds: Bounds) {
  const { left, top, right, bottom } = bounds;
  return `M ${left} ${top} H ${right} V ${bottom} H ${left} Z`;
}

function measure(anchors: HTMLElement[], card: HTMLElement) {
  const viewport = {
    left: 0,
    top: 0,
    right: window.innerWidth,
    bottom: window.innerHeight,
  };
  const holes = anchors
    .map((anchor) => {
      const { left, top, right, bottom } = anchor.getBoundingClientRect();
      return {
        left: Math.max(0, left - 1),
        top: Math.max(0, top - 1),
        right: Math.min(viewport.right, right + 1),
        bottom: Math.min(viewport.bottom, bottom + 1),
      };
    })
    .filter(({ left, top, right, bottom }) => right > left && bottom > top);
  const { width, height } = card.getBoundingClientRect();
  const maxLeft = Math.max(margin, viewport.right - width - margin);
  const maxTop = Math.max(margin, viewport.bottom - height - margin);
  const leftEdge = Math.min(...holes.map(({ left }) => left));
  const topEdge = Math.min(...holes.map(({ top }) => top));
  const rightEdge = Math.max(...holes.map(({ right }) => right));
  const bottomEdge = Math.max(...holes.map(({ bottom }) => bottom));
  const alignedLeft = Math.max(margin, Math.min(leftEdge, maxLeft));
  const alignedTop = Math.max(margin, Math.min(topEdge, maxTop));
  const options = [
    { left: alignedLeft, top: bottomEdge + gap },
    { left: rightEdge + gap, top: alignedTop },
    { left: alignedLeft, top: topEdge - height - gap },
    { left: leftEdge - width - gap, top: alignedTop },
  ];
  const position = (holes.length > 0 &&
    options.find(
      ({ left, top }) =>
        left >= margin && left <= maxLeft && top >= margin && top <= maxTop,
    )) || { left: maxLeft, top: maxTop };
  return {
    ...position,
    spotlight: `path(evenodd, "${[viewport, ...holes].map(frame).join(" ")}")`,
  };
}

export function AppTour({ onClose }: { onClose: () => void }) {
  const [index, setIndex] = useState(0);
  const [layout, setLayout] = useState<ReturnType<typeof measure>>();
  const dialog = useRef<HTMLDialogElement>(null);
  const card = useRef<HTMLElement>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const step = steps[index];
  const last = index === steps.length - 1;

  useLayoutEffect(() => {
    const element = dialog.current;
    if (!element) return;
    element.showModal();
    return () => element.close();
  }, []);

  useLayoutEffect(() => {
    const panel = card.current;
    if (!panel) return;
    const anchors = step.targets
      .map((target) =>
        document.querySelector<HTMLElement>(`[data-tour-target="${target}"]`),
      )
      .filter((element) => element !== null);
    for (const anchor of anchors) {
      anchor.scrollIntoView({ block: "nearest", inline: "nearest" });
    }

    const update = () => setLayout(measure(anchors, panel));
    const observer = new ResizeObserver(update);
    observer.observe(panel);
    for (const anchor of anchors) observer.observe(anchor);
    window.addEventListener("resize", update);
    window.addEventListener("scroll", update, true);
    heading.current?.focus({ preventScroll: true });
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", update);
      window.removeEventListener("scroll", update, true);
    };
  }, [step]);

  return (
    <dialog
      className="app-tour"
      ref={dialog}
      aria-labelledby="tour-title"
      aria-describedby="tour-description"
      onCancel={(event) => {
        event.preventDefault();
        onClose();
      }}
    >
      <div
        className="app-tour-shade"
        aria-hidden="true"
        style={{ clipPath: layout?.spotlight }}
      />
      <section
        ref={card}
        className="app-tour-card"
        style={{ top: layout?.top, left: layout?.left }}
      >
        <p className="app-tour-progress">
          Обучение · Шаг {index + 1} из {steps.length}
        </p>
        <h2 id="tour-title" ref={heading} tabIndex={-1}>
          {step.title}
        </h2>
        <p id="tour-description">{step.description}</p>
        <div className="app-tour-actions">
          <Button variant="outline" onClick={onClose}>
            Пропустить
          </Button>
          <div className="app-tour-navigation">
            {index > 0 && (
              <Button variant="outline" onClick={() => setIndex(index - 1)}>
                Назад
              </Button>
            )}
            <Button onClick={last ? onClose : () => setIndex(index + 1)}>
              {last ? "Готово" : "Далее"}
            </Button>
          </div>
        </div>
      </section>
    </dialog>
  );
}
