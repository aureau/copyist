import { memo, useEffect, useLayoutEffect, useRef, useState } from "react";
import type { PDFDocumentProxy, PDFPageProxy } from "pdfjs-dist";
import type { Id, ImportIssue, PageInfo, PageRegion, SourceMark } from "../types";
import { nearest, overlaySupported, pagePoint } from "../lib/pdfCoordinates";
import type { PlaybackFrame } from "../lib/playback-plan";
import { selectMark, type PracticeModel } from "../lib/practice";
import { followOffset, type ScrollTarget } from "../lib/score-follow";
import { NoteCrutches } from "./NoteCrutches";

type ViewerProps = {
  pdf: PDFDocumentProxy;
  pageInfos: PageInfo[];
  model: PracticeModel;
  issues: Map<Id, ImportIssue>;
  zoom: number;
  crutches: boolean;
  target: ScrollTarget | null;
  partId: Id;
  selectedMarkId: Id | undefined;
  activeNoteIds: Set<Id>;
  playbackFrame?: PlaybackFrame;
  onSelect(mark: SourceMark): void;
  onPage(page: number): void;
  onLayout(page: number, supported: boolean): void;
};

export const ScoreViewer = memo(function ScoreViewer(props: ViewerProps) {
  const { pdf, pageInfos, target, zoom, onPage } = props;
  const root = useRef<HTMLDivElement>(null);
  const pages = useRef(new Map<number, HTMLDivElement>());
  const frame = useRef(0);
  const [width, setWidth] = useState(820);
  const [nearby, setNearby] = useState(() => new Set([0]));
  const [dimensions, setDimensions] = useState(new Map<number, [number, number]>());
  const displayWidth = width * zoom;

  useEffect(() => {
    const element = root.current!;
    const observer = new ResizeObserver(() => {
      const inset = element.closest(".web-app") && element.clientWidth <= 650 ? 24 : 52;
      setWidth(Math.min(820, Math.max(280, element.clientWidth - inset)));
    });
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  useEffect(() => {
    const observer = new IntersectionObserver((entries) => {
      setNearby((before) => {
        const after = new Set(before);
        for (const entry of entries) {
          const index = Number((entry.target as HTMLElement).dataset.page);
          if (entry.isIntersecting) after.add(index);
          else after.delete(index);
        }
        return after;
      });
    }, { root: root.current, rootMargin: "240px 0px" });
    for (const element of pages.current.values()) observer.observe(element);
    return () => observer.disconnect();
  }, [pdf]);

  useLayoutEffect(() => {
    if (!target) return;
    const scroll = root.current;
    const paper = pages.current.get(target.page);
    if (!scroll || !paper) return;
    const view = scroll.getBoundingClientRect();
    const page = paper.getBoundingClientRect();
    const top = page.top - view.top;
    if (!target.atPt) {
      scroll.scrollTo({ top: scroll.scrollTop + top - 22, left: 0, behavior: "instant" });
    } else {
      const metric = pageInfos[target.page];
      if (!metric) return;
      const scale = page.width / metric.widthPt;
      const x = page.left - view.left + target.atPt[0] * scale;
      const y = top + target.atPt[1] * scale;
      const staff = target.staffPt && [top + target.staffPt[0] * scale, top + target.staffPt[1] * scale] as const;
      const left = followOffset(x, scroll.clientWidth);
      const down = followOffset(y, scroll.clientHeight, staff);
      if (left || down) scroll.scrollBy({ left, top: down, behavior: "instant" });
      if (down) onPage(target.page);
    }
  }, [target, pageInfos, displayWidth, onPage]);

  useEffect(() => () => cancelAnimationFrame(frame.current), []);

  function updatePage() {
    if (frame.current) return;
    frame.current = requestAnimationFrame(() => {
      frame.current = 0;
      const scroll = root.current;
      if (!scroll) return;
      const box = scroll.getBoundingClientRect();
      let best = 0;
      let visible = 0;
      for (const [index, paper] of pages.current) {
        const page = paper.getBoundingClientRect();
        const height = Math.min(page.bottom, box.bottom) - Math.max(page.top, box.top);
        if (height > visible) {
          best = index;
          visible = height;
        }
      }
      onPage(best);
    });
  }

  return (
    <div className="score-scroll" ref={root} onScroll={updatePage} aria-label="Original PDF score">
      <div className="paper-column">
        {Array.from({ length: pdf.numPages }, (_, index) => {
          const info = pageInfos[index];
          const [w, h] = dimensions.get(index) ?? [info?.widthPt ?? 612, info?.heightPt ?? 792];
          return (
            <div
              className="paper"
              data-page={index}
              key={index}
              ref={(element) => {
                if (element) pages.current.set(index, element);
                else pages.current.delete(index);
              }}
              style={{ width: displayWidth, height: displayWidth * h / w }}
            >
              {(nearby.has(index) || target?.page === index) && (
                <RenderedPage
                  {...props}
                  index={index}
                  info={info}
                  displayWidth={displayWidth}
                  setDimensions={setDimensions}
                />
              )}
            </div>
          );
        })}
      </div>
    </div>
  );
});

type RenderProps = ViewerProps & {
  index: number;
  info: PageInfo | undefined;
  displayWidth: number;
  setDimensions: React.Dispatch<React.SetStateAction<Map<number, [number, number]>>>;
};

function RenderedPage(props: RenderProps) {
  const { pdf, index, info, displayWidth, onLayout, setDimensions } = props;
  const [page, setPage] = useState<PDFPageProxy | null>(null);
  const [error, setError] = useState("");

  useEffect(() => {
    let live = true;
    let loaded: PDFPageProxy | null = null;
    void pdf.getPage(index + 1).then((value) => {
      if (!live) return;
      loaded = value;
      setPage(value);
      const viewport = value.getViewport({ scale: 1 });
      setDimensions((old) => {
        const current = old.get(index);
        return current?.[0] === viewport.width && current[1] === viewport.height
          ? old
          : new Map(old).set(index, [viewport.width, viewport.height]);
      });
      onLayout(index, !!info && overlaySupported(info, value));
    }).catch((e: Error) => {
      if (live) setError(e.message);
    });
    return () => {
      live = false;
      loaded?.cleanup();
    };
  }, [pdf, index, info, onLayout, setDimensions]);

  if (error) return <p className="page-message">Page {index + 1} could not open. {error}</p>;
  if (!page) return <p className="page-message">Rendering page {index + 1}…</p>;
  const scale = displayWidth / page.getViewport({ scale: 1 }).width;
  const supported = !!info && overlaySupported(info, page);
  return (
    <>
      <PageCanvas page={page} scale={scale} />
      {supported
        ? <Overlay {...props} scale={scale} />
        : <p className="layout-warning">Note selection is unavailable on this page layout.</p>}
      {supported && props.crutches && <NoteCrutches model={props.model} partId={props.partId} pageIndex={index}
        width={displayWidth} height={info.heightPt * scale} scale={scale} />}
    </>
  );
}

const PageCanvas = memo(function PageCanvas({ page, scale }: { page: PDFPageProxy; scale: number }) {
  const host = useRef<HTMLDivElement>(null);
  const [error, setError] = useState("");
  const [pixelRatio, setPixelRatio] = useState(() => window.devicePixelRatio || 1);
  useEffect(() => {
    const query = window.matchMedia("(resolution: " + pixelRatio + "dppx)");
    const refresh = () => setPixelRatio(window.devicePixelRatio || 1);
    query.addEventListener("change", refresh);
    return () => query.removeEventListener("change", refresh);
  }, [pixelRatio]);

  useEffect(() => {
    const element = host.current!;
    setError("");
    const viewport = page.getViewport({ scale });
    const canvas = document.createElement("canvas");
    canvas.setAttribute("aria-label", "Page " + page.pageNumber);
    // Large pages still use at most 16 million backing pixels.
    const ratio = Math.min(pixelRatio, Math.sqrt(16e6 / (viewport.width * viewport.height)));
    canvas.width = Math.ceil(viewport.width * ratio);
    canvas.height = Math.ceil(viewport.height * ratio);
    canvas.style.width = viewport.width + "px";
    canvas.style.height = viewport.height + "px";
    element.append(canvas);
    let live = true;
    const job = page.render({ canvas, viewport, transform: [ratio, 0, 0, ratio, 0, 0] });
    void job.promise.catch((e: Error) => {
      if (live && e.name !== "RenderingCancelledException") setError(e.message);
    });
    return () => {
      live = false;
      job.cancel();
      canvas.remove();
      canvas.width = 0;
      canvas.height = 0;
      page.cleanup();
    };
  }, [page, scale, pixelRatio]);
  return <div className="canvas-host" ref={host}>{error && <p className="page-message">{error}</p>}</div>;
});

function Overlay(props: RenderProps & { scale: number }) {
  const { index, model, issues, scale, partId, selectedMarkId, activeNoteIds, playbackFrame, onSelect } = props;
  const marks = model.marksByPage.get(index) ?? [];
  const regions = model.regionsByPage.get(index) ?? [];
  const playingIds = new Set(playbackFrame?.noteIds);
  const available = marks.filter((mark) => mark.binding !== "exact" || selectMark(model, mark, partId).length);
  return (
    <div className="note-overlay" onClick={(event) => {
      if (event.detail === 0) return;
      const box = event.currentTarget.getBoundingClientRect();
      const mark = nearest(available, event.clientX - box.left, event.clientY - box.top, scale, 16);
      if (mark) onSelect(mark);
    }}>
      {playbackFrame && regions.filter((r) => !r.issueId && r.measureId === playbackFrame.position.measureId)
        .map((region, i) => <div key={i} className="playback-measure" style={regionBounds(region, scale)} />)}
      {regions.filter((r) => !!r.issueId).map((region, i) => (
        <ReadingRegion key={i} region={region} scale={scale} issue={issues.get(region.issueId!)} />
      ))}
      {marks.map((mark) => {
        const at = pagePoint(mark.atPt, scale);
        const pitches = selectMark(model, mark, partId);
        const outside = mark.binding === "exact" && pitches.length === 0;
        const selected = selectedMarkId === mark.id;
        const held = pitches.some(({ note }) => activeNoteIds.has(note.id));
        const playing = pitches.some(({ note }) => playingIds.has(note.id));
        const name = pitches.map(({ note }) => note.writtenPitch).join(" and ");
        const label = mark.binding === "exact" ? (name || "Note in another part")
          : mark.binding === "ambiguous" ? "Ambiguous notehead" : "Unmatched notehead";
        return (
          <button
            type="button" key={mark.id}
            className={"note-target " + mark.binding + (selected ? " selected" : "")
              + (held ? " held" : "") + (playing ? " playing" : "") + (outside ? " other-part" : "")}
            style={{ left: at.x, top: at.y }}
            disabled={outside} tabIndex={outside ? -1 : 0}
            title={label} aria-label={label}
            aria-pressed={selected} data-playing={playing || undefined} data-mark-id={mark.id} data-pitch={name}
            onClick={(event) => { if (event.detail === 0) onSelect(mark); }}
          />
        );
      })}
    </div>
  );
}

function regionBounds(region: PageRegion, scale: number) {
  const [x, y, endX, endY] = region.boundsPt;
  return { left: x * scale, top: y * scale, width: (endX - x) * scale, height: (endY - y) * scale };
}

function ReadingRegion({ region, scale, issue }: { region: PageRegion; scale: number; issue?: ImportIssue }) {
  return <div
    className={"reading-region " + (issue?.code === "unread-bar" ? "unread" : "question")}
    title={issue?.message}
    style={regionBounds(region, scale)}
  />;
}
