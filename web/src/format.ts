const MB = 1024 * 1024;
const GB = MB * 1024;

export function fmtBytes(n: number | undefined | null): string {
  if (!n) return "0 B";
  if (n >= GB) return (n / GB).toFixed(2) + " GB";
  if (n >= MB) return (n / MB).toFixed(0) + " MB";
  return (n / 1024).toFixed(0) + " KB";
}

export function fmtSpeed(bps: number): string {
  return (bps / MB).toFixed(2);
}

export function fmtDur(sec: number): string {
  if (!isFinite(sec) || sec <= 0) return "–";
  const h = Math.floor(sec / 3600);
  const m = Math.round((sec % 3600) / 60);
  if (h >= 24) return `${Math.floor(h / 24)} 天 ${h % 24} 小时`;
  if (h > 0) return `${h} 小时 ${m} 分`;
  return `${m} 分钟`;
}

export function pct(part: number, whole: number): number {
  return whole > 0 ? (part / whole) * 100 : 0;
}

const STAGE_NAMES: Record<string, string> = {
  "bilibili uploads": "B 站上传",
  "id sync": "稿件 id 同步",
  "r2 uploads": "R2 上传",
  "publish cached": "发布已合并缓存",
  download: "下载导出",
  exports: "下载导出",
  cleanup: "校验与清理",
  verify: "双平台校验",
};

export function stageName(stage: string | undefined): string {
  if (!stage) return "–";
  return STAGE_NAMES[stage] ?? stage;
}

export function clockTime(date: Date): string {
  return date.toLocaleTimeString("zh-CN", { hour: "2-digit", minute: "2-digit" });
}
