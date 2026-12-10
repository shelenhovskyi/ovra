// Draws a PDF's pages into canvases with PDF.js, loaded only when a PDF is
// first shown. Its legacy build, as the modern one needs JavaScript the
// macOS web view may not have yet. The worker is a file of the app itself,
// so the page's Content-Security-Policy ('self' scripts) needs nothing more.

/** A drawing under way: `done` settles once every page is drawn (or fails); `stop` ends it early. */
export interface Drawing {
  done: Promise<void>;
  stop: () => void;
}

/** Pages past this many are left to the file's own app. */
const MOST_PAGES = 20;
/** Sharper than this costs memory and shows nothing more. */
const MOST_RATIO = 2;
/** A page's canvas is at most this many pixels wide, however wide the pane. */
const MOST_PIXELS_WIDE = 1600;
/** A PDF.js that neither draws a first page nor fails in this long counts as failed. */
const GIVE_UP_MS = 15_000;

/** Draws `bytes` page by page at `width` CSS pixels, handing each canvas to `add` in order. */
export function pdfPages(
  bytes: Uint8Array,
  width: number,
  ratio: number,
  add: (canvas: HTMLCanvasElement) => void,
): Drawing {
  let stopped = false;
  let close: (() => void) | null = null;
  const draw = async () => {
    const pdfjs = await import("pdfjs-dist/legacy/build/pdf.mjs");
    const worker = await import("pdfjs-dist/legacy/build/pdf.worker.min.mjs?url");
    if (stopped) return;
    pdfjs.GlobalWorkerOptions.workerSrc = worker.default;
    const task = pdfjs.getDocument({ data: bytes, enableXfa: false });
    close = () => void task.destroy();
    if (stopped) return close();
    const doc = await task.promise;
    const sharp = Math.min(ratio, MOST_RATIO);
    for (let n = 1; n <= Math.min(doc.numPages, MOST_PAGES) && !stopped; n++) {
      const page = await doc.getPage(n);
      const wide = Math.min(width * sharp, MOST_PIXELS_WIDE);
      const viewport = page.getViewport({ scale: wide / page.getViewport({ scale: 1 }).width });
      const canvas = document.createElement("canvas");
      canvas.width = Math.floor(viewport.width);
      canvas.height = Math.floor(viewport.height);
      canvas.setAttribute("aria-label", `Page ${n}`);
      add(canvas);
      await page.render({ canvas, viewport }).promise;
      clearTimeout(timer);
    }
    // The canvases keep their pixels; the document and its worker can go.
    close?.();
  };
  let timer: ReturnType<typeof setTimeout> | undefined;
  const late = new Promise<never>((_, reject) => {
    timer = setTimeout(() => {
      stopped = true;
      close?.();
      reject(new Error("PDF.js did not answer"));
    }, GIVE_UP_MS);
  });
  const done = Promise.race([draw(), late]).finally(() => clearTimeout(timer));
  return {
    done,
    stop: () => {
      stopped = true;
      clearTimeout(timer);
      close?.();
    },
  };
}
