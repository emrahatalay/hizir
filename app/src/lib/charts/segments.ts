// Turns the engine's unfinished parts into drawable spans of the IDM style connection bar.
import type { SegmentView } from "../api/bindings/SegmentView";

export type Span = { from: number; to: number };
export type SegmentLayout = {
  /** Still missing, as fractions of the file. */
  missing: Span[];
  /** Done part of each unfinished segment (its connection's progress). */
  progress: (Span & { active: boolean })[];
  /** Positions of the connections' read heads. */
  heads: number[];
  /** Segment starts: where each connection began. */
  starts: number[];
};

export function layoutSegments(segments: SegmentView[], size: number | null): SegmentLayout {
  const layout: SegmentLayout = { missing: [], progress: [], heads: [], starts: [] };
  if (!size || size <= 0) return layout;
  const at = (offset: number) => Math.min(1, Math.max(0, offset / size));
  for (const segment of segments) {
    layout.missing.push({ from: at(segment.head), to: at(segment.end) });
    if (segment.head > segment.start) {
      layout.progress.push({
        from: at(segment.start),
        to: at(segment.head),
        active: segment.active,
      });
    }
    layout.starts.push(at(segment.start));
    if (segment.active) layout.heads.push(at(segment.head));
  }
  return layout;
}
