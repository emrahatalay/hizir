// Preview image for dragging files out of the window: a small document drawn on a canvas,
// with a count badge for several files. The drag plugin wants a PNG data URL.
const cache = new Map<number, string>();

export function dragIcon(count: number): string {
  const cached = cache.get(count);
  if (cached) return cached;
  const size = 64;
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = size;
  const context = canvas.getContext("2d");
  if (!context) return "";
  context.fillStyle = "#ffffff";
  context.strokeStyle = "#3c3c3c";
  context.lineWidth = 3;
  context.beginPath();
  context.moveTo(14, 6);
  context.lineTo(40, 6);
  context.lineTo(52, 18);
  context.lineTo(52, 58);
  context.lineTo(14, 58);
  context.closePath();
  context.fill();
  context.stroke();
  if (count > 1) {
    context.fillStyle = "#4f46e5";
    context.beginPath();
    context.arc(48, 48, 14, 0, Math.PI * 2);
    context.fill();
    context.fillStyle = "#ffffff";
    context.font = "bold 16px sans-serif";
    context.textAlign = "center";
    context.textBaseline = "middle";
    context.fillText(String(Math.min(count, 99)), 48, 49);
  }
  const url = canvas.toDataURL("image/png");
  cache.set(count, url);
  return url;
}
