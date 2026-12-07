import init, { read_score } from "./score_parser.js";

self.onmessage = async ({ data: { bytes, name } }) => {
  try {
    await init();
    const document = JSON.parse(read_score(new Uint8Array(bytes), name));
    self.postMessage({ bytes, document }, [bytes]);
  } catch (error) {
    self.postMessage({ error: error instanceof Error ? error.message : String(error) });
  }
};
