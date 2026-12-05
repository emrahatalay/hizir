// Time helpers for queue windows: "HH:MM" <-> minutes, weekday bits (0 = Monday).
export const EVERY_DAY = 0x7f;

export function toTime(minutes: number): string {
  const pad = (value: number) => String(value).padStart(2, "0");
  return `${pad(Math.floor(minutes / 60) % 24)}:${pad(minutes % 60)}`;
}

export function toMinutes(time: string): number {
  const [hours, minutes] = time.split(":").map(Number);
  return ((hours || 0) % 24) * 60 + ((minutes || 0) % 60);
}

export function hasDay(days: number, day: number): boolean {
  return (days & (1 << day)) !== 0;
}

export function toggleDay(days: number, day: number): number {
  return days ^ (1 << day);
}
