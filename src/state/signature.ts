import { inkBounds, removePaper, type Bounds } from "../lib/signature";
import { createStore } from "../lib/store";

export interface Signature {
  /** PNG data URL, cropped to the ink. */
  image: string;
  /** width / height */
  ratio: number;
  /** The loaded picture as it came, to try again with or without its background. Null when drawn here. */
  source: string | null;
  cleaned: boolean;
}

/** Only in memory, on purpose: a signature must not outlive the session. */
export const signatureStore = createStore<Signature | null>(null);

const MAX_WIDTH = 1600;

function board(width: number, height: number) {
  const canvas = document.createElement("canvas");
  canvas.width = Math.max(1, Math.round(width));
  canvas.height = Math.max(1, Math.round(height));
  return { canvas, g: canvas.getContext("2d", { willReadFrequently: true })! };
}

export function signatureFromStrokes(paths: string[], { x, y, width, height }: Bounds, ink: string, pen: number): Signature {
  const scale = Math.min(4, MAX_WIDTH / width);
  const { canvas, g } = board(width * scale, height * scale);
  g.scale(scale, scale);
  g.translate(-x, -y);
  g.strokeStyle = ink;
  g.lineWidth = pen;
  g.lineCap = g.lineJoin = "round";
  for (const path of paths) g.stroke(new Path2D(path));
  return { image: canvas.toDataURL("image/png"), ratio: width / height, source: null, cleaned: false };
}

/** Null when nothing is left to show. */
export async function signatureFromPicture(source: string, clean: boolean): Promise<Signature | null> {
  const picture = new Image();
  picture.src = source;
  await picture.decode();
  const { canvas, g } = board(picture.naturalWidth, picture.naturalHeight);
  g.drawImage(picture, 0, 0);
  const pixels = g.getImageData(0, 0, canvas.width, canvas.height);
  if (clean) removePaper(pixels.data);
  const ink = inkBounds(pixels.data, canvas.width, canvas.height);
  if (!ink) return null;
  const cut = board(ink.width, ink.height);
  cut.g.putImageData(pixels, -ink.x, -ink.y);
  return { image: cut.canvas.toDataURL("image/png"), ratio: ink.width / ink.height, source, cleaned: clean };
}
