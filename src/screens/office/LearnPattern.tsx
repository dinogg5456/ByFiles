// The shape of the new names: parts in a row that can be dragged, removed and added.
import { closestCenter, DndContext, KeyboardSensor, PointerSensor, useSensor, useSensors, type DragEndEvent } from "@dnd-kit/core";
import { horizontalListSortingStrategy, SortableContext, sortableKeyboardCoordinates } from "@dnd-kit/sortable";
import { Plus, X } from "lucide-react";
import { Fragment } from "react";
import { moveItem, useSortableItem } from "../../components/Sortable";
import { useT } from "../../i18n";
import type { NameFacts } from "../../lib/api";
import { NAME_PARTS, partText, type NamePart } from "../../lib/learn";

const SEPARATORS = [" ", " - ", "_"];

interface PatternProps { parts: NamePart[]; separator: string; /** A document already read, to show what each part looks like. */ example: NameFacts | null; disabled: boolean; onParts: (parts: NamePart[]) => void; onSeparator: (separator: string) => void }
export function NamePattern({ parts, separator, example, disabled, onParts, onSeparator }: PatternProps) {
  const t = useT();
  const texts = t.learn.rename;
  const sensors = useSensors(useSensor(PointerSensor, { activationConstraint: { distance: 5 } }), useSensor(KeyboardSensor, { coordinateGetter: sortableKeyboardCoordinates }));
  const place = (id: unknown) => parts.indexOf(id as NamePart) + 1;
  function onDragEnd({ active, over }: DragEndEvent) {
    if (over && over.id !== active.id) onParts(moveItem(parts, place(active.id) - 1, place(over.id) - 1));
  }
  return (
    <section className="pattern" aria-label={texts.pattern}>
      <h2>{texts.pattern}</h2>
      <DndContext
        sensors={sensors}
        collisionDetection={closestCenter}
        onDragEnd={onDragEnd}
        accessibility={{
          screenReaderInstructions: { draggable: t.sort.instructions },
          announcements: {
            onDragStart: ({ active }) => t.sort.lifted(place(active.id), parts.length),
            onDragOver: ({ over }) => (over ? t.sort.moved(place(over.id), parts.length) : undefined),
            onDragEnd: ({ active, over }) => t.sort.dropped(place(over?.id ?? active.id), parts.length),
            onDragCancel: () => t.sort.cancelled,
          },
        }}
      >
        <SortableContext items={parts} strategy={horizontalListSortingStrategy} disabled={disabled}>
          <ol className="pattern-parts">
            {parts.map((part, i) => (
              <Fragment key={part}>
                {i > 0 ? (
                  <li className="pattern-gap" aria-hidden>
                    {separator.trim() || "·"}
                  </li>
                ) : null}
                <Part part={part} sample={example && part !== "original" ? partText(part, example, "", (kind) => texts.kinds[kind], t.locale) : ""} disabled={disabled} onRemove={() => onParts(parts.filter((other) => other !== part))} />
              </Fragment>
            ))}
            {NAME_PARTS.filter((part) => !parts.includes(part)).map((part) => (
              <li key={part}>
                <button type="button" className="pattern-add" disabled={disabled} aria-label={texts.addPart(texts.parts[part])} onClick={() => onParts([...parts, part])}>
                  <Plus size={14} aria-hidden />
                  {texts.parts[part]}
                </button>
              </li>
            ))}
          </ol>
        </SortableContext>
      </DndContext>
      <label className="pattern-separator">
        {texts.separator}
        <select className="input" value={separator} disabled={disabled} onChange={(event) => onSeparator(event.target.value)}>
          {SEPARATORS.map((value) => (
            <option key={value} value={value}>
              {texts.separators[value]}
            </option>
          ))}
        </select>
      </label>
    </section>
  );
}

function Part({ part, sample, disabled, onRemove }: { part: NamePart; sample: string; disabled: boolean; onRemove: () => void }) {
  const t = useT();
  const texts = t.learn.rename;
  const { itemRef, itemStyle, handle, isDragging } = useSortableItem(part);
  return (
    <li ref={itemRef} style={itemStyle} className="pattern-part" data-lifted={isDragging || undefined}>
      <button type="button" {...handle} disabled={disabled} aria-label={t.sort.handle(texts.parts[part])}>
        <strong>{texts.parts[part]}</strong>
        <small>{sample || "\u00a0"}</small>
      </button>
      <button type="button" className="pattern-remove" disabled={disabled} aria-label={texts.removePart(texts.parts[part])} title={texts.removePart(texts.parts[part])} onClick={onRemove}>
        <X size={13} aria-hidden />
      </button>
    </li>
  );
}
