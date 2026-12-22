import { newImage } from "../state/model";
import { useGraph } from "../state/store";
import { imageSource } from "./schema";

/** Add a picture file as a row, after the given one or else at the end. Throws what to tell the person. */
export async function addPicture(file: File, after: string | null = null) {
  const { src, aspect } = await loadImage(file);
  useGraph.getState().insertRow(newImage(src, file.name.replace(/\.[^.]+$/, "") || "Image", aspect), after);
}

/** Longest side kept for a placed picture. Graph images are saved inside the document
 *  (autosave and files), so a phone photo is scaled down to a size that still looks sharp
 *  on a large high-density screen. */
const MAX_IMAGE_SIDE = 2048;

/** Read a picture as a `data:` URL, scaling down very large bitmaps. */
async function loadImage(file: File): Promise<{ src: string; aspect: number }> {
  if (!file.type.startsWith("image/")) throw new Error(`${file.name} is not an image.`);
  const original = await new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = () => reject(new Error(`Could not read ${file.name}.`));
    reader.readAsDataURL(file);
  });
  const img = new Image();
  img.src = original;
  await img.decode().catch(() => { throw new Error(`Could not open ${file.name} as an image.`); });
  const { naturalWidth: w, naturalHeight: h } = img;
  if (!w || !h) throw new Error(`Could not read the dimensions of ${file.name}.`);
  const scale = Math.min(1, MAX_IMAGE_SIDE / Math.max(w, h));
  // Vector images stay as they are; they are small and stay sharp at any size.
  if (imageSource(original) && (scale === 1 || file.type === "image/svg+xml")) return { src: original, aspect: h / w };
  const canvas = document.createElement("canvas");
  canvas.width = Math.max(1, Math.round(w * scale));
  canvas.height = Math.max(1, Math.round(h * scale));
  canvas.getContext("2d")!.drawImage(img, 0, 0, canvas.width, canvas.height);
  // JPEG for photos; PNG keeps transparency for everything else.
  const src = file.type === "image/jpeg" ? canvas.toDataURL("image/jpeg", 0.9) : canvas.toDataURL("image/png");
  return { src, aspect: h / w };
}
