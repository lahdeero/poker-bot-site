import type { Bot } from "../api";

type AvatarState = "default" | "active" | "winner" | "folded";

export type AvatarIdentity = {
  key: string;
  playerId: string;
  name: string;
  familyKey: string;
  hue: number;
  secondaryHue: number;
  lightness: number;
  glyph: string;
  badge: string;
};

const FAMILY_HUES = [86, 24, 204, 282, 342, 48, 164, 232, 312, 132, 8, 258];

function hashText(value: string): number {
  let hash = 2166136261;
  for (let index = 0; index < value.length; index += 1) {
    hash ^= value.charCodeAt(index);
    hash = Math.imul(hash, 16777619);
  }
  return hash >>> 0;
}

function familyFromName(name: string): string {
  return name
    .trim()
    .toLowerCase()
    .replace(/(?:[\s_-]+[a-z0-9]{1,2})+$/i, "")
    .replace(/\s+/g, "_") || "player";
}

function badgeFromName(name: string, playerId: string, botId?: string): string {
  const nameSuffix = name.trim().match(/(?:^|[\s_-]+)([A-Za-z0-9]{1,2})$/);
  if (nameSuffix) return nameSuffix[1].toUpperCase();
  const idSuffix = botId?.match(/(?:^|[\s_-]+)([A-Za-z0-9]{1,2})$/);
  if (idSuffix) return idSuffix[1].toUpperCase();
  return playerId.slice(-1).toUpperCase();
}

export function resolveAvatarIdentity(input: { playerId?: string; name?: string; bots?: Record<string, Bot>; bot?: Bot }): AvatarIdentity {
  const playerId = input.playerId ?? input.bot?.player_id ?? "";
  const meta = input.bot ?? (playerId ? input.bots?.[playerId] : undefined);
  const name = meta?.name ?? input.name ?? `Player ${playerId || "?"}`;
  const familyKey = meta?.bot_type ? meta.bot_type : familyFromName(name);
  const familyHash = hashText(familyKey);
  const personHash = hashText(`${playerId}|${name}|${familyKey}`);
  const glyphSource = familyKey.replace(/^type-/, "").replace(/[^a-z0-9]/gi, "");
  const glyph = (glyphSource.charAt(0) || name.trim().charAt(0) || "♠").toUpperCase();
  const badge = badgeFromName(name, playerId, meta?.id);
  const hue = FAMILY_HUES[familyHash % FAMILY_HUES.length];
  const secondaryHue = familyHash % 2 === 0 ? hue + 26 : hue - 26;
  return {
    key: `${familyKey}:${playerId || name}:${badge}`,
    playerId,
    name,
    familyKey,
    hue,
    secondaryHue: (secondaryHue + 360) % 360,
    lightness: 40 + (personHash % 3) * 6,
    glyph,
    badge,
  };
}

export function BotAvatar({
  playerId,
  name,
  bots,
  bot,
  size = 32,
  state = "default",
  showBadge = true,
  className = "",
}: {
  playerId?: string;
  name?: string;
  bots?: Record<string, Bot>;
  bot?: Bot;
  size?: number;
  state?: AvatarState;
  showBadge?: boolean;
  className?: string;
}) {
  const identity = resolveAvatarIdentity({ playerId, name, bots, bot });
  return (
    <span
      className={`bot-avatar avatar-state-${state} ${className}`}
      data-avatar-key={identity.key}
      data-avatar-family={identity.familyKey}
      data-avatar-glyph={identity.glyph}
      aria-hidden="true"
      style={{
        width: size,
        height: size,
        ["--avatar-hue" as string]: identity.hue,
        ["--avatar-hue-2" as string]: identity.secondaryHue,
        ["--avatar-lightness" as string]: `${identity.lightness}%`,
        ["--avatar-size" as string]: `${size}px`,
      }}
    >
      <span className="bot-avatar-glyph">{identity.glyph}</span>
      {showBadge && identity.badge ? <span className="bot-avatar-badge">{identity.badge}</span> : null}
    </span>
  );
}
