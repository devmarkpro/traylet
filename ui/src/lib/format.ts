export function formatDurationFull(sec: number): string {
  if (!Number.isFinite(sec) || sec <= 0) return "0m";
  const s = Math.round(Math.min(sec, 9_007_199_254_740_992));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  if (h > 0 && m > 0) return `${h}h ${m}m`;
  if (h > 0) return `${h}h`;
  return `${m}m`;
}

export function formatCompact(n: number): string {
  const v = Math.max(0, Number.isFinite(n) ? n : 0);
  const units: [string, number][] = [
    ["G", 1e9],
    ["M", 1e6],
    ["k", 1e3],
  ];
  for (const [unit, threshold] of units) {
    if (v >= threshold) {
      const scaled = v / threshold;
      if (scaled >= 100) return `${Math.round(scaled)} ${unit}`;
      const oneDec = Math.round(scaled * 10) / 10;
      if (oneDec === Math.round(oneDec)) return `${Math.round(oneDec)} ${unit}`;
      return `${oneDec.toFixed(1)} ${unit}`;
    }
  }
  return `${Math.round(v)}`;
}

export function formatBytes(n: number): string {
  if (!Number.isFinite(n)) return "Unavailable";
  const v = Math.max(0, n);
  const units: [string, number][] = [
    ["GB", 1_073_741_824],
    ["MB", 1_048_576],
    ["KB", 1024],
  ];
  for (const [unit, threshold] of units) {
    if (v >= threshold) return `${(v / threshold).toFixed(1)} ${unit}`;
  }
  return `${Math.round(v)} B`;
}

export function formatAgo(iso?: string | null, nowMs = Date.now()): string {
  if (!iso) return "";
  const ms = Date.parse(iso);
  if (!Number.isFinite(ms)) return "";
  const s = Math.max(0, Math.round((nowMs - ms) / 1000));
  if (s < 60) return "just now";
  if (s < 3600) return `${Math.floor(s / 60)}m ago`;
  if (s < 86400) return `${Math.floor(s / 3600)}h ago`;
  return `${Math.floor(s / 86400)}d ago`;
}

export function formatElapsed(iso?: string | null, nowMs = Date.now()): string {
  if (!iso) return "";
  const ms = Date.parse(iso);
  if (!Number.isFinite(ms)) return "";
  const s = Math.max(0, Math.round((nowMs - ms) / 1000));
  if (s < 60) return "< 1m";
  if (s < 3600) {
    const m = Math.floor(s / 60);
    return m === 1 ? "1 min" : `${m} mins`;
  }
  if (s < 86400) {
    const h = Math.floor(s / 3600);
    const m = Math.floor((s % 3600) / 60);
    return m > 0 ? `${h}h ${m}m` : `${h}h`;
  }
  const d = Math.floor(s / 86400);
  const h = Math.floor((s % 86400) / 3600);
  return h > 0 ? `${d}d ${h}h` : `${d}d`;
}

export function encodePathSegment(raw: string): string {
  return encodeURIComponent(raw).replace(/[!'()*]/g, (c) =>
    `%${c.charCodeAt(0).toString(16).toUpperCase()}`
  );
}
