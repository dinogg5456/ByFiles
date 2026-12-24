/** Asks about many files a few at a time and drops the answers nobody needs any more. */
export type Outcome<T> = { ok: true; value: T } | { ok: false; error: unknown };

export interface Scan<I> {
  /** What is wanted now. Files already answered for the same input are not asked again. */
  sync: (paths: readonly string[], input: I) => void;
  /** Asks again, even if it was answered. */
  refresh: (path: string) => void;
}

export function createScan<I, T>(limit: number, work: (path: string, input: I) => Promise<T>, onAnswer: (path: string, input: I, outcome: Outcome<T>) => void): Scan<I> {
  let wanted: readonly string[] = [];
  let current: { input: I } | null = null;
  const answered = new Map<string, I>();
  /** One request per file; a refresh meanwhile makes its answer useless. */
  const running = new Map<string, { useless: boolean }>();

  async function ask(path: string, input: I) {
    const request = { useless: false };
    running.set(path, request);
    let outcome: Outcome<T>;
    try {
      outcome = { ok: true, value: await work(path, input) };
    } catch (error) {
      outcome = { ok: false, error };
    }
    running.delete(path);
    if (!request.useless && Object.is(current?.input, input) && wanted.includes(path)) {
      answered.set(path, input);
      onAnswer(path, input, outcome);
    }
    pump();
  }

  function pump() {
    if (!current) return;
    for (const path of wanted) {
      if (running.size >= limit) return;
      const isAnswered = answered.has(path) && Object.is(answered.get(path), current.input);
      if (!isAnswered && !running.has(path)) void ask(path, current.input);
    }
  }

  return {
    sync(paths, input) {
      wanted = paths;
      current = { input };
      for (const path of answered.keys()) if (!paths.includes(path)) answered.delete(path);
      pump();
    },
    refresh(path) {
      answered.delete(path);
      const request = running.get(path);
      if (request) request.useless = true;
      pump();
    },
  };
}
