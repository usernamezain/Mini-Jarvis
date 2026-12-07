import { invoke } from "@tauri-apps/api/core";

export interface PopupTimings {
  appear_ms: number;
  disappear_ms: number;
  result_stay_secs: number;
  answer_stay_secs: number;
  menu_stay_secs: number;
}

export async function applyPopupTimings(): Promise<PopupTimings> {
  try {
    const t = await invoke<PopupTimings>("get_popup_timings");
    document.documentElement.style.setProperty("--in", `${t.appear_ms}ms`);
    document.documentElement.style.setProperty("--out", `${t.disappear_ms}ms`);
    return t;
  } catch {
    return {
      appear_ms: 450,
      disappear_ms: 180,
      result_stay_secs: 1.7,
      answer_stay_secs: 0,
      menu_stay_secs: 5,
    };
  }
}
