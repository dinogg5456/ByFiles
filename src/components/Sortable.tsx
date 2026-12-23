import { closestCenter, DndContext, KeyboardSensor, PointerSensor, useSensor, useSensors, type DragEndEvent, type UniqueIdentifier } from "@dnd-kit/core";
import { rectSortingStrategy, SortableContext, sortableKeyboardCoordinates, useSortable, verticalListSortingStrategy } from "@dnd-kit/sortable";
import { CSS } from "@dnd-kit/utilities";
import type { ReactNode } from "react";
import { useT } from "../i18n";

export function moveItem<T>(list: readonly T[], from: number, to: number): T[] {
  const next = [...list];
  next.splice(to, 0, ...next.splice(from, 1));
  return next;
}

interface SortableAreaProps { ids: readonly UniqueIdentifier[]; layout: "list" | "grid"; onMove: (from: number, to: number) => void; children: ReactNode }

/** Pointer events, not HTML5 drag and drop: the native file drop of the window takes those over. */
export function SortableArea({ ids, layout, onMove, children }: SortableAreaProps) {
  const t = useT();
  const sensors = useSensors(
    useSensor(PointerSensor, { activationConstraint: { distance: 6 } }),
    useSensor(KeyboardSensor, { coordinateGetter: sortableKeyboardCoordinates }),
  );
  const place = (id: UniqueIdentifier | undefined) => (id === undefined ? 0 : ids.indexOf(id) + 1);
  function onDragEnd({ active, over }: DragEndEvent) {
    if (over && over.id !== active.id) onMove(ids.indexOf(active.id), ids.indexOf(over.id));
  }
  return (
    <DndContext
      sensors={sensors}
      collisionDetection={closestCenter}
      onDragEnd={onDragEnd}
      accessibility={{
        screenReaderInstructions: { draggable: t.sort.instructions },
        announcements: {
          onDragStart: ({ active }) => t.sort.lifted(place(active.id), ids.length),
          onDragOver: ({ over }) => (over ? t.sort.moved(place(over.id), ids.length) : undefined),
          onDragEnd: ({ active, over }) => t.sort.dropped(place(over?.id ?? active.id), ids.length),
          onDragCancel: () => t.sort.cancelled,
        },
      }}
    >
      <SortableContext items={[...ids]} strategy={layout === "grid" ? rectSortingStrategy : verticalListSortingStrategy}>
        {children}
      </SortableContext>
    </DndContext>
  );
}

export function useSortableItem(id: UniqueIdentifier) {
  const { attributes, listeners, setNodeRef, setActivatorNodeRef, transform, transition, isDragging } = useSortable({ id });
  return {
    itemRef: setNodeRef,
    itemStyle: { transform: CSS.Translate.toString(transform), transition, zIndex: isDragging ? 2 : undefined },
    /** Spread on the element that is grabbed. */
    handle: { ref: setActivatorNodeRef, ...attributes, ...listeners },
    isDragging,
  };
}
