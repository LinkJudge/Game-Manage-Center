import type { ScannedGame } from "@/types";

export function gameActivity(
  game: ScannedGame | undefined,
  recordedStart: number | undefined,
) {
  return {
    played: Math.max(game?.lastPlayedMs ?? 0, recordedStart ?? 0),
    installed: game?.installedAtMs ?? 0,
  };
}

export function compareGameActivity(
  a: ReturnType<typeof gameActivity>,
  b: ReturnType<typeof gameActivity>,
) {
  return b.played - a.played || b.installed - a.installed;
}
