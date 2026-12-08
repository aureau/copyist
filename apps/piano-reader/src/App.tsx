import { useCallback, useEffect, useMemo, useRef, useState, useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { PDFDocumentLoadingTask, PDFDocumentProxy } from "pdfjs-dist";
import workerUrl from "pdfjs-dist/build/pdf.worker.min.mjs?url";
import type { Id, ImportIssue, ScoreDocument, ScoreNote, SourceMark } from "./types";
import { adjacent, heldAt, initialPosition, midiName, practiceModel, selectMark, type Position, type PracticeModel } from "./lib/practice";
import { text } from "./lib/time";
import { buildPlayback, playbackStep, quarterNumber } from "./lib/playback-plan";
import { importBrowserScore } from "./lib/browser-score";
import { Player } from "./lib/player";
import { TransportControls } from "./components/TransportControls";
import { Piano } from "./components/Piano";
import { ScoreViewer, type ScrollTarget } from "./components/ScoreViewer";

const assetRoot = new URL("./pdfjs/", window.location.href).href;
const webBuild = import.meta.env.MODE === "web";
const MIN_ZOOM = 0.6;
const MAX_ZOOM = 2.5;
const issueLabels: Record<ImportIssue["code"], string> = {
  "unread-bar": "Unread passage",
  "ambiguous-source-link": "Ambiguous notehead",
  "unmatched-source-link": "Unmatched notehead",
  "unsupported-layout": "Page layout",
  "unsupported-local-meter": "Local meter",
  "invalid-pitch": "Invalid pitch",
  "out-of-piano-range": "Outside piano range",
  "grace-timing-deferred": "Grace notes",
  "reader-notice": "Reader notice",
};

type Opened = { handle: string; document: ScoreDocument; cacheHit: boolean };
type Loaded = Omit<Opened, "handle"> & {
  key: number;
  handle?: string;
  pdf: PDFDocumentProxy;
  task: PDFDocumentLoadingTask;
  model: PracticeModel;
};
type Inspection = { markId: Id; notes: ScoreNote[] };

function close(handle: string) {
  void invoke("close_score", { handle }).catch(console.warn);
}

function failureMessage(error: unknown) {
  if (typeof error === "string") return error;
  if (error && typeof error === "object" && "message" in error) return String(error.message);
  return "The PDF could not be opened.";
}

export default function App() {
  const request = useRef(Date.now());
  const fileInput = useRef<HTMLInputElement>(null);
  const browserImport = useRef<AbortController | undefined>(undefined);
  const latest = useRef<Loaded | null>(null);
  const [loaded, setLoaded] = useState<Loaded | null>(null);
  const [opening, setOpening] = useState(false);
  const [error, setError] = useState("");
  const [partId, setPartId] = useState<Id>("");
  const [manualCursor, setCursor] = useState<Position>();
  const [released, setReleased] = useState(false);
  const [player] = useState(() => new Player(webBuild));
  const playback = useSyncExternalStore(player.subscribe, player.read);
  const cursor = playback.frame?.position ?? manualCursor;
  const [inspection, setInspection] = useState<Inspection>();
  const [notice, setNotice] = useState("");
  const [zoom, setZoom] = useState(1);
  const [crutches, setCrutches] = useState(webBuild);
  const [showKeyboard, setShowKeyboard] = useState(() => !webBuild || !window.matchMedia("(max-width: 650px)").matches);
  const [page, setPage] = useState(0);
  const [target, setTarget] = useState<ScrollTarget | null>(null);
  const [layouts, setLayouts] = useState(new Map<number, boolean>());
  const [issuesOpen, setIssuesOpen] = useState(false);
  const model = loaded?.model;
  const part = model?.parts.get(partId);
  const measure = cursor && model?.measures.get(cursor.measureId);
  const contextual = !!loaded?.document.contextAvailable;
  const stopped = released && playback.mode === "stopped";
  const keys = useMemo(() => contextual && cursor && !stopped ? heldAt(part, cursor.at) : [],
    [contextual, cursor, part, stopped]);
  const playbackFocus = playback.mode === "ended" ? undefined : playback.frame;
  const activeNoteIds = useMemo(() => new Set(keys.flatMap((key) => key.notes.map((n) => n.id))), [keys]);
  const selected = inspection?.notes ?? [];
  const previous = playback.frame ? playbackStep(part, playback.q, -1)
    : contextual && cursor ? adjacent(part, cursor.at, -1) : undefined;
  const next = playback.frame ? playbackStep(part, playback.q, 1)
    : contextual && cursor ? adjacent(part, cursor.at, 1) : undefined;
  const issues = useMemo(() => {
    const all = new Map(loaded?.document.issues.map((issue) => [issue.id, issue]));
    for (const [index, supported] of layouts) {
      if (supported) continue;
      const id = "layout-" + index;
      all.set(id, {
        id, code: "unsupported-layout", pageIndex: index,
        message: "This page’s rotation, crop, or scale does not match the supported overlay layout.",
      });
    }
    return all;
  }, [loaded, layouts]);
  const measureUnread = measure?.issueIds.some((id) => {
    const issue = issues.get(id);
    return issue?.code === "unread-bar" && (!issue.staffId || part?.part.staffIds.includes(issue.staffId));
  });

  useEffect(() => () => {
    request.current++;
    browserImport.current?.abort();
    if (latest.current) {
      if (latest.current.handle) close(latest.current.handle);
      void latest.current.task.destroy().catch(console.warn);
    }
  }, []);

  useEffect(() => {
    const visibility = () => { if (document.hidden) player.pause(); };
    document.addEventListener("visibilitychange", visibility);
    return () => {
      document.removeEventListener("visibilitychange", visibility);
      player.dispose();
    };
  }, [player]);

  useEffect(() => {
    if (!playbackFocus || !model) return;
    const mark = playbackFocus.noteIds.map((id) => model.markByNote.get(id)).find(Boolean);
    const region = model.regionByMeasure.get(playbackFocus.position.measureId)?.[0];
    if (mark) setTarget({ page: mark.pageIndex, yPt: mark.atPt[1] });
    else if (region) setTarget({ page: region.pageIndex, yPt: region.boundsPt[1] });
  }, [model, playbackFocus]);

  function choosePdf() {
    if (webBuild) fileInput.current?.click();
    else void open();
  }

  async function open(source?: File | "sample") {
    player.pause();
    const job = ++request.current;
    setOpening(true);
    setError("");
    let handle: string | undefined;
    let task: PDFDocumentLoadingTask | undefined;
    let controller: AbortController | undefined;
    try {
      let score: ScoreDocument;
      let cacheHit = false;
      let bytes: ArrayBuffer;
      if (webBuild) {
        if (!source) return;
        browserImport.current?.abort();
        controller = new AbortController();
        browserImport.current = controller;
        let file: File;
        if (source === "sample") {
          const response = await fetch(new URL("./web/sample.pdf", window.location.href), { signal: controller.signal });
          if (!response.ok) throw new Error("The sample score could not be loaded.");
          file = new File([await response.blob()], "sample.pdf", { type: "application/pdf" });
        } else {
          file = source;
        }
        const result = await importBrowserScore(file, controller.signal);
        score = result.document;
        bytes = result.bytes;
      } else {
        const result = await invoke<Opened | null>("open_score", { request: job });
        if (!result) return;
        handle = result.handle;
        if (job !== request.current) return;
        bytes = await invoke<ArrayBuffer>("read_score_pdf", { handle });
        score = result.document;
        cacheHit = result.cacheHit;
      }
      if (job !== request.current) return;
      const { getDocument, GlobalWorkerOptions } = await import("pdfjs-dist");
      if (job !== request.current) return;
      GlobalWorkerOptions.workerSrc = workerUrl;
      task = getDocument({
        data: new Uint8Array(bytes),
        cMapUrl: assetRoot + "cmaps/",
        cMapPacked: true,
        standardFontDataUrl: assetRoot + "standard_fonts/",
        wasmUrl: assetRoot + "wasm/",
        iccUrl: assetRoot + "iccs/",
      });
      const pdf = await task.promise;
      if (job !== request.current) return;
      const model = practiceModel(score);
      const before = latest.current;
      const current = { key: job, handle, document: score, cacheHit, pdf, task, model };
      latest.current = current;
      handle = undefined;
      task = undefined;
      setLoaded(current);
      setPartId(model.defaultPart);
      const chosen = model.parts.get(model.defaultPart);
      player.load(score.contextAvailable && chosen ? buildPlayback(model, chosen) : undefined);
      setCursor(initialPosition(model, model.defaultPart));
      setReleased(false);
      setInspection(undefined);
      setNotice("");
      setTarget(null);
      setPage(0);
      setLayouts(new Map());
      setIssuesOpen(!score.notes.length && !!score.issues.length);
      if (before) {
        if (before.handle) close(before.handle);
        void before.task.destroy().catch(console.warn);
      }
    } catch (e) {
      if (job === request.current) setError(failureMessage(e));
    } finally {
      if (browserImport.current === controller) browserImport.current = undefined;
      if (handle) close(handle);
      if (task) void task.destroy().catch(console.warn);
      if (job === request.current) setOpening(false);
    }
  }

  const jumpTo = useCallback((position: Position | undefined) => {
    if (!position || !model) return;
    player.cue(quarterNumber(position.at));
    setReleased(false);
    setCursor(position);
    setInspection(undefined);
    setNotice("");
    const key = heldAt(model.parts.get(partId), position.at);
    const noteHere = key.flatMap((k) => k.notes).find((n) => n.measureId === position.measureId
      && n.onsetQ.n === String(position.offset.n) && n.onsetQ.d === String(position.offset.d)
      && model.markByNote.has(n.id));
    const mark = noteHere ? model.markByNote.get(noteHere.id) : undefined;
    const region = model.regionByMeasure.get(position.measureId)?.[0];
    if (mark) setTarget({ page: mark.pageIndex, yPt: mark.atPt[1] });
    else if (region) setTarget({ page: region.pageIndex, yPt: region.boundsPt[1] });
  }, [model, partId, player]);

  const togglePlayback = useCallback(() => {
    const playback = player.read();
    if (!playback.end) return;
    if (playback.mode === "playing") {
      player.pause();
    } else if (!playback.soundLoading) {
      setReleased(false);
      setInspection(undefined);
      setNotice("");
      player.play();
    }
  }, [player]);

  function stopPlayback() {
    player.stop();
    setReleased(true);
    setInspection(undefined);
    setNotice("");
    if (!model) return;
    const position = initialPosition(model, partId);
    setCursor(position);
    const beginning = position && model.regionByMeasure.get(position.measureId)?.[0];
    if (beginning) setTarget({ page: beginning.pageIndex, yPt: beginning.boundsPt[1] });
  }

  function seekPlayback(q: number) {
    setReleased(false);
    setInspection(undefined);
    setNotice("");
    player.seek(q);
  }

  useEffect(() => {
    function keyboard(event: KeyboardEvent) {
      if (event.defaultPrevented || event.altKey || event.metaKey || event.ctrlKey || event.shiftKey) return;
      if (event.key === "Escape") {
        setInspection(undefined);
        setNotice("");
        return;
      }
      const target = event.target as HTMLElement | null;
      if (target?.closest("input,select,textarea,[contenteditable=true]")) return;
      if (event.code === "Space" && !event.repeat && !target?.closest("button,a") && player.read().end) {
        event.preventDefault();
        togglePlayback();
        return;
      }
      if (event.key === "ArrowLeft" || event.key === "ArrowRight") {
        const direction = event.key === "ArrowLeft" ? -1 : 1;
        const position = player.read().frame ? playbackStep(part, player.position(), direction)
          : direction === -1 ? previous : next;
        if (position) {
          event.preventDefault();
          jumpTo(position);
        }
      }
    }
    window.addEventListener("keydown", keyboard);
    return () => window.removeEventListener("keydown", keyboard);
  }, [jumpTo, next, part, player, previous, togglePlayback]);

  const onLayout = useCallback((index: number, supported: boolean) => {
    setLayouts((old) => old.get(index) === supported ? old : new Map(old).set(index, supported));
  }, []);

  const onSelect = useCallback((mark: SourceMark) => {
    if (!model) return;
    if (mark.binding !== "exact") {
      player.pause();
      setInspection({ markId: mark.id, notes: [] });
      setNotice(mark.binding === "ambiguous"
        ? "This notehead has conflicting source associations."
        : "This notehead has no surviving association in the reading.");
      return;
    }
    const note = selectMark(model, mark, partId);
    if (!note.length) return;
    const first = note[0];
    player.cue(quarterNumber(first.at));
    setReleased(false);
    setInspection({ markId: mark.id, notes: note.map((n) => n.note) });
    setNotice("");
    setCursor({ at: first.at, offset: first.offset, measureId: first.note.measureId });
  }, [model, partId, player]);

  function changePart(id: Id) {
    setPartId(id);
    setInspection(undefined);
    setNotice("");
    if (!model) return;
    const nextPart = model.parts.get(id);
    const position = cursor ?? initialPosition(model, id);
    const q = playback.frame ? player.position() : position ? quarterNumber(position.at) : 0;
    player.load(contextual && nextPart ? buildPlayback(model, nextPart) : undefined, q);
    if (playback.frame && playback.mode !== "ended") {
      player.seek(q);
      setReleased(false);
    }
    setCursor(position);
  }

  function changePage(index: number) {
    setPage(index);
    setTarget({ page: index });
  }

  function changeZoom(change: number) {
    setZoom((old) => Math.max(MIN_ZOOM, Math.min(MAX_ZOOM, Math.round((old + change) * 100) / 100)));
  }

  const outside = [...new Set([
    ...keys.map((key) => key.midi),
    ...selected.flatMap((n) => n.soundingMidi === null ? [] : [n.soundingMidi]),
  ])].filter((midi) => midi < 21 || midi > 108);
  const inspectedLabel = selected.map((n) => n.writtenPitch).filter((n, i, list) => list.indexOf(n) === i).join(" / ");
  const heardLabel = [...new Set(selected.flatMap((n) => {
    if (n.soundingMidi === null) return [];
    const name = midiName(n.soundingMidi);
    return [(name === n.writtenPitch ? "" : name + " · ") + "MIDI " + n.soundingMidi];
  }))].join(" / ");
  const heldLabel = keys.length ? "Held " + keys.map((key) => midiName(key.midi)).join(" · ") : "";
  const flags = [
    selected.some((n) => n.grace) && "Grace note",
    selected.some((n) => n.silent) && "Silent cue",
    selected.some((n) => n.unpitched) && "Unpitched",
    selected.some((n) => n.tiedInto) && "Tie continuation",
  ].filter(Boolean);
  const status = opening ? "Opening PDF…" : loaded?.cacheHit ? "Cached reading"
    : loaded?.document.parts.length ? "Reading ready" : loaded ? "PDF preview" : "";

  return (
    <main className={webBuild ? "app web-app" : "app"}>
      {webBuild && <input ref={fileInput} type="file" accept="application/pdf,.pdf" hidden
        aria-label="Choose a PDF" onChange={(event) => {
          const file = event.currentTarget.files?.[0];
          event.currentTarget.value = "";
          if (file) void open(file);
        }} />}
      <header className="topbar">
        <div className="wordmark">
          <span className="brand-keys" aria-hidden="true"><i /><i /><i /></span>
          <span>Copyist <strong>Piano Reader</strong></span>
        </div>
        <button type="button" className="open" onClick={choosePdf}>
          <span className="open-icon" aria-hidden="true" /> Open PDF
        </button>
        {loaded && <span className="file-name" title={loaded.document.sourceFileName}>{loaded.document.sourceFileName}</span>}
        <div className="top-spacer" />
        {status && <span className={"status" + (opening ? " loading" : "")} role="status"><i />{status}</span>}
        {!!issues.size && <button type="button" className="issue-toggle" aria-expanded={issuesOpen}
          onClick={() => setIssuesOpen(!issuesOpen)}>Issues <b>{issues.size}</b></button>}
      </header>
      {loaded && <div className="viewer-tools">
        <div className="tool-items" aria-label="Pages">
          <button type="button" aria-label="Previous page" onClick={() => changePage(page - 1)} disabled={page === 0}>‹</button>
          <span className="page-label">Page {page + 1} <span>/ {loaded.pdf.numPages}</span></span>
          <button type="button" aria-label="Next page" onClick={() => changePage(page + 1)}
            disabled={page >= loaded.pdf.numPages - 1}>›</button>
        </div>
        <div className="tool-items viewer-options" aria-label="Score view">
          <button type="button" aria-pressed={crutches} title="Show written names inside noteheads"
            onClick={() => setCrutches(!crutches)}>Crutches</button>
          <button type="button" aria-pressed={showKeyboard} title="Show the piano keyboard"
            onClick={() => setShowKeyboard(!showKeyboard)}>Keyboard</button>
        </div>
        <div className="tool-items" aria-label="Zoom">
          <button type="button" aria-label="Zoom out" onClick={() => changeZoom(-0.15)} disabled={zoom <= MIN_ZOOM}>−</button>
          <button type="button" className="zoom-value" title="Reset zoom" onClick={() => setZoom(1)}>{Math.round(zoom * 100)}%</button>
          <button type="button" aria-label="Zoom in" onClick={() => changeZoom(0.15)} disabled={zoom >= MAX_ZOOM}>+</button>
        </div>
      </div>}
      <section className="workbench">
        {error && <div className="import-error" role="alert"><div><strong>PDF could not be read</strong><p>{error}</p></div>
          <button type="button" onClick={() => setError("")} aria-label="Dismiss import error">×</button></div>}
        {loaded
          ? <ScoreViewer key={loaded.key} pdf={loaded.pdf} pageInfos={loaded.document.pages}
              model={loaded.model} issues={issues} zoom={zoom} crutches={crutches} target={target} partId={partId}
              selectedMarkId={inspection?.markId} activeNoteIds={activeNoteIds}
              playbackFrame={playbackFocus}
              onSelect={onSelect} onPage={setPage} onLayout={onLayout} />
          : <div className="empty">
              <div className="empty-score" aria-hidden="true"><i /><i /><i /><i /><i /><b>♪</b></div>
              <h1>Open a piano score</h1>
              <p>{webBuild ? "Choose an engraved sheet music PDF to see names inside the noteheads. Your PDF stays on this device."
                : "Choose an engraved sheet music PDF. Click a note on the page to see where it sits on the piano."}</p>
              <div className="empty-actions">
                <button className="open" type="button" onClick={choosePdf}>Open PDF</button>
                {webBuild && <button className="sample" type="button" onClick={() => void open("sample")}>Try sample</button>}
              </div>
            </div>}
        {issuesOpen && issues.size > 0 && <aside className="issue-panel" aria-label="Extraction issues">
          <header><h2>Extraction issues</h2><button type="button" onClick={() => setIssuesOpen(false)} aria-label="Close issues">×</button></header>
          <ul>{[...issues.values()].map((issue) => <li key={issue.id}>
            <strong>{issueLabels[issue.code]}</strong>
            {issue.pageIndex !== undefined && <button onClick={() => changePage(issue.pageIndex!)} type="button">Page {issue.pageIndex + 1}</button>}
            <p>{issue.message}</p>
          </li>)}</ul>
        </aside>}
      </section>
      <section className="practice" aria-label="Piano practice" hidden={webBuild && !loaded}>
        <div className="practice-bar">
          <div className="practice-position" aria-live={playback.mode === "playing" ? "off" : "polite"}>
            <div className="position-title">
              <strong>{measure ? "Measure " + measure.label : "Piano"}</strong>
              {cursor && contextual && <span data-testid="position">+{text(cursor.offset)} quarters</span>}
              {measureUnread && <span className="caution">Unread passage</span>}
            </div>
            <div className="note-detail" data-testid="note-detail">
              {notice ? <span className="caution">{notice}</span>
                : selected.length ? <><strong>{inspectedLabel}</strong><span>{heardLabel}</span>
                    {flags.length > 0 && <span>{flags.join(" · ")}</span>}
                    {keys.length > 1 && <span>{heldLabel}</span>}</>
                : loaded && !contextual ? "Written positions unavailable"
                : heldLabel ? heldLabel
                : loaded ? "No held keys" : "88 keys · A0 to C8"}
            </div>
          </div>
          {loaded && loaded.document.parts.length > 0 && (
            loaded.document.parts.length === 1
              ? <span className="part-name">{loaded.document.parts[0].name}</span>
              : <div className="part-select">
                  <label htmlFor="score-part">Part</label>
                  <select id="score-part" value={partId} onChange={(e) => changePart(e.target.value)}>
                    {loaded.document.parts.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
                  </select>
                </div>
          )}
          <div className="navigation">
            <button type="button" onClick={() => jumpTo(player.read().frame ? playbackStep(part, player.position(), -1) : previous)} disabled={!previous}><span aria-hidden="true">←</span> Previous</button>
            <button type="button" onClick={() => jumpTo(player.read().frame ? playbackStep(part, player.position(), 1) : next)} disabled={!next}>Next <span aria-hidden="true">→</span></button>
          </div>
        </div>
        {loaded && <TransportControls snapshot={playback} measure={measure?.label}
          onPlay={togglePlayback} onStop={stopPlayback} onSeek={seekPlayback}
          onTempo={(bpm) => player.tempo(bpm)} onSound={(sound) => player.setSound(sound)} />}
        {showKeyboard && <Piano keys={keys} selected={selected} part={part?.part} />}
        <div className="piano-caption">
          <div>
            {showKeyboard && (part?.part.staffIds.length === 2
              ? <><span><i className="upper-swatch" /> Upper staff</span><span><i className="lower-swatch" /> Lower staff</span></>
              : <span><i className="upper-swatch" /> Held key</span>)}
            {showKeyboard && <span><i className="selected-swatch" /> Selected note</span>}
          </div>
          {outside.length > 0
            ? <strong className="caution">Outside piano range · {outside.map((m) => midiName(m) + " (MIDI " + m + ")").join(", ")}</strong>
            : <span>Written order</span>}
        </div>
      </section>
    </main>
  );
}
