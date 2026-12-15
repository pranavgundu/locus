import type { Item, Settings, View } from "./types";

type SavedNotebook = { title: string; items: Item[]; settings: Settings; view: View | null };

export function validSavedNotebook(value: unknown): boolean {
  if (!value || typeof value !== "object") return false;
  const saved = value as Partial<SavedNotebook>;
  if (typeof saved.title !== "string" || !Array.isArray(saved.items) || !saved.items.length || !saved.settings) return false;
  const validItem = (candidate: unknown): candidate is Item => {
    if (!candidate || typeof candidate !== "object") return false;
    const item = candidate as Item;
    if (typeof item.id !== "string" || !(item.kind === "expression" || item.kind === "note") ||
      typeof item.latex !== "string" || typeof item.color !== "string" || typeof item.hidden !== "boolean" ||
      !["solid", "dashed", "dotted"].includes(item.lineStyle) || !Number.isFinite(item.lineWidth) || item.lineWidth <= 0 ||
      !Number.isFinite(item.fillOpacity) || item.fillOpacity < 0 || item.fillOpacity > 1 ||
      !["filled", "open", "cross"].includes(item.pointStyle) || !Number.isFinite(item.pointSize) || item.pointSize <= 0 ||
      (item.sliderDisabled !== undefined && typeof item.sliderDisabled !== "boolean") ||
      (item.sliderPair !== undefined && typeof item.sliderPair !== "string") ||
      (item.pointLabel !== undefined && typeof item.pointLabel !== "string") ||
      (item.pointLabelsVisible !== undefined && typeof item.pointLabelsVisible !== "boolean") ||
      (item.sliderDisabled && (item.sliderPair !== undefined || item.slider?.playing === true))) return false;
    if (item.slider === undefined) return true;
    const slider = item.slider;
    return !!slider && Number.isFinite(slider.min) && Number.isFinite(slider.max) && slider.min < slider.max &&
      Number.isFinite(slider.step) && slider.step >= 0 && typeof slider.playing === "boolean" &&
      (slider.mode === "loop" || slider.mode === "bounce") && Number.isFinite(slider.speed) && slider.speed > 0 && slider.speed <= 10 &&
      (slider.direction === 1 || slider.direction === -1);
  };
  if (!saved.items.every(validItem)) return false;
  if (typeof saved.settings !== "object" || !saved.settings ||
    !["grid", "minorGrid", "axisNumbers", "xAxis", "yAxis", "arrows", "complexMode", "projector", "trace", "piAxis"].every(k => typeof (saved.settings as unknown as Record<string, unknown>)[k] === "boolean") ||
    typeof (saved.settings as Settings).xLabel !== "string" || typeof (saved.settings as Settings).yLabel !== "string" ||
    !["radians", "degrees"].includes((saved.settings as Settings).angleMode)) return false;
  const settings = saved.settings as Settings;
  if ((settings.xScale !== undefined && !["linear", "log", "symlog", "power"].includes(settings.xScale)) ||
    (settings.yScale !== undefined && !["linear", "log", "symlog", "power"].includes(settings.yScale)) ||
    [settings.symlogConstant, settings.powerExponent, settings.xTickStep, settings.yTickStep, settings.pointPrecision, settings.cameraAzimuth, settings.cameraElevation]
      .some((n) => n !== undefined && !Number.isFinite(n)) ||
    (settings.symlogConstant !== undefined && settings.symlogConstant <= 0) ||
    (settings.powerExponent !== undefined && settings.powerExponent <= 0) ||
    (settings.xTickStep !== undefined && settings.xTickStep < 0) || (settings.yTickStep !== undefined && settings.yTickStep < 0) ||
    (settings.pointPrecision !== undefined && (!Number.isInteger(settings.pointPrecision) || settings.pointPrecision < 0 || settings.pointPrecision > 12))) return false;
  const items = saved.items as Item[];
  const ids = new Set(items.map(item => item.id));
  if (ids.size !== items.length || items.some(item => {
    if (!item.sliderPair) return false;
    const peer = items.find(candidate => candidate.id === item.sliderPair);
    return !ids.has(item.sliderPair) || item.sliderPair === item.id || peer?.sliderPair !== item.id || !item.slider || !peer.slider;
  })) return false;
  if (saved.view !== null && saved.view !== undefined && (!Number.isFinite(saved.view.cx) || !Number.isFinite(saved.view.cy) || !Number.isFinite(saved.view.scale) || saved.view.scale <= 0)) return false;
  return true;
}

export function syncPairedPlayback(items: Item[], id: string, playing: boolean): Item[] {
  const source = items.find(item => item.id === id);
  if (!source?.sliderPair) return items;
  return items.map(item => (item.id === id || item.id === source.sliderPair) && item.slider && !item.sliderDisabled
    ? { ...item, slider: { ...item.slider, playing } }
    : item);
}

export function unlinkSliderPair(items: Item[], id: string): Item[] {
  const source = items.find(item => item.id === id);
  if (!source?.sliderPair) return items;
  return items.map(item => item.id === id
    ? { ...item, sliderPair: undefined }
    : item.id === source.sliderPair
      ? { ...item, sliderPair: undefined, slider: item.slider ? { ...item.slider, playing: false } : undefined }
      : item);
}

export function advanceSlider(value: number, slider: NonNullable<Item["slider"]>, dt: number): { value: number; direction: 1 | -1; displayed: number } {
  const span = slider.max - slider.min;
  let next = value + slider.direction * span * Math.min(0.05, Math.max(0, dt)) * 0.25 * slider.speed;
  let direction = slider.direction;
  if (next > slider.max) {
    if (slider.mode === "bounce") { next = slider.max; direction = -1; }
    else next = slider.min;
  } else if (next < slider.min) {
    if (slider.mode === "bounce") { next = slider.min; direction = 1; }
    else next = slider.max;
  }
  const displayed = slider.step ? Math.min(slider.max, Math.max(slider.min, Math.round(next / slider.step) * slider.step)) : next;
  return { value: next, direction, displayed };
}
