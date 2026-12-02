import type { ActionResponse, ProgressPayload } from "./types";

export async function fetchProgress(): Promise<ProgressPayload> {
  const response = await fetch("/api/progress", { cache: "no-store" });
  if (!response.ok) throw new Error("HTTP " + response.status);
  return (await response.json()) as ProgressPayload;
}

async function postAction(path: string): Promise<ActionResponse> {
  const response = await fetch(path, { method: "POST" });
  const body = (await response.json()) as ActionResponse;
  if (!response.ok || !body.ok) throw new Error(body.message || "HTTP " + response.status);
  return body;
}

export function pausePipeline(): Promise<ActionResponse> {
  return postAction("/api/pause");
}

export function resumePipeline(): Promise<ActionResponse> {
  return postAction("/api/resume");
}
