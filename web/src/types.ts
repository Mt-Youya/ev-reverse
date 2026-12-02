export interface TotalProgress {
  files: number;
  bytes: number;
  done_files: number;
  done_bytes: number;
}

export interface CollectionProgress {
  title: string;
  files: number;
  bytes: number;
  done_files: number;
  done_bytes: number;
}

export interface InflightRow {
  title: string;
  name: string;
  bytes: number;
  size: number;
  age: number;
}

export interface RecentRow {
  title: string;
  name: string;
  bytes: number;
  at: string;
}

export interface ProcessChip {
  pid: number;
  what: string;
}

export interface PipelineState {
  running: boolean;
}

export interface ProgressPayload {
  total: TotalProgress;
  collections: CollectionProgress[];
  inflight: InflightRow[];
  recent: RecentRow[];
  speed_bps: number;
  speed_samples: [number, number][];
  updated_at: string;
  stage: { stage?: string; last_time?: string } | null;
  bili_done: boolean;
  processes: ProcessChip[];
  pipeline: PipelineState;
  error?: string;
}

export interface ActionResponse {
  ok: boolean;
  message: string;
}
