const KEY_PREFIX = "poker-play-token:";

export function playTokenKey(gameId: string) {
  return `${KEY_PREFIX}${gameId}`;
}

export function savePlayToken(gameId: string, token: string) {
  try {
    window.sessionStorage.setItem(playTokenKey(gameId), token);
  } catch {
    // Session storage may be unavailable in private or test contexts.
  }
}

export function loadPlayToken(gameId: string): string | null {
  try {
    return window.sessionStorage.getItem(playTokenKey(gameId));
  } catch {
    return null;
  }
}

export function clearPlayToken(gameId: string) {
  try {
    window.sessionStorage.removeItem(playTokenKey(gameId));
  } catch {
    // Ignore storage cleanup failures.
  }
}
