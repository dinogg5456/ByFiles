// Files dropped anywhere in the window, or asked for with Ctrl+O, go to the screen in front.
import { useEffect, useEffectEvent } from "react";
import { createStore } from "../lib/store";
import { addPaths } from "./convert";
import { screenStore } from "./ui";

export interface Intake { add: (paths: string[]) => void; pick: () => void }
let current: Intake | null = null;

/** Number of files being dragged over the window, 0 when none. */
export const draggingStore = createStore(0);

export function useIntake(intake: Intake) {
  const add = useEffectEvent(intake.add);
  const pick = useEffectEvent(intake.pick);
  useEffect(() => {
    const mine: Intake = { add: (paths) => add(paths), pick: () => pick() };
    current = mine;
    return () => {
      if (current === mine) current = null;
    };
  }, []);
}

export function receiveFiles(paths: string[]) {
  if (current) current.add(paths);
  else sendToConvert(paths);
}

export function sendToConvert(paths: string[]) {
  if (paths.length === 0) return;
  screenStore.set("convert");
  void addPaths(paths);
}

export function pickForScreen() {
  current?.pick();
}
