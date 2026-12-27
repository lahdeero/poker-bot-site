import { useMemo } from "react";
import type { Bot } from "../api";
import { BotAvatar } from "./BotAvatar";

export function botGroupName(group: Bot[]) {
  if (group.length < 2) return group[0].name;
  const prefix = group.slice(1).reduce((shared, bot) => {
    let length = 0;
    while (length < shared.length && length < bot.name.length && shared[length] === bot.name[length]) length++;
    return shared.slice(0, length);
  }, group[0].name).replace(/[\s_-]+$/g, "");
  return prefix.length >= 2 ? prefix : group[0].name;
}

export function groupBots(bots: Bot[]): Bot[][] {
  const groups = new Map<string, Bot[]>();
  for (const bot of bots) {
    const group = groups.get(bot.bot_type) ?? [];
    group.push(bot);
    groups.set(bot.bot_type, group);
  }
  return [...groups.values()];
}

export function BotPicker({
  bots,
  selected,
  onAdd,
  onRemove,
  maxSelected,
}: {
  bots: Bot[];
  selected: string[];
  onAdd: (group: Bot[]) => void;
  onRemove: (group: Bot[]) => void;
  maxSelected?: number;
}) {
  const groups = useMemo(() => groupBots(bots), [bots]);
  return (
    <div className="bot-grid">
      {groups.map(group => {
        const count = group.filter(bot => selected.includes(bot.id)).length;
        const name = botGroupName(group);
        const limitReached = maxSelected !== undefined && selected.length >= maxSelected;
        return (
          <div className={`bot-card ${count ? "selected" : ""}`} key={group[0].bot_type}>
            <BotAvatar bot={group[0]} size={40}/>
            <span className="bot-info"><strong>{name}</strong><small>{group.length} REGISTERED {group.length === 1 ? "SEAT" : "SEATS"}</small></span>
            <div className="bot-card-controls">
              <button type="button" aria-label={`Remove ${name} seat`} disabled={!count} onClick={() => onRemove(group)}>−</button>
              <strong aria-live="polite">{count}</strong>
              <button type="button" aria-label={`Add ${name} seat`} disabled={count >= group.length || limitReached} onClick={() => onAdd(group)}>+</button>
            </div>
          </div>
        );
      })}
    </div>
  );
}
