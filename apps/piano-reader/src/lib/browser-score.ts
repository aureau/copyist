import type { ScoreDocument } from "../types";

type BrowserScore = { bytes: ArrayBuffer; document: ScoreDocument };
type WorkerReply = BrowserScore | { error: string };

export async function importBrowserScore(file: File, signal: AbortSignal): Promise<BrowserScore> {
  if (file.size > 128 * 1024 * 1024) throw new Error("Choose a PDF smaller than 128 MiB.");
  signal.throwIfAborted();
  const bytes = await file.arrayBuffer();
  signal.throwIfAborted();

  const parser = "parser-" + import.meta.env.VITE_SCORE_PARSER_REVISION;
  const workerUrl = new URL("./web/" + parser + "/score-worker.mjs", window.location.href);
  const worker = new Worker(workerUrl, { type: "module" });
  let abort: (() => void) | undefined;
  try {
    return await new Promise<BrowserScore>((resolve, reject) => {
      worker.onmessage = ({ data }: MessageEvent<WorkerReply>) => {
        if ("error" in data) reject(new Error(data.error));
        else resolve(data);
      };
      worker.onerror = (event) => {
        event.preventDefault();
        reject(new Error(event.message || "The browser could not start the score reader."));
      };
      worker.onmessageerror = () => reject(new Error("The browser could not load the parsed score."));
      abort = () => reject(signal.reason);
      signal.addEventListener("abort", abort, { once: true });
      worker.postMessage({ bytes, name: file.name }, [bytes]);
    });
  } finally {
    if (abort) signal.removeEventListener("abort", abort);
    worker.terminate();
  }
}
